package io.github.bernardokcosta.veyvox;

import android.app.Dialog;
import android.content.Context;
import android.content.MutableContextWrapper;
import android.graphics.Color;
import android.net.Uri;
import android.os.Message;
import android.util.Log;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewGroup;
import android.webkit.JsResult;
import android.webkit.PermissionRequest;
import android.webkit.RenderProcessGoneDetail;
import android.webkit.WebChromeClient;
import android.webkit.WebMessage;
import android.webkit.WebMessagePort;
import android.webkit.WebResourceRequest;
import android.webkit.WebResourceResponse;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.FrameLayout;

import java.io.ByteArrayInputStream;
import java.nio.charset.StandardCharsets;
import java.util.HashMap;
import java.util.Map;

import org.json.JSONArray;
import org.json.JSONObject;

/**
 * Games and players of other sites. Each lies behind what Rust draws, which is transparent
 * where one is seen, so everything of the app can be in front of it. All of this is on the
 * main thread, but for what a page asks the network for.
 */
final class Pages {
    private static final String PLAIN = "text/plain";
    private static final String UTF_8 = "utf-8";

    private final Context app;
    private final Map<Integer, Web> open = new HashMap<>();
    private FrameLayout frame;
    private boolean isSeen = true;

    Pages(Context app) {
        this.app = app;
    }

    // --- The window ---

    /** They go on when the window goes, and are in the next one. */
    void belongTo(VeyvoxActivity activity, FrameLayout next) {
        for (Web web : open.values()) web.leave();
        frame = next;
        for (Web web : open.values()) web.enter(activity);
    }

    void leave(FrameLayout from) {
        if (frame != from) return;
        for (Web web : open.values()) web.leave();
        frame = null;
    }

    void setSeen(boolean next) {
        isSeen = next;
        for (Web web : open.values()) web.rest();
    }

    boolean isAnyShown() {
        for (Web web : open.values()) if (web.isShown) return true;
        return false;
    }

    // --- What Rust says ---

    void open(JSONObject about) {
        int id = about.optInt("page");
        try {
            open.put(id, new Web(id, about));
        } catch (RuntimeException error) {
            // A phone can be without the app that shows pages, or replace it right now.
            Log.w(Shell.TAG, "a page cannot be shown", error);
            fail(id);
        }
    }

    void place(int id, JSONArray place) {
        Web web = open.get(id);
        if (web != null) web.place(place);
    }

    void tell(int id, String text) {
        Web web = open.get(id);
        if (web != null) web.port.postMessage(new WebMessage(text));
    }

    void focus(int id, boolean hasFocus) {
        Web web = open.get(id);
        VeyvoxActivity activity = Shell.activity();
        if (web == null || activity == null) return;
        if (hasFocus) {
            if (!activity.page().isWriting()) web.view.requestFocus();
        } else if (web.view.hasFocus()) {
            activity.page().requestFocus();
        }
    }

    void close(int id) {
        Web web = open.remove(id);
        if (web != null) web.end();
    }

    private void fail(int id) {
        Shell.tell("pageFailed", "page", id);
        close(id);
    }

    // --- Fingers ---

    /** Hands a finger to a page. `event` has places as {@link Page} knows them. */
    void touch(int id, MotionEvent event, View from) {
        Web web = open.get(id);
        if (web == null) return;
        MotionEvent own = MotionEvent.obtain(event);
        own.offsetLocation(from.getLeft() - web.view.getLeft(), from.getTop() - web.view.getTop());
        web.view.dispatchTouchEvent(own);
        own.recycle();
    }

    /** Whether what is around a page is scrolled with a finger on it. */
    boolean isPartOfList(int id) {
        Web web = open.get(id);
        return web != null && !web.isGame;
    }

    private static boolean isWeb(Uri address) {
        return "https".equals(address.getScheme()) || "http".equals(address.getScheme());
    }

    /** One of them. */
    private final class Web extends WebViewClient {
        private final int id;
        private final Uri own;
        private final byte[] body;
        private final String policy;
        private final String guest;
        private final boolean isGame;
        private final MutableContextWrapper context;
        private final WebView view;
        private final WebMessagePort port;
        /** The other end, until our own page has it. */
        private WebMessagePort theirs;
        private boolean isShown;
        /** A film that has the whole screen. */
        private Dialog film;

        Web(int id, JSONObject about) {
            this.id = id;
            own = Uri.parse(about.optString("own"));
            body = about.optString("body").getBytes(StandardCharsets.UTF_8);
            policy = about.optString("policy");
            guest = about.optString("guest");
            isGame = about.optBoolean("isGame");
            context = new MutableContextWrapper(app);
            view = new WebView(context);
            view.setBackgroundColor(Color.BLACK);
            view.setVisibility(View.INVISIBLE);
            view.setWebViewClient(this);
            view.setWebChromeClient(new Around());
            WebSettings settings = view.getSettings();
            settings.setJavaScriptEnabled(true);
            settings.setDomStorageEnabled(true);
            settings.setMediaPlaybackRequiresUserGesture(false);
            settings.setAllowFileAccess(false);
            settings.setAllowContentAccess(false);
            settings.setGeolocationEnabled(false);
            settings.setMixedContentMode(WebSettings.MIXED_CONTENT_NEVER_ALLOW);
            settings.setSupportMultipleWindows(true);
            settings.setTextZoom(100);
            WebMessagePort[] ports = view.createWebMessageChannel();
            port = ports[0];
            theirs = ports[1];
            port.setWebMessageCallback(new WebMessagePort.WebMessageCallback() {
                @Override
                public void onMessage(WebMessagePort from, WebMessage message) {
                    if (message.getData() != null) {
                        Shell.tell("pageSaid", "page", id, "text", message.getData());
                    }
                }
            });
            VeyvoxActivity activity = Shell.activity();
            if (activity != null) enter(activity);
            view.loadUrl(own.toString());
        }

        void enter(VeyvoxActivity activity) {
            context.setBaseContext(activity);
            if (frame != null) frame.addView(view, 0, new FrameLayout.LayoutParams(0, 0));
        }

        void leave() {
            shrink();
            if (view.getParent() instanceof ViewGroup) ((ViewGroup) view.getParent()).removeView(view);
            context.setBaseContext(app);
        }

        /** A film of others stops when nobody sees it, as in a browser. */
        void rest() {
            if (isGame) return;
            if (isSeen) view.onResume();
            else view.onPause();
        }

        void place(JSONArray place) {
            isShown = place != null;
            view.setVisibility(isShown ? View.VISIBLE : View.INVISIBLE);
            if (!isShown) return;
            FrameLayout.LayoutParams size =
                new FrameLayout.LayoutParams(place.optInt(2), place.optInt(3));
            size.leftMargin = place.optInt(0);
            size.topMargin = place.optInt(1);
            view.setLayoutParams(size);
        }

        void end() {
            VeyvoxActivity activity = Shell.activity();
            if (view.hasFocus() && activity != null) activity.page().requestFocus();
            leave();
            port.close();
            view.destroy();
        }

        private void shrink() {
            if (film != null) film.dismiss();
            film = null;
        }

        @Override
        public WebResourceResponse shouldInterceptRequest(WebView from, WebResourceRequest request) {
            Uri address = request.getUrl();
            if (request.isForMainFrame()) return own.equals(address) ? page() : nothing();
            // What a page made itself is never asked for here.
            boolean isAllowed = isGame ? address.toString().startsWith(guest) : isWeb(address);
            return isAllowed ? null : nothing();
        }

        private WebResourceResponse page() {
            Map<String, String> about = new HashMap<>();
            about.put("Content-Security-Policy", policy);
            about.put("Cache-Control", "no-store");
            about.put("X-Content-Type-Options", "nosniff");
            return new WebResourceResponse("text/html", UTF_8, 200, "OK", about,
                new ByteArrayInputStream(body));
        }

        private WebResourceResponse nothing() {
            return new WebResourceResponse(PLAIN, UTF_8, 403, "Forbidden", new HashMap<>(),
                new ByteArrayInputStream(new byte[0]));
        }

        @Override
        public boolean shouldOverrideUrlLoading(WebView from, WebResourceRequest request) {
            Uri address = request.getUrl();
            if (request.isForMainFrame()) {
                follow(address);
                return true;
            }
            // Where the frame of the guest may go is in the policy of our own page.
            return isGame ? !address.toString().startsWith(guest)
                : !isWeb(address) && !"about".equals(address.getScheme());
        }

        private void follow(Uri address) {
            if (!isGame && isWeb(address)) {
                Shell.tell("pageLink", "page", id, "address", address.toString());
            }
        }

        @Override
        public void onPageFinished(WebView from, String address) {
            if (theirs == null || !own.equals(Uri.parse(address))) return;
            Uri origin = own.buildUpon().path("").build();
            view.postWebMessage(new WebMessage("", new WebMessagePort[] {theirs}), origin);
            theirs = null;
        }

        @Override
        public boolean onRenderProcessGone(WebView from, RenderProcessGoneDetail detail) {
            fail(id);
            return true;
        }

        /** What a page wants from what is around it. */
        private final class Around extends WebChromeClient {
            @Override
            public boolean onCreateWindow(WebView from, boolean isDialog, boolean isWanted,
                    Message answer) {
                if (isGame || !isWanted) return false;
                // Only a page of its own learns where it would lead.
                WebView next = new WebView(context);
                next.setWebViewClient(new WebViewClient() {
                    @Override
                    public boolean shouldOverrideUrlLoading(WebView it, WebResourceRequest request) {
                        follow(request.getUrl());
                        Shell.onMain(it::destroy);
                        return true;
                    }
                });
                ((WebView.WebViewTransport) answer.obj).setWebView(next);
                answer.sendToTarget();
                return true;
            }

            @Override
            public void onShowCustomView(View whole, CustomViewCallback done) {
                VeyvoxActivity activity = Shell.activity();
                if (activity == null || film != null) {
                    done.onCustomViewHidden();
                    return;
                }
                film = new Dialog(activity, R.style.WholeScreen);
                film.setContentView(whole);
                film.setOnDismissListener(it -> {
                    film = null;
                    done.onCustomViewHidden();
                });
                film.show();
                VeyvoxActivity.hideBars(film.getWindow());
            }

            @Override
            public void onHideCustomView() {
                shrink();
            }

            @Override
            public void onPermissionRequest(PermissionRequest request) {
                String films = PermissionRequest.RESOURCE_PROTECTED_MEDIA_ID;
                for (String wanted : request.getResources()) {
                    if (!isGame && films.equals(wanted)) {
                        request.grant(new String[] {films});
                        return;
                    }
                }
                request.deny();
            }

            @Override
            public boolean onJsAlert(WebView from, String address, String text, JsResult result) {
                result.cancel();
                return true;
            }

            @Override
            public boolean onJsConfirm(WebView from, String address, String text, JsResult result) {
                result.cancel();
                return true;
            }
        }
    }
}
