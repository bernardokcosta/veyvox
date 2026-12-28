package io.github.bernardokcosta.veyvox;

import android.Manifest;
import android.app.Activity;
import android.app.AlertDialog;
import android.app.DownloadManager;
import android.content.ActivityNotFoundException;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.content.res.Configuration;
import android.net.Uri;
import android.net.http.SslError;
import android.graphics.Bitmap;
import android.os.Build;
import android.os.Bundle;
import android.os.Environment;
import android.os.SystemClock;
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

import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.HashSet;
import java.util.List;
import java.util.Set;
import java.io.ByteArrayInputStream;

public final class VeyvoxActivity extends Activity {
    private static final String PREFERENCES = "instance";
    private static final String SERVER = "origin";
    private static final String APPROVED_MEDIA = "approved-media";
    private static final int MEDIA_PERMISSION = 1;
    private static final int MAX_WAITING_MEDIA = 8;

    private String origin;
    private InstancePicker picker;
    private FrameLayout content;
    private WebView web;
    private String loadingUrl;
    private final PageReadiness document = new PageReadiness();
    private boolean connectionFailed;
    private PermissionRequest pendingMedia;
    private boolean mediaDialogOpen;
    private AlertDialog originConsent;
    /** Requests made while another one is being answered, such as camera and microphone together. */
    private final ArrayDeque<PermissionRequest> waitingMedia = new ArrayDeque<>();
    private AndroidFilePicker filePicker;
    private AndroidScreenShare screenShare;
    private AndroidHost host;
    private final RendererRecovery recovery = new RendererRecovery();
    private boolean visible;
    private boolean restartWhenVisible;
    private float fontScale;
    private int densityDpi;
    private boolean systemDark;

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        Configuration configuration = getResources().getConfiguration();
        fontScale = configuration.fontScale;
        densityDpi = configuration.densityDpi;
        picker = new InstancePicker(this);
        filePicker = new AndroidFilePicker(this);
        screenShare = new AndroidScreenShare(this);
        host = new AndroidHost(this, () -> mediaDialogOpen, this::pageTheme);
        content = new FrameLayout(this);
        systemDark = ShellTheme.systemDark(this);
        setContentView(content);
        origin = ServerAddress.parse(getSharedPreferences(PREFERENCES, MODE_PRIVATE).getString(SERVER, null));
        // Android hands a recreated Activity its old intent again.
        if (state == null && (getIntent().getFlags() & Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY) == 0) {
            host.opened(getIntent(), origin);
        }
        if (origin == null) {
            showPicker();
        } else {
            showWeb(state == null ? null : state.getBundle("web"));
        }
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        // From the server picker or an error screen, the page has to load first.
        if (host.opened(intent, origin) && web == null && !restartWhenVisible) showWeb(null);
    }

    @Override
    protected void onStart() {
        super.onStart();
        visible = true;
        if (restartWhenVisible) showWeb(null, recovery.page(origin));
    }

    @Override
    protected void onResume() {
        super.onResume();
        host.resumed();
    }

    @Override
    public void onWindowFocusChanged(boolean focused) {
        super.onWindowFocusChanged(focused);
        if (focused) host.windowFocused();
    }

    @Override
    protected void onStop() {
        visible = false;
        host.stopped();
        super.onStop();
    }

    private void showPicker() {
        clearWeb();
        connectionFailed = false;
        ShellTheme.apply(this, content, ShellTheme.systemDark(this));
        replaceContent(picker.address(origin, this::chooseServer,
            origin == null ? null : () -> showWeb(null)));
    }

    private void chooseServer(String selected) {
        Runnable connect = () -> {
            hideKeyboard();
            if (!selected.equals(origin)) {
                recovery.forget();
                host.forgetServer();
            }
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
        showWeb(state, null);
    }

    private void showWeb(Bundle state, String page) {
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
        // Before the page paints, and behind it: the theme it used last time.
        view.setBackgroundColor(ShellTheme.apply(this, content, ShellTheme.pageDark(this)));
        view.setImportantForAutofill(View.IMPORTANT_FOR_AUTOFILL_YES);
        // With a keyboard attached, Android would shade the whole page as focused.
        view.setDefaultFocusHighlightEnabled(false);
        CookieManager.getInstance().setAcceptThirdPartyCookies(view, false);

        ProgressBar progress = new ProgressBar(this, null, android.R.attr.progressBarStyleHorizontal);
        progress.setMax(100);
        progress.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);
        view.setWebViewClient(new InstanceNavigation(origin));
        view.setWebChromeClient(new InstanceChrome(view, progress));
        view.setDownloadListener((url, agent, disposition, mime, length) ->
            download(view, url, disposition, mime));

        replaceContent(view);
        FrameLayout.LayoutParams bar = new FrameLayout.LayoutParams(
            FrameLayout.LayoutParams.MATCH_PARENT, Math.round(3 * getResources().getDisplayMetrics().density),
            Gravity.TOP);
        content.addView(progress, bar);
        if (page != null) view.loadUrl(page);
        else if (state == null || view.restoreState(state) == null) view.loadUrl(origin + "/");
    }

    /**
     * Android ended the renderer: a crash, or memory taken while the app was in
     * the background. Restore the page it showed, but only once the user is
     * back, and stop when it keeps happening.
     */
    private void recoverRenderer() {
        clearWeb();
        if (!recovery.allow(SystemClock.elapsedRealtime())) showError(R.string.network_error);
        else if (visible) showWeb(null, recovery.page(origin));
        else restartWhenVisible = true;
    }

    /** The page picked its theme: match the bars around it, now and on the next start. */
    private void pageTheme(boolean dark) {
        ShellTheme.savePage(this, dark);
        int background = ShellTheme.apply(this, content, dark);
        if (web != null) web.setBackgroundColor(background);
    }

    private void replaceContent(View view) {
        content.removeAllViews();
        content.addView(view, new FrameLayout.LayoutParams(
            FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.MATCH_PARENT));
    }

    private void showError(int description) {
        clearWeb();
        connectionFailed = true;
        ShellTheme.apply(this, content, ShellTheme.systemDark(this));
        replaceContent(picker.error(description, () -> showWeb(null), this::showPicker));
    }

    private void hideKeyboard() {
        View focus = getCurrentFocus();
        if (focus != null) {
            getSystemService(InputMethodManager.class).hideSoftInputFromWindow(focus.getWindowToken(), 0);
        }
    }

    private boolean isActivePage(WebView view) {
        return view == web && document.visible && ServerAddress.matches(origin, view.getUrl());
    }

    private void clearWeb() {
        cancelPageRequests();
        document.reset();
        loadingUrl = null;
        restartWhenVisible = false;
        WebView previous = web;
        web = null;
        if (previous != null) {
            content.removeView(previous);
            previous.stopLoading();
            previous.destroy();
        }
    }

    private void cancelPageRequests() {
        if (originConsent != null) {
            originConsent.dismiss();
            originConsent = null;
        }
        if (pendingMedia != null) {
            pendingMedia.deny();
            pendingMedia = null;
        }
        while (!waitingMedia.isEmpty()) waitingMedia.poll().deny();
        filePicker.reset();
        screenShare.reset();
        host.reset();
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
        if (name.isEmpty() || ".".equals(name) || "..".equals(name)) name = "download";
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
        private final String selectedOrigin;

        InstanceNavigation(String selectedOrigin) {
            this.selectedOrigin = selectedOrigin;
        }

        @Override
        public WebResourceResponse shouldInterceptRequest(WebView view, WebResourceRequest request) {
            // shouldOverrideUrlLoading does not see document POSTs. Veyvox
            // submits forms via the API; only same-origin GET/HEAD can browse.
            if (request.isForMainFrame()
                && !ServerAddress.allowsDocument(selectedOrigin, request.getUrl().toString(), request.getMethod())) {
                return new WebResourceResponse("text/plain", "UTF-8", 403, "Forbidden",
                    Collections.emptyMap(), new ByteArrayInputStream(new byte[0]));
            }
            WebResourceResponse picked = filePicker.selectedFile(request, selectedOrigin);
            if (picked != null) return picked;
            return screenShare.streamResponse(request, selectedOrigin);
        }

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
            document.reset();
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
            if (view != web || !ServerAddress.matches(selectedOrigin, url)) return;
            document.visible = true;
            connectPorts(view);
        }

        @Override
        public void onPageFinished(WebView view, String url) {
            if (view != web || !ServerAddress.matches(selectedOrigin, url)) return;
            document.finished = true;
            connectPorts(view);
        }

        private void connectPorts(WebView view) {
            if (document.ready() && isActivePage(view)) {
                filePicker.connect(view, selectedOrigin);
                screenShare.connect(view, selectedOrigin);
                host.connect(view, selectedOrigin);
            }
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
            if (view == web) recoverRenderer();
            return true;
        }

        @Override
        public void doUpdateVisitedHistory(WebView view, String url, boolean reload) {
            // The client navigates with the History API, which loads no page.
            if (view == web) recovery.visited(selectedOrigin, url);
        }
    }

    private final class InstanceChrome extends WebChromeClient {
        private final WebView owner;
        private final ProgressBar progress;

        InstanceChrome(WebView owner, ProgressBar progress) {
            this.owner = owner;
            this.progress = progress;
        }

        @Override
        public void onProgressChanged(WebView view, int percent) {
            if (view != web) return;
            progress.setProgress(percent);
            progress.setVisibility(percent < 100 ? View.VISIBLE : View.GONE);
        }

        /** No stock play button over a camera or a stream that is starting. */
        @Override
        public Bitmap getDefaultVideoPoster() {
            return Bitmap.createBitmap(1, 1, Bitmap.Config.ARGB_8888);
        }

        @Override
        public void onPermissionRequest(PermissionRequest request) {
            // A page of another origin, such as a framed game, learns nothing.
            if (!ServerAddress.isSecureMediaOrigin(origin)
                || !ServerAddress.matches(origin, request.getOrigin().toString())) {
                request.deny();
                return;
            }
            List<String> resources = Arrays.asList(request.getResources());
            for (String resource : resources) {
                if (androidPermission(resource) == null) {
                    request.deny();
                    return;
                }
            }
            if (!isActivePage(owner) || waitingMedia.size() >= MAX_WAITING_MEDIA) {
                request.deny();
                host.mediaDenied("busy");
                return;
            }
            waitingMedia.add(request);
            nextMedia();
        }
        @Override
        public void onPermissionRequestCanceled(PermissionRequest request) {
            waitingMedia.remove(request);
            if (pendingMedia != request) return;
            pendingMedia = null;
            if (originConsent != null) {
                originConsent.dismiss();
                originConsent = null;
            }
            nextMedia();
        }

        @Override
        public boolean onShowFileChooser(WebView view, ValueCallback<Uri[]> callback, FileChooserParams params) {
            // The Android callback does not identify the frame that asked.
            // Only our origin-bound, top-level message port may open documents.
            callback.onReceiveValue(null);
            if (isActivePage(view)) filePicker.explainUnavailable();
            return true;
        }
    }

    private static String androidPermission(String resource) {
        if (PermissionRequest.RESOURCE_AUDIO_CAPTURE.equals(resource)) return Manifest.permission.RECORD_AUDIO;
        if (PermissionRequest.RESOURCE_VIDEO_CAPTURE.equals(resource)) return Manifest.permission.CAMERA;
        return null;
    }

    /** Answer the oldest waiting request, one dialog at a time. */
    private void nextMedia() {
        while (pendingMedia == null && !mediaDialogOpen && !host.requestingPermission() && !waitingMedia.isEmpty()) {
            PermissionRequest request = waitingMedia.poll();
            if (web == null || !isActivePage(web) || !ServerAddress.matches(origin, request.getOrigin().toString())) {
                request.deny();
                continue;
            }
            pendingMedia = request;
            Set<String> approved = approvedMedia();
            boolean audio = false;
            boolean video = false;
            for (String resource : request.getResources()) {
                boolean granted = checkSelfPermission(androidPermission(resource)) == PackageManager.PERMISSION_GRANTED;
                if (!PermissionState.asksAboutServer(approved.contains(resource), granted)) continue;
                audio |= PermissionRequest.RESOURCE_AUDIO_CAPTURE.equals(resource);
                video |= PermissionRequest.RESOURCE_VIDEO_CAPTURE.equals(resource);
            }
            if (audio || video) askAboutServer(request, audio, video);
            else requestSystemMedia(request);
        }
    }

    private void askAboutServer(PermissionRequest request, boolean audio, boolean video) {
        int description = audio && video ? R.string.allow_media_both
            : audio ? R.string.allow_media_audio : R.string.allow_media_video;
        originConsent = new AlertDialog.Builder(this)
            .setTitle(R.string.allow_media_title)
            .setMessage(getString(description, origin))
            .setPositiveButton(R.string.allow_media, (dialog, which) -> {
                originConsent = null;
                if (pendingMedia != request || web == null || !isActivePage(web)) return;
                requestSystemMedia(request);
                nextMedia();
            })
            .setNegativeButton(R.string.deny_media, (dialog, which) -> denyMedia(request))
            .setOnCancelListener(dialog -> denyMedia(request))
            .show();
    }

    /** What the user already allowed the current server to capture, kept between launches. */
    private Set<String> approvedMedia() {
        return getSharedPreferences(APPROVED_MEDIA, MODE_PRIVATE).getStringSet(origin, Collections.emptySet());
    }

    private void approveMedia(List<String> resources) {
        Set<String> approved = new HashSet<>(approvedMedia());
        if (approved.addAll(resources)) {
            getSharedPreferences(APPROVED_MEDIA, MODE_PRIVATE).edit().putStringSet(origin, approved).apply();
        }
    }

    private void denyMedia(PermissionRequest request) {
        originConsent = null;
        if (pendingMedia == request) {
            pendingMedia = null;
            refuseMedia(request, "server_declined");
            nextMedia();
        }
    }

    /** One refusal also answers the requests waiting for the same thing. */
    private void refuseMedia(PermissionRequest request, String reason) {
        List<String> refused = Arrays.asList(request.getResources());
        request.deny();
        for (PermissionRequest waiting : new ArrayList<>(waitingMedia)) {
            if (refused.containsAll(Arrays.asList(waiting.getResources())) && waitingMedia.remove(waiting)) waiting.deny();
        }
        host.mediaDenied(reason);
    }

    private void requestSystemMedia(PermissionRequest request) {
        List<String> needed = new ArrayList<>();
        for (String resource : request.getResources()) {
            String permission = androidPermission(resource);
            if (checkSelfPermission(permission) != PackageManager.PERMISSION_GRANTED) needed.add(permission);
        }
        if (needed.isEmpty()) {
            pendingMedia = null;
            grantMedia(request);
        } else {
            mediaDialogOpen = true;
            requestPermissions(needed.toArray(new String[0]), MEDIA_PERMISSION);
        }
    }

    private void grantMedia(PermissionRequest request) {
        List<String> allowed = new ArrayList<>();
        for (String resource : request.getResources()) {
            String permission = androidPermission(resource);
            if (permission != null && checkSelfPermission(permission) == PackageManager.PERMISSION_GRANTED) {
                allowed.add(resource);
            }
        }
        if (allowed.isEmpty()) {
            boolean blocked = false;
            for (String resource : request.getResources()) {
                String permission = androidPermission(resource);
                blocked |= permission != null && host.blocked(permission);
            }
            refuseMedia(request, blocked ? "system_blocked" : "system_denied");
        } else {
            approveMedia(allowed);
            request.grant(allowed.toArray(new String[0]));
        }
    }

    @Override
    public void onRequestPermissionsResult(int code, String[] permissions, int[] results) {
        super.onRequestPermissionsResult(code, permissions, results);
        if (code != MEDIA_PERMISSION && code != AndroidPermissions.REQUEST) return;
        if (code == MEDIA_PERMISSION) mediaDialogOpen = false;
        host.permissionsChanged();
        PermissionRequest request = code == MEDIA_PERMISSION ? pendingMedia : null;
        if (request != null) {
            pendingMedia = null;
            answerMedia(request);
        }
        nextMedia();
    }

    private void answerMedia(PermissionRequest request) {
        if (web == null || !isActivePage(web) || !ServerAddress.matches(origin, request.getOrigin().toString())) {
            request.deny();
        } else {
            grantMedia(request);
        }
    }

    @Override
    protected void onActivityResult(int code, int result, Intent data) {
        super.onActivityResult(code, result, data);
        if (code == AndroidFilePicker.REQUEST) filePicker.finish(result, data);
        else if (code == AndroidScreenShare.REQUEST) screenShare.finish(result, data);
    }

    @Override
    public void onBackPressed() {
        if (web != null && web.canGoBack()) web.goBack();
        // The server picker would end the call; leave it running instead.
        else if (host.inCall()) moveTaskToBack(true);
        else if (web != null || connectionFailed) showPicker();
        else super.onBackPressed();
    }

    /**
     * The manifest keeps the Activity through these changes: recreating it
     * destroys the WebView and whatever call runs in it. WebView reads the font
     * scale once, and the native screens read both values when they are built,
     * so those two still rebuild the screen.
     */
    @Override
    public void onConfigurationChanged(Configuration changed) {
        super.onConfigurationChanged(changed);
        boolean themeChanged = ShellTheme.systemDark(this) != systemDark;
        systemDark = ShellTheme.systemDark(this);
        if (themeChanged) host.systemThemeChanged();
        // The page repaints itself; the server picker and error screens are rebuilt.
        boolean restyle = themeChanged && web == null;
        if (!restyle && changed.fontScale == fontScale && changed.densityDpi == densityDpi) return;
        // Not during a call, which recreating the Activity would end.
        if (host.inCall()) return;
        fontScale = changed.fontScale;
        densityDpi = changed.densityDpi;
        recreate();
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
        filePicker.destroy();
        screenShare.destroy();
        host.destroy();
        super.onDestroy();
    }
}
