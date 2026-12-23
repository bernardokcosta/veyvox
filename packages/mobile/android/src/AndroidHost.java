package io.github.bernardokcosta.veyvox;

import android.app.Activity;
import android.content.Context;
import android.net.Uri;
import android.os.Build;
import android.webkit.WebMessage;
import android.webkit.WebMessagePort;
import android.webkit.WebView;

import org.json.JSONException;
import org.json.JSONObject;

/**
 * What the page can ask Android for besides files and the screen. Same trust
 * rules as those two ports: only the top-level document of the selected origin
 * gets this one, every message is checked again, and leaving the page closes
 * it. Unknown messages are ignored on both sides, so an older client or an
 * older APK simply lacks the feature.
 */
final class AndroidHost {
    private static final String PORT_MESSAGE = "veyvox.android.host.v1";
    private static final int MAX_MESSAGE = 4096;

    private static AndroidHost current;

    private final Activity activity;
    private WebMessagePort page;
    private boolean visible;
    private VoiceCallService.Call call;

    AndroidHost(Activity activity) {
        this.activity = activity;
        current = this;
    }

    void connect(WebView view, String origin) {
        if (page != null) return;
        WebMessagePort[] channel = view.createWebMessageChannel();
        page = channel[0];
        page.setWebMessageCallback(new WebMessagePort.WebMessageCallback() {
            @Override
            public void onMessage(WebMessagePort source, WebMessage message) {
                if (source != page || !ServerAddress.matches(origin, view.getUrl())) return;
                handle(message.getData());
            }
        });
        // Only the selected origin's top-level document receives this port.
        view.postWebMessage(new WebMessage(PORT_MESSAGE, new WebMessagePort[] { channel[1] }), Uri.parse(origin));
        send("ready", message -> message.put("version", 1).put("apiLevel", Build.VERSION.SDK_INT));
    }

    private void handle(String data) {
        if (data == null || data.length() > MAX_MESSAGE) return;
        JSONObject request;
        try {
            request = new JSONObject(data);
        } catch (JSONException malformed) {
            return;
        }
        switch (request.optString("type")) {
            case "labels":
                HostLabels.set(request.optJSONObject("labels"));
                break;
            case "call":
                call = request.optBoolean("active") ? new VoiceCallService.Call(
                    HostLabels.clip(request.optString("title"), 100),
                    HostLabels.clip(request.optString("text"), 100),
                    request.optBoolean("muted"),
                    request.optBoolean("canToggleMute")) : null;
                showCall();
                break;
            default:
                break;
        }
    }

    /** Whether the page reported a call, so leaving the screen must not end it. */
    boolean inCall() {
        return call != null;
    }

    void resumed() {
        visible = true;
        // The background could not start the service, or add the microphone.
        showCall();
    }

    void stopped() {
        visible = false;
    }

    void permissionsChanged() {
        showCall();
    }

    private void showCall() {
        if (call == null) VoiceCallService.end(activity);
        else VoiceCallService.show(activity, call, visible,
            () -> send("error", message -> message.put("code", "call_service_denied")));
    }

    /** A notification button. Without a page there is no call left to act on. */
    static void notificationAction(Context context, String action, String channelId) {
        AndroidHost host = current;
        if (host == null || host.page == null) {
            VoiceCallService.end(context);
            return;
        }
        host.send("call-action", message -> message.put("action", action).put("channelId", channelId));
    }

    void reset() {
        call = null;
        showCall();
        WebMessagePort previous = page;
        page = null;
        if (previous != null) previous.close();
    }

    void destroy() {
        reset();
        if (current == this) current = null;
    }

    private interface Fields {
        void put(JSONObject message) throws JSONException;
    }

    private void send(String type, Fields fields) {
        if (page == null) return;
        try {
            JSONObject message = new JSONObject().put("type", type);
            fields.put(message);
            page.postMessage(new WebMessage(message.toString()));
        } catch (JSONException | IllegalStateException closed) {
            // The page left while the message was built.
        }
    }
}
