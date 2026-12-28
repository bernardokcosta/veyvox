package io.github.bernardokcosta.veyvox;

import android.app.Activity;
import android.content.Context;
import android.content.Intent;
import android.net.Uri;
import android.os.Build;
import android.webkit.WebMessage;
import android.webkit.WebMessagePort;
import android.webkit.WebView;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.util.function.BooleanSupplier;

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
    private final AndroidPermissions permissions;
    private final BooleanSupplier dialogOpen;
    private final PageTheme pageTheme;
    private final GamePresentation presentation;
    private WebMessagePort page;
    private boolean visible;
    private VoiceCallService.Call call;
    /** The conversation of a tapped notification, until a page can open it. */
    private Fields opened;
    /** The direct message whose ring the user accepted, until the Activity is on screen. */
    private String accepted;

    /** `dialogOpen` tells whether another permission dialog is up: Android drops a second one. */
    AndroidHost(Activity activity, BooleanSupplier dialogOpen, PageTheme pageTheme) {
        this.activity = activity;
        this.dialogOpen = dialogOpen;
        this.pageTheme = pageTheme;
        presentation = new GamePresentation(activity);
        permissions = new AndroidPermissions(activity);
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
                handle(origin, message.getData());
            }
        });
        // Only the selected origin's top-level document receives this port.
        view.postWebMessage(new WebMessage(PORT_MESSAGE, new WebMessagePort[] { channel[1] }), Uri.parse(origin));
        send("ready", message -> message.put("version", 1).put("apiLevel", Build.VERSION.SDK_INT)
            .put("presentation", true)
            .put("alerts", new JSONArray(AlertNotifications.conversations(activity))));
        send("permissions", permissions::describe);
        systemThemeChanged();
        openConversation();
    }

    /** WebView's own `prefers-color-scheme` does not follow the system on every version. */
    void systemThemeChanged() {
        send("system-theme", message -> message.put("dark", ShellTheme.systemDark(activity)));
    }

    private void handle(String origin, String data) {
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
                AlertNotifications.createChannels(activity);
                break;
            case "request":
                if (visible && !dialogOpen.getAsBoolean()) permissions.request(request.optString("permission"));
                break;
            case "open-settings":
                if (visible) permissions.openSettings(false);
                break;
            case "theme":
                if (request.opt("dark") instanceof Boolean) pageTheme.changed(request.optBoolean("dark"));
                break;
            case "presentation":
                presentation.set(request.optBoolean("immersive"), request.optString("orientation"),
                    request.optBoolean("keepAwake"));
                break;
            case "notify":
                AlertNotifications.post(activity, origin, request);
                break;
            case "clear":
                AlertNotifications.clearMessages(activity, request.optString("channelId"));
                break;
            case "clear-call":
                AlertNotifications.clearCalls(activity);
                break;
            case "clear-all":
                opened = null;
                AlertNotifications.clearAll(activity);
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

    /** Android shows the bars again for a dialog or the keyboard. */
    void windowFocused() {
        presentation.restore();
    }

    void resumed() {
        visible = true;
        // The user may be back from the Android settings, or a one-time grant ended.
        send("permissions", permissions::describe);
        if (accepted != null) {
            String channelId = accepted;
            accepted = null;
            send("call-action", message -> message.put("action", "accept").put("channelId", channelId));
        }
        // The background could not start the service, or add the microphone.
        showCall();
    }

    void stopped() {
        visible = false;
    }

    void permissionsChanged() {
        permissions.answered();
        send("permissions", permissions::describe);
        showCall();
    }

    boolean requestingPermission() {
        return permissions.requesting();
    }

    /** Tell the page why a capture request it made was refused. */
    void mediaDenied(String reason) {
        send("media-denied", message -> message.put("reason", reason));
    }

    /** Whether Android would show no dialog for this permission any more. */
    boolean blocked(String permission) {
        return PermissionState.BLOCKED.equals(permissions.state(permission));
    }

    /**
     * A tapped notification, or any app that started the exported Activity:
     * nothing here is trusted beyond opening a conversation of the selected
     * server, and the page checks the account and the conversation again.
     */
    boolean opened(Intent intent, String origin) {
        String channelId;
        String userId;
        String spaceId;
        String accept;
        try {
            if (origin == null || !origin.equals(intent.getStringExtra(AlertNotifications.EXTRA_ORIGIN))) return false;
            channelId = intent.getStringExtra(AlertNotifications.EXTRA_CHANNEL);
            userId = intent.getStringExtra(AlertNotifications.EXTRA_USER);
            spaceId = intent.getStringExtra(AlertNotifications.EXTRA_SPACE);
            accept = intent.getStringExtra(AlertNotifications.EXTRA_ACCEPT);
        } catch (RuntimeException unreadable) {
            return false;
        }
        if (!AlertNotifications.isId(channelId) || !AlertNotifications.isId(userId)) return false;
        opened = message -> message.put("channelId", channelId).put("userId", userId)
            .put("spaceId", AlertNotifications.isId(spaceId) ? spaceId : null);
        if (AlertNotifications.ACCEPT_TOKEN.equals(accept)) {
            AlertNotifications.clearCall(activity, channelId);
            // Answered once on screen: Android gives the microphone only there.
            accepted = channelId;
        }
        openConversation();
        return true;
    }

    private void openConversation() {
        if (page == null || opened == null) return;
        send("open", opened);
        opened = null;
    }

    /** Another server was chosen: nothing of the previous one may stay or open. */
    void forgetServer() {
        opened = null;
        accepted = null;
        AlertNotifications.clearAll(activity);
    }

    private void showCall() {
        if (call == null) VoiceCallService.end(activity);
        else VoiceCallService.show(activity, call, visible,
            () -> send("error", message -> message.put("code", "call_service_denied")));
    }

    /** A notification button. Without a page there is no call left to act on. */
    static void notificationAction(Context context, String action, String channelId) {
        if (NotificationActionReceiver.DECLINE.equals(action)) AlertNotifications.clearCall(context, channelId);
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
        presentation.set(false, "any", false);
        AlertNotifications.clearCalls(activity);
        WebMessagePort previous = page;
        page = null;
        if (previous != null) previous.close();
    }

    void destroy() {
        reset();
        if (current == this) current = null;
    }

    interface PageTheme {
        void changed(boolean dark);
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
