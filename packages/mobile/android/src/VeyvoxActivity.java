package io.github.bernardokcosta.veyvox;

import android.Manifest;
import android.app.Activity;
import android.app.AlertDialog;
import android.app.DownloadManager;
import android.content.ActivityNotFoundException;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.net.Uri;
import android.net.http.SslError;
import android.os.Build;
import android.os.Bundle;
import android.os.Environment;
import android.view.Gravity;
import android.view.View;
import android.view.inputmethod.InputMethodManager;
import android.webkit.CookieManager;
import android.webkit.PermissionRequest;
import android.webkit.RenderProcessGoneDetail;
import android.webkit.SslErrorHandler;
import android.webkit.URLUtil;
import android.webkit.ValueCallback;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceError;
import android.webkit.WebResourceRequest;
import android.webkit.WebResourceResponse;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.FrameLayout;
import android.widget.ProgressBar;
import android.widget.Toast;

import java.util.ArrayList;
import java.util.List;

public final class VeyvoxActivity extends Activity {
    private static final String PREFERENCES = "instance";
    private static final String SERVER = "origin";
    private static final int MEDIA_PERMISSION = 1;
    private static final int FILE_PICKER = 2;

    private String origin;
    private InstancePicker picker;
    private FrameLayout content;
    private WebView web;
    private String loadingUrl;
    private boolean committed;
    private boolean connectionFailed;
    private PermissionRequest pendingMedia;
    private boolean mediaDialogOpen;
    private ValueCallback<Uri[]> pendingFiles;
    private boolean fileDialogOpen;

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        picker = new InstancePicker(this);
        content = new FrameLayout(this);
        content.setBackgroundColor(getColor(R.color.shell_background));
        setContentView(content);
        origin = ServerAddress.parse(getSharedPreferences(PREFERENCES, MODE_PRIVATE).getString(SERVER, null));
        if (origin == null) {
            showPicker();
        } else {
            showWeb(state == null ? null : state.getBundle("web"));
        }
    }

    private void showPicker() {
        clearWeb();
        connectionFailed = false;
        replaceContent(picker.address(origin, this::chooseServer,
            origin == null ? null : () -> showWeb(null)));
    }

    private void chooseServer(String selected) {
        Runnable connect = () -> {
            hideKeyboard();
            origin = selected;
            getSharedPreferences(PREFERENCES, MODE_PRIVATE).edit().putString(SERVER, selected).apply();
            showWeb(null);
        };
        if (ServerAddress.isSecureMediaOrigin(selected)) {
            connect.run();
        } else {
            new AlertDialog.Builder(this)
                .setTitle(R.string.insecure_title)
                .setMessage(R.string.insecure_description)
                .setNegativeButton(android.R.string.cancel, null)
                .setPositiveButton(R.string.continue_http, (dialog, which) -> connect.run())
                .show();
        }
    }

    private void showWeb(Bundle state) {
        clearWeb();
        connectionFailed = false;
        try {
            web = new WebView(this);
        } catch (RuntimeException unavailable) {
            showError(R.string.no_webview);
            return;
        }

        WebView view = web;
        WebSettings settings = view.getSettings();
        settings.setJavaScriptEnabled(true); // the selected Veyvox SPA
        settings.setDomStorageEnabled(true);
        settings.setAllowFileAccess(false);
        settings.setAllowContentAccess(false);
        settings.setMixedContentMode(WebSettings.MIXED_CONTENT_NEVER_ALLOW);
        settings.setSupportMultipleWindows(false);
        settings.setJavaScriptCanOpenWindowsAutomatically(false);
        settings.setUserAgentString(settings.getUserAgentString() + " VeyvoxAndroid/1");
        view.setBackgroundColor(getColor(R.color.shell_background));
        view.setImportantForAutofill(View.IMPORTANT_FOR_AUTOFILL_YES);
        CookieManager.getInstance().setAcceptThirdPartyCookies(view, false);

        ProgressBar progress = new ProgressBar(this, null, android.R.attr.progressBarStyleHorizontal);
        progress.setMax(100);
        progress.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);
        view.setWebViewClient(new InstanceNavigation());
        view.setWebChromeClient(new InstanceChrome(progress));
        view.setDownloadListener((url, agent, disposition, mime, length) ->
            download(view, url, disposition, mime));

        replaceContent(view);
        FrameLayout.LayoutParams bar = new FrameLayout.LayoutParams(
            FrameLayout.LayoutParams.MATCH_PARENT, Math.round(3 * getResources().getDisplayMetrics().density),
            Gravity.TOP);
        content.addView(progress, bar);
        if (state == null || view.restoreState(state) == null) view.loadUrl(origin + "/");
    }

    private void replaceContent(View view) {
        content.removeAllViews();
        content.addView(view, new FrameLayout.LayoutParams(
            FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.MATCH_PARENT));
    }

    private void showError(int description) {
        clearWeb();
        connectionFailed = true;
        replaceContent(picker.error(description, () -> showWeb(null), this::showPicker));
    }

    private void hideKeyboard() {
        View focus = getCurrentFocus();
        if (focus != null) {
            getSystemService(InputMethodManager.class).hideSoftInputFromWindow(focus.getWindowToken(), 0);
        }
    }

    private boolean isActivePage(WebView view) {
        return view == web && committed && ServerAddress.matches(origin, view.getUrl());
    }

    private void clearWeb() {
        cancelPageRequests();
        committed = false;
        loadingUrl = null;
        WebView previous = web;
        web = null;
        if (previous != null) {
            content.removeView(previous);
            previous.stopLoading();
            previous.destroy();
        }
    }

    private void cancelPageRequests() {
        if (pendingMedia != null) {
            pendingMedia.deny();
            pendingMedia = null;
        }
        if (pendingFiles != null) {
            pendingFiles.onReceiveValue(null);
            pendingFiles = null;
        }
    }

    private void openExternal(String url) {
        // Only explicit links with a valid HTTP(S) origin cross to another app.
        if (!ServerAddress.matches(ServerAddress.parse(url), url)) return;
        try {
            startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse(url)).addCategory(Intent.CATEGORY_BROWSABLE));
        } catch (ActivityNotFoundException unavailable) {
            Toast.makeText(this, R.string.no_external_app, Toast.LENGTH_SHORT).show();
        }
    }

    private void download(WebView view, String url, String disposition, String mime) {
        if (!isActivePage(view) || !ServerAddress.matches(origin, url)) {
            Toast.makeText(this, R.string.download_unavailable, Toast.LENGTH_SHORT).show();
            return;
        }
        // A browser download may contain its own signed URL. Do not give
        // DownloadManager app credentials: redirects are outside our control.
        String name = URLUtil.guessFileName(url, disposition, mime).replaceAll("[/\\\\\\p{Cntrl}]", "_");
        try {
            DownloadManager.Request request = new DownloadManager.Request(Uri.parse(url))
                .setTitle(name)
                .setNotificationVisibility(DownloadManager.Request.VISIBILITY_VISIBLE_NOTIFY_COMPLETED);
            if (Build.VERSION.SDK_INT >= 29) {
                request.setDestinationInExternalPublicDir(Environment.DIRECTORY_DOWNLOADS, name);
            } else {
                request.setDestinationInExternalFilesDir(this, Environment.DIRECTORY_DOWNLOADS, name);
            }
            getSystemService(DownloadManager.class).enqueue(request);
        } catch (IllegalArgumentException | IllegalStateException | SecurityException unavailable) {
            Toast.makeText(this, R.string.download_unavailable, Toast.LENGTH_SHORT).show();
        }
    }

    private final class InstanceNavigation extends WebViewClient {
        @Override
        public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
            if (view != web) return true;
            String url = request.getUrl().toString();
            if (!request.isForMainFrame()) {
                String scheme = request.getUrl().getScheme();
                return !"https".equals(scheme) && !"http".equals(scheme);
            }
            if (ServerAddress.matches(origin, url)) return false;
            if (request.hasGesture() && !request.isRedirect()) {
                openExternal(url);
            } else if (request.isRedirect()) {
                view.post(() -> {
                    if (view == web) showError(R.string.instance_redirect);
                });
            }
            return true;
        }

        @Override
        public void onPageStarted(WebView view, String url, android.graphics.Bitmap icon) {
            if (view != web) return;
            cancelPageRequests();
            committed = false;
            loadingUrl = url;
            if (!ServerAddress.matches(origin, url)) {
                view.stopLoading();
                view.post(() -> {
                    if (view == web) showError(R.string.instance_redirect);
                });
            }
        }

        @Override
        public void onPageCommitVisible(WebView view, String url) {
            if (view == web) committed = ServerAddress.matches(origin, url);
        }

        @Override
        public void onReceivedError(WebView view, WebResourceRequest request, WebResourceError error) {
            if (view == web && request.isForMainFrame()) showError(R.string.network_error);
        }

        @Override
        public void onReceivedHttpError(WebView view, WebResourceRequest request, WebResourceResponse response) {
            if (view == web && request.isForMainFrame() && response.getStatusCode() >= 400) {
                showError(R.string.network_error);
            }
        }

        @Override
        public void onReceivedSslError(WebView view, SslErrorHandler handler, SslError error) {
            handler.cancel();
            if (view == web && error.getUrl().equals(loadingUrl)) showError(R.string.certificate_error);
        }

        @Override
        public boolean onRenderProcessGone(WebView view, RenderProcessGoneDetail detail) {
            if (view == web) showError(R.string.network_error);
            return true;
        }
    }

    private final class InstanceChrome extends WebChromeClient {
        private final ProgressBar progress;

        InstanceChrome(ProgressBar progress) {
            this.progress = progress;
        }

        @Override
        public void onProgressChanged(WebView view, int percent) {
            if (view != web) return;
            progress.setProgress(percent);
            progress.setVisibility(percent < 100 ? View.VISIBLE : View.GONE);
        }

        @Override
        public void onPermissionRequest(PermissionRequest request) {
            if (web == null || !isActivePage(web) || mediaDialogOpen
                || !ServerAddress.isSecureMediaOrigin(origin)
                || !ServerAddress.matches(origin, request.getOrigin().toString())) {
                request.deny();
                return;
            }
            List<String> needed = new ArrayList<>();
            for (String resource : request.getResources()) {
                String permission = androidPermission(resource);
                if (permission == null) {
                    request.deny();
                    return;
                }
                if (checkSelfPermission(permission) != PackageManager.PERMISSION_GRANTED) needed.add(permission);
            }
            if (needed.isEmpty()) {
                grantMedia(request);
            } else {
                pendingMedia = request;
                mediaDialogOpen = true;
                requestPermissions(needed.toArray(new String[0]), MEDIA_PERMISSION);
            }
        }

        @Override
        public void onPermissionRequestCanceled(PermissionRequest request) {
            if (pendingMedia == request) pendingMedia = null;
        }

        @Override
        public boolean onShowFileChooser(WebView view, ValueCallback<Uri[]> callback, FileChooserParams params) {
            if (!isActivePage(view) || fileDialogOpen) {
                callback.onReceiveValue(null);
                return true;
            }
            try {
                Intent intent = params.createIntent().addCategory(Intent.CATEGORY_OPENABLE);
                pendingFiles = callback;
                fileDialogOpen = true;
                startActivityForResult(intent, FILE_PICKER);
            } catch (ActivityNotFoundException unavailable) {
                fileDialogOpen = false;
                pendingFiles = null;
                callback.onReceiveValue(null);
            }
            return true;
        }
    }

    private static String androidPermission(String resource) {
        if (PermissionRequest.RESOURCE_AUDIO_CAPTURE.equals(resource)) return Manifest.permission.RECORD_AUDIO;
        if (PermissionRequest.RESOURCE_VIDEO_CAPTURE.equals(resource)) return Manifest.permission.CAMERA;
        return null;
    }

    private void grantMedia(PermissionRequest request) {
        List<String> allowed = new ArrayList<>();
        for (String resource : request.getResources()) {
            String permission = androidPermission(resource);
            if (permission != null && checkSelfPermission(permission) == PackageManager.PERMISSION_GRANTED) {
                allowed.add(resource);
            }
        }
        if (allowed.isEmpty()) request.deny();
        else request.grant(allowed.toArray(new String[0]));
    }

    @Override
    public void onRequestPermissionsResult(int code, String[] permissions, int[] results) {
        super.onRequestPermissionsResult(code, permissions, results);
        if (code != MEDIA_PERMISSION) return;
        mediaDialogOpen = false;
        PermissionRequest request = pendingMedia;
        pendingMedia = null;
        if (request == null) return;
        if (web == null || !isActivePage(web) || !ServerAddress.matches(origin, request.getOrigin().toString())) {
            request.deny();
        } else {
            grantMedia(request);
        }
    }

    @Override
    protected void onActivityResult(int code, int result, Intent data) {
        super.onActivityResult(code, result, data);
        if (code != FILE_PICKER) return;
        fileDialogOpen = false;
        ValueCallback<Uri[]> callback = pendingFiles;
        pendingFiles = null;
        if (callback == null) return;
        Uri[] files = WebChromeClient.FileChooserParams.parseResult(result, data);
        if (files != null) {
            for (Uri file : files) {
                if (file == null || !"content".equals(file.getScheme()) || getPackageName().equals(file.getAuthority())) {
                    files = null;
                    break;
                }
            }
        }
        callback.onReceiveValue(web != null && isActivePage(web) ? files : null);
    }

    @Override
    public void onBackPressed() {
        if (web != null && web.canGoBack()) web.goBack();
        else if (web != null || connectionFailed) showPicker();
        else super.onBackPressed();
    }

    @Override
    protected void onSaveInstanceState(Bundle state) {
        super.onSaveInstanceState(state);
        if (web != null) {
            Bundle saved = new Bundle();
            web.saveState(saved);
            state.putBundle("web", saved);
        }
    }

    @Override
    protected void onDestroy() {
        clearWeb();
        super.onDestroy();
    }
}
