package io.github.bernardokcosta.veyvox;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.Context;
import android.content.Intent;
import android.graphics.drawable.Icon;
import android.service.notification.StatusBarNotification;

import org.json.JSONObject;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.UUID;

/**
 * The notifications for messages and incoming calls that the page asks for.
 * The page has already applied mutes, notification levels and Do Not Disturb.
 */
final class AlertNotifications {
    static final String EXTRA_ORIGIN = "origin";
    static final String EXTRA_USER = "user";
    static final String EXTRA_CHANNEL = "channel";
    static final String EXTRA_SPACE = "space";
    static final String EXTRA_ACCEPT = "accept";

    /**
     * Other apps can open the exported Activity with any extras. Opening a
     * conversation is harmless, answering a call is not, so only a button made
     * by this process may do that.
     */
    static final String ACCEPT_TOKEN = UUID.randomUUID().toString();

    private static final String INCOMING_CALL = "incoming_call";
    private static final List<String> KINDS = Arrays.asList("dm", "mention", "channel", INCOMING_CALL);
    private static final String ID = "[0-9A-Za-z_@-]{1,64}";
    private static final String MESSAGE_TAG = "message:";
    private static final String CALL_TAG = "ring:";
    private static final int NOTIFICATION_ID = 4203;
    private static final long RING_MS = 60_000;

    static boolean isId(String value) {
        return value != null && value.matches(ID);
    }

    private static NotificationManager manager(Context context) {
        return context.getSystemService(NotificationManager.class);
    }

    /** Also renames them when the language changes; the user's own choices for each stay. */
    static void createChannels(Context context) {
        channel(context, "veyvox_dm", "channelDm", NotificationManager.IMPORTANCE_HIGH);
        channel(context, "veyvox_mention", "channelMention", NotificationManager.IMPORTANCE_HIGH);
        channel(context, "veyvox_channel", "channelChannel", NotificationManager.IMPORTANCE_DEFAULT);
        channel(context, "veyvox_incoming_call", "channelIncomingCall", NotificationManager.IMPORTANCE_HIGH);
    }

    private static void channel(Context context, String id, String label, int importance) {
        NotificationChannel channel = new NotificationChannel(id, HostLabels.get(context, label), importance);
        // The page plays Veyvox's own cues, at the volume chosen there.
        channel.setSound(null, null);
        channel.enableVibration(importance == NotificationManager.IMPORTANCE_HIGH);
        channel.setLockscreenVisibility(Notification.VISIBILITY_PRIVATE);
        manager(context).createNotificationChannel(channel);
    }

    static void post(Context context, String origin, JSONObject alert) {
        String kind = alert.optString("kind");
        String title = HostLabels.clip(alert.optString("title"), 100);
        String body = HostLabels.clip(alert.optString("body"), 300);
        String channelId = alert.optString("channelId");
        boolean conversation = isId(channelId);
        boolean ringing = INCOMING_CALL.equals(kind);
        if (!KINDS.contains(kind) || title.isEmpty() || (ringing && !conversation)) return;
        createChannels(context);

        // One notification per conversation: the newest message replaces it.
        String tag = (ringing ? CALL_TAG : MESSAGE_TAG) + (conversation ? channelId : "");
        Intent open = new Intent(context, VeyvoxActivity.class)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_CLEAR_TOP | Intent.FLAG_ACTIVITY_SINGLE_TOP);
        if (conversation) {
            open.putExtra(EXTRA_ORIGIN, origin)
                .putExtra(EXTRA_CHANNEL, channelId)
                .putExtra(EXTRA_USER, alert.optString("userId"))
                .putExtra(EXTRA_SPACE, alert.optString("spaceId"));
        }
        String channel = "veyvox_" + kind;
        Notification.Builder builder = builder(context, channel, title, body)
            .setStyle(new Notification.BigTextStyle().bigText(body))
            .setContentIntent(activity(context, tag, open.setAction("open")))
            .setAutoCancel(true)
            .setCategory(ringing ? Notification.CATEGORY_CALL : Notification.CATEGORY_MESSAGE)
            .setVisibility(Notification.VISIBILITY_PRIVATE)
            .setPublicVersion(builder(context, channel, context.getString(R.string.app_name),
                HostLabels.get(context, ringing ? "channelIncomingCall" : "newMessage")).build());
        if (ringing) {
            Intent accept = new Intent(open).setAction("accept").putExtra(EXTRA_ACCEPT, ACCEPT_TOKEN);
            // If the process is suspended, nobody is left to withdraw it.
            builder.setTimeoutAfter(RING_MS)
                .addAction(button(context, "decline",
                    NotificationActionReceiver.intent(context, NotificationActionReceiver.DECLINE, channelId)))
                .addAction(button(context, "accept", activity(context, tag, accept)));
        }
        manager(context).notify(tag, NOTIFICATION_ID, builder.build());
    }

    private static Notification.Builder builder(Context context, String channel, String title, String text) {
        return new Notification.Builder(context, channel)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(title)
            .setContentText(text);
    }

    private static Notification.Action button(Context context, String label, PendingIntent intent) {
        return new Notification.Action.Builder((Icon) null, HostLabels.get(context, label), intent).build();
    }

    private static PendingIntent activity(Context context, String tag, Intent intent) {
        return PendingIntent.getActivity(context, tag.hashCode(), intent,
            PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE);
    }

    static void clearMessages(Context context, String channelId) {
        manager(context).cancel(MESSAGE_TAG + channelId, NOTIFICATION_ID);
    }

    static void clearCall(Context context, String channelId) {
        manager(context).cancel(CALL_TAG + channelId, NOTIFICATION_ID);
    }

    /** Rings only make sense while the page that can answer them is there. */
    static void clearCalls(Context context) {
        clear(context, CALL_TAG);
    }

    /** Everything an account received: it signed out, or the server changed. */
    static void clearAll(Context context) {
        clear(context, CALL_TAG);
        clear(context, MESSAGE_TAG);
    }

    private static void clear(Context context, String prefix) {
        for (String id : shown(context, prefix)) manager(context).cancel(prefix + id, NOTIFICATION_ID);
    }

    /** Conversations with a notification, some from before this process started. */
    static List<String> conversations(Context context) {
        List<String> ids = shown(context, MESSAGE_TAG);
        ids.remove("");
        return ids;
    }

    private static List<String> shown(Context context, String prefix) {
        List<String> ids = new ArrayList<>();
        for (StatusBarNotification notification : manager(context).getActiveNotifications()) {
            String tag = notification.getTag();
            if (notification.getId() == NOTIFICATION_ID && tag != null && tag.startsWith(prefix)) {
                ids.add(tag.substring(prefix.length()));
            }
        }
        return ids;
    }
}
