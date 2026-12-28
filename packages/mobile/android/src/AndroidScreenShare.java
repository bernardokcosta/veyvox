package io.github.bernardokcosta.veyvox;

import android.app.Activity;
import android.content.ActivityNotFoundException;
import android.content.Intent;
import android.media.projection.MediaProjectionConfig;
import android.media.projection.MediaProjectionManager;
import android.net.Uri;
import android.os.Build;
import android.webkit.WebMessage;
import android.webkit.WebMessagePort;
import android.webkit.WebResourceRequest;
import android.webkit.WebResourceResponse;
import android.webkit.WebView;

import org.json.JSONException;
import org.json.JSONObject;

import java.io.InputStream;
import java.util.HashMap;
import java.util.Map;
import java.util.UUID;

final class AndroidScreenShare {
    static final int REQUEST = 3;
    private static final String PORT_MESSAGE = "veyvox.android.screen-share.v1";
    private static final String STREAM_PREFIX = "/__veyvox_android_screen/";
    /** Longer side of the picture. Phones before Android 12 are slower on average. */
    private static final int MAX_DIMENSION = Build.VERSION.SDK_INT >= Build.VERSION_CODES.S ? 1920 : 1280;
    private static final int MAX_FPS = 30;

    private final Activity activity;
    private WebMessagePort page;
    private boolean promptOpen;
    private boolean sharing;
    private int requestedWidth = 720;
    private int requestedHeight = 1280;
    private int requestedFps = 20;
    private volatile String activeStreamToken;

    AndroidScreenShare(Activity activity) {
        this.activity = activity;
    }

    void connect(WebView view, String origin) {
        if (page != null) return;
        // Native screen publication requires Android 10+ (API 29) for
        // FOREGROUND_SERVICE_TYPE_MEDIA_PROJECTION and a secure media origin.
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q || !ServerAddress.isSecureMediaOrigin(origin)) {
            return;
        }
        WebMessagePort[] channel = view.createWebMessageChannel();
        page = channel[0];
        page.setWebMessageCallback(new WebMessagePort.WebMessageCallback() {
            @Override
            public void onMessage(WebMessagePort source, WebMessage message) {
                if (source != page || !ServerAddress.matches(origin, view.getUrl())) return;
                handle(source, message.getData());
            }
        });
        // Only the selected origin's top-level document receives this port.
        view.postWebMessage(new WebMessage(PORT_MESSAGE, new WebMessagePort[] { channel[1] }), Uri.parse(origin));
        try {
            JSONObject ready = new JSONObject()
                .put("type", "ready")
                .put("version", 1)
                .put("apiLevel", Build.VERSION.SDK_INT)
                .put("codec", "jpeg")
                .put("maxWidth", MAX_DIMENSION)
                .put("maxHeight", MAX_DIMENSION)
                .put("maxFps", MAX_FPS);
            send(page, ready);
        } catch (JSONException ignored) {
        }
    }

    private void handle(WebMessagePort source, String data) {
        try {
            if (data == null || data.length() > 1024) return;
            JSONObject request = new JSONObject(data);
            String type = request.optString("type");
            if ("stop".equals(type)) {
                stopService();
                return;
            }
            if (!"start".equals(type)) return;
            if (promptOpen) {
                sendType(source, "cancelled");
                return;
            }
            if (sharing) {
                stopService();
            }
            requestedWidth = clamp(request.optInt("width", 720), 320, MAX_DIMENSION);
            requestedHeight = clamp(request.optInt("height", 1280), 320, MAX_DIMENSION);
            requestedFps = clamp(request.optInt("fps", 20), 5, MAX_FPS);

            MediaProjectionManager manager = activity.getSystemService(MediaProjectionManager.class);
            if (manager == null) {
                sendError(source, "projection_unavailable");
                return;
            }
            promptOpen = true;
            // Every capture session requests fresh MediaProjection consent.
            // Android 14 otherwise suggests sharing a single app, which would
            // most likely be this one.
            Intent consent = Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE
                ? manager.createScreenCaptureIntent(MediaProjectionConfig.createConfigForDefaultDisplay())
                : manager.createScreenCaptureIntent();
            activity.startActivityForResult(consent, REQUEST);
        } catch (ActivityNotFoundException | SecurityException | JSONException rejected) {
            promptOpen = false;
            sendError(source, "start_failed");
        }
    }

    void finish(int result, Intent data) {
        promptOpen = false;
        WebMessagePort source = page;
        if (source == null || result != Activity.RESULT_OK || data == null) {
            if (source != null) sendType(source, "cancelled");
            return;
        }
        String token = UUID.randomUUID().toString();
        activeStreamToken = token;
        sharing = true;
        ScreenShareService.setListener(new ScreenShareService.Listener() {
            @Override
            public void onStarted(int width, int height, int fps) {
                if (page != source || !token.equals(activeStreamToken)) return;
                try {
                    JSONObject started = new JSONObject()
                        .put("type", "started")
                        .put("streamPath", STREAM_PREFIX + token)
                        .put("codec", "jpeg")
                        .put("width", width)
                        .put("height", height)
                        .put("fps", fps);
                    send(source, started);
                } catch (JSONException ignored) {
                }
            }

            @Override
            public void onStopped(String reason) {
                if (token.equals(activeStreamToken)) {
                    activeStreamToken = null;
                    sharing = false;
                }
                if (page == source) {
                    try {
                        send(source, new JSONObject().put("type", "stopped").put("reason", reason));
                    } catch (JSONException ignored) {
                    }
                }
            }

            @Override
            public void onError(String code) {
                if (token.equals(activeStreamToken)) {
                    activeStreamToken = null;
                    sharing = false;
                }
                if (page == source) {
                    sendError(source, code);
                }
            }
        });

        Intent start = new Intent(activity, ScreenShareService.class)
            .setAction(ScreenShareService.ACTION_START)
            .putExtra(ScreenShareService.EXTRA_RESULT_CODE, result)
            .putExtra(ScreenShareService.EXTRA_RESULT_DATA, data)
            .putExtra(ScreenShareService.EXTRA_WIDTH, requestedWidth)
            .putExtra(ScreenShareService.EXTRA_HEIGHT, requestedHeight)
            .putExtra(ScreenShareService.EXTRA_FPS, requestedFps);
        try {
            activity.startForegroundService(start);
        } catch (RuntimeException failure) {
            activeStreamToken = null;
            sharing = false;
            sendError(source, "foreground_service_denied");
        }
    }

    WebResourceResponse streamResponse(WebResourceRequest request, String origin) {
        if (!"GET".equals(request.getMethod()) || !ServerAddress.matches(origin, request.getUrl().toString())) {
            return null;
        }
        String path = request.getUrl().getPath();
        if (path == null || !path.startsWith(STREAM_PREFIX)) return null;
        String token = path.substring(STREAM_PREFIX.length());
        String expected = activeStreamToken;
        if (expected == null || !expected.equals(token)) return null;
        InputStream stream = ScreenShareService.openFrameStream();
        if (stream == null) return null;

        Map<String, String> headers = new HashMap<>();
        headers.put("Cache-Control", "no-store");
        headers.put("X-Content-Type-Options", "nosniff");
        return new WebResourceResponse("application/octet-stream", null, 200, "OK", headers, stream);
    }

    private void stopService() {
        activeStreamToken = null;
        sharing = false;
        try {
            activity.startService(new Intent(activity, ScreenShareService.class)
                .setAction(ScreenShareService.ACTION_STOP));
        } catch (RuntimeException ignored) {
            activity.stopService(new Intent(activity, ScreenShareService.class));
        }
    }

    void reset() {
        promptOpen = false;
        if (sharing || activeStreamToken != null) {
            stopService();
        }
        ScreenShareService.setListener(null);
        WebMessagePort previous = page;
        page = null;
        if (previous != null) previous.close();
    }

    void destroy() {
        reset();
    }

    private static void sendType(WebMessagePort port, String type) {
        try {
            send(port, new JSONObject().put("type", type));
        } catch (JSONException ignored) {
        }
    }

    private static void sendError(WebMessagePort port, String code) {
        try {
            send(port, new JSONObject().put("type", "error").put("code", code));
        } catch (JSONException ignored) {
        }
    }

    private static void send(WebMessagePort port, JSONObject payload) {
        if (port == null) return;
        try {
            port.postMessage(new WebMessage(payload.toString()));
        } catch (IllegalStateException closed) {
            // Port closed during navigation or teardown.
        }
    }

    private static int clamp(int value, int min, int max) {
        return Math.max(min, Math.min(max, value));
    }
}
