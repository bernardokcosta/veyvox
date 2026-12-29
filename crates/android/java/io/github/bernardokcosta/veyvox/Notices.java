package io.github.bernardokcosta.veyvox;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.RemoteInput;
import android.content.ContentResolver;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.graphics.drawable.Icon;
import android.media.AudioAttributes;
import android.media.AudioManager;
import android.media.MediaPlayer;
import android.net.Uri;
import android.os.Build;
import android.service.notification.StatusBarNotification;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.util.UUID;

/**
 * What the app shows while somebody uses something else. Rust decided already that it is worth
 * it: `docs/systems/mobile-native.md`.
 */
final class Notices {
    static final String ABOUT = "about";
    private static final String PROOF = "proof";
    static final String REPLY = "reply";
    static final String STOP_SCREEN = "stopScreen";

    private static final String CALL = "call";
    /** Those that Android has to make noise for: the app does not run. */
    private static final String RINGS_CLOSED = "incoming_call_closed";
    private static final String SCREEN = "screen";
    private static final int NUMBER = 4203;
    /** Somebody who does not answer for this long is not there. */
    private static final long RINGS_FOR_MS = 60_000;
    private static final long SHOWN_AFTER_MS = 500;
    /** Android gives little time to whoever only says something. */
    private static final long LONGEST_SOUND_MS = 3000;

    private final Context context;
    private final Labels labels;
    private final NotificationManager system;

    /**
     * Other apps can open the activity with whatever they like in it. To answer a call it has to
     * come from here, and Android may have ended the app since then.
     */
    private final String proof;

    Notices(Context context, Labels labels) {
        this.context = context;
        proof = proof(context.getSharedPreferences("notices", Context.MODE_PRIVATE));
        this.labels = labels;
        system = context.getSystemService(NotificationManager.class);
        nameKinds();
    }

    private static String proof(SharedPreferences kept) {
        String proof = kept.getString(PROOF, null);
        if (proof == null) {
            proof = UUID.randomUUID().toString();
            kept.edit().putString(PROOF, proof).apply();
        }
        return proof;
    }

    /** Whether something that opened the app is from one of these. */
    boolean isOwn(Intent intent) {
        return proof.equals(intent.getStringExtra(PROOF));
    }

    /** Also gives them other names when the language changes. What somebody chose for each stays. */
    void nameKinds() {
        kind("dm", labels.get("kindDirect", R.string.channel_dm),
            NotificationManager.IMPORTANCE_HIGH);
        kind("mention", labels.get("kindMention", R.string.channel_mention),
            NotificationManager.IMPORTANCE_HIGH);
        kind("channel", labels.get("kindChannel", R.string.channel_channel),
            NotificationManager.IMPORTANCE_DEFAULT);
        kind("incoming_call", labels.get("kindRing", R.string.channel_incoming_call),
            NotificationManager.IMPORTANCE_HIGH);
        kind(RINGS_CLOSED, labels.get("kindRingClosed", R.string.channel_incoming_call_closed),
            NotificationManager.IMPORTANCE_HIGH);
        kind(CALL, labels.get("kindCall", R.string.channel_call),
            NotificationManager.IMPORTANCE_LOW);
        kind("screen_share", labels.get("kindScreen", R.string.channel_screen),
            NotificationManager.IMPORTANCE_LOW);
    }

    private void kind(String id, String name, int importance) {
        NotificationChannel kind = new NotificationChannel("veyvox_" + id, name, importance);
        if (RINGS_CLOSED.equals(id)) {
            kind.setSound(sound(R.raw.call_ringing), new AudioAttributes.Builder()
                .setUsage(AudioAttributes.USAGE_NOTIFICATION_RINGTONE)
                .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
                .build());
        } else {
            // The app plays sounds of its own, as loud as somebody wants them.
            kind.setSound(null, null);
        }
        kind.enableVibration(importance == NotificationManager.IMPORTANCE_HIGH);
        kind.setShowBadge(importance != NotificationManager.IMPORTANCE_LOW);
        kind.setLockscreenVisibility(Notification.VISIBILITY_PRIVATE);
        system.createNotificationChannel(kind);
    }

    /** One about the same takes the place of the one before. */
    void show(JSONObject notice) throws JSONException {
        String shownAs = notice.getString("kind");
        boolean rings = "incoming_call".equals(shownAs);
        boolean isClosed = notice.optBoolean("isClosed");
        String kind = rings && isClosed ? RINGS_CLOSED : shownAs;
        String tag = notice.getString("tag");
        String about = notice.getString("about");
        String title = notice.getString("title");
        String text = notice.getString("text");
        Notification.Builder shown = builder(kind, title, text)
            .setStyle(new Notification.BigTextStyle().bigText(text))
            .setContentIntent(opens("open", about, tag))
            .setAutoCancel(true)
            .setCategory(rings ? Notification.CATEGORY_CALL : Notification.CATEGORY_MESSAGE)
            .setPublicVersion(builder(kind, context.getString(R.string.app_name), rings
                ? labels.get("kindRing", R.string.channel_incoming_call)
                : labels.get("newMessage", R.string.new_message)).build());
        if (rings) {
            // If the app sleeps, nobody is left to take it away.
            shown.setTimeoutAfter(RINGS_FOR_MS);
            ring(shown, notice, about, tag);
        }
        if (notice.optBoolean("canReply")) {
            RemoteInput input = new RemoteInput.Builder(REPLY)
                .setLabel(labels.get("reply", R.string.reply)).build();
            shown.addAction(new Notification.Action.Builder((Icon) null,
                labels.get("reply", R.string.reply), Buttons.pressed(context, REPLY, about, tag))
                .addRemoteInput(input).setAllowGeneratedReplies(true).build());
            shown.addAction(button("markRead", R.string.mark_read,
                Buttons.pressed(context, "markRead", about, tag)));
        }
        Notification done = shown.build();
        done.extras.putString(ABOUT, about);
        // It goes on until somebody does something.
        if (rings && isClosed) done.flags |= Notification.FLAG_INSISTENT;
        system.notify(tag, NUMBER, done);
        if (isClosed && !rings) sound(kind);
    }

    /** The sound that the app makes for a message, unless somebody wants it quiet. Waits for it. */
    private void sound(String kind) {
        NotificationChannel chosen = system.getNotificationChannel("veyvox_" + kind);
        boolean isWanted = system.areNotificationsEnabled()
            && chosen.getImportance() >= NotificationManager.IMPORTANCE_DEFAULT
            && system.getCurrentInterruptionFilter()
                == NotificationManager.INTERRUPTION_FILTER_ALL
            && context.getSystemService(AudioManager.class).getRingerMode()
                == AudioManager.RINGER_MODE_NORMAL;
        if (!isWanted) return;
        MediaPlayer player = MediaPlayer.create(context, R.raw.message,
            new AudioAttributes.Builder()
                .setUsage(AudioAttributes.USAGE_NOTIFICATION)
                .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
                .build(), AudioManager.AUDIO_SESSION_ID_GENERATE);
        if (player == null) return;
        try {
            player.start();
            Thread.sleep(Math.min(player.getDuration(), LONGEST_SOUND_MS));
        } catch (InterruptedException error) {
            Thread.currentThread().interrupt();
        } finally {
            player.release();
        }
    }

    private Uri sound(int resource) {
        return new Uri.Builder().scheme(ContentResolver.SCHEME_ANDROID_RESOURCE)
            .authority(context.getPackageName()).appendPath(String.valueOf(resource)).build();
    }

    private void ring(Notification.Builder shown, JSONObject notice, String about, String tag)
            throws JSONException {
        PendingIntent accept = opens("accept", about, tag);
        PendingIntent decline = Buttons.pressed(context, "decline", about, tag);
        Intent large = new Intent(context, RingActivity.class)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_NO_USER_ACTION)
            .putExtra(RingActivity.NAME, notice.getString("title"))
            .putExtra(RingActivity.TEXT, notice.getString("text"))
            .putExtra(RingActivity.TAG, tag)
            .putExtra(RingActivity.ACCEPT, accept)
            .putExtra(RingActivity.DECLINE, decline);
        shown.setFullScreenIntent(PendingIntent.getActivity(context, tag.hashCode(), large,
            PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE), true);
        shown.setOngoing(true);
        shown.addAction(button("decline", R.string.call_decline, decline));
        shown.addAction(button("accept", R.string.call_accept, accept));
    }

    /** Says that a reply was not sent: Android ended the app before somebody wrote it. */
    void lament(String about, String tag) {
        String text = labels.get("replyFailed", R.string.reply_failed);
        Notification sorry = builder("dm", context.getString(R.string.app_name), text)
            .setStyle(new Notification.BigTextStyle().bigText(text))
            .setContentIntent(opens("open", about, tag))
            .setAutoCancel(true)
            .build();
        sorry.extras.putString(ABOUT, about);
        system.notify(tag, NUMBER, sorry);
    }

    /** Everything that is there: a tag, and what it is about. */
    JSONArray shown() throws JSONException {
        JSONArray all = new JSONArray();
        for (StatusBarNotification notice : system.getActiveNotifications()) {
            String about = notice.getNotification().extras.getString(ABOUT);
            if (notice.getId() != NUMBER || about == null) continue;
            all.put(new JSONObject().put("tag", notice.getTag()).put("about", about));
        }
        return all;
    }

    /**
     * Takes one away that somebody just answered. Android keeps it, with a sign that the answer is
     * on its way, until it is shown anew, which happens a moment later. Waits for that.
     */
    void answered(String tag) {
        for (StatusBarNotification notice : system.getActiveNotifications()) {
            if (notice.getId() == NUMBER && tag.equals(notice.getTag())) {
                system.notify(tag, NUMBER,
                    Notification.Builder.recoverBuilder(context, notice.getNotification())
                        .setOnlyAlertOnce(true).build());
            }
        }
        try {
            Thread.sleep(SHOWN_AFTER_MS);
        } catch (InterruptedException error) {
            Thread.currentThread().interrupt();
        }
        withdraw(tag);
    }

    void withdraw(String tag) {
        system.cancel(tag, NUMBER);
        RingActivity.end(tag);
    }

    /** For the call that goes on. */
    Notification call(JSONObject call) {
        Notification.Builder shown = builder(CALL, call.optString("title"), call.optString("text"))
            .setContentIntent(returns())
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setCategory(Notification.CATEGORY_CALL)
            .setPublicVersion(builder(CALL, context.getString(R.string.app_name),
                call.optString("text")).build());
        long since = call.optLong("sinceMs");
        shown.setShowWhen(since > 0);
        if (since > 0) shown.setWhen(since).setUsesChronometer(true);
        if (call.optBoolean("canMute")) {
            shown.addAction(call.optBoolean("isMuted")
                ? button("unmute", R.string.call_unmute, pressed("unmute"))
                : button("mute", R.string.call_mute, pressed("mute")));
        }
        shown.addAction(button("leave", R.string.call_leave, pressed("leave")));
        return atOnce(shown).build();
    }

    /** For the screen that is shared. */
    Notification screen() {
        return atOnce(builder("screen_share",
                labels.get("screenTitle", R.string.screen_title),
                labels.get("screenText", R.string.screen_text))
            .setContentIntent(returns())
            .setOngoing(true)
            .setCategory(Notification.CATEGORY_SERVICE)
            .addAction(button("screenStop", R.string.screen_stop, pressed(STOP_SCREEN))))
            .build();
    }

    /** Android 12 waits some seconds before it shows one of a service. */
    private static Notification.Builder atOnce(Notification.Builder notice) {
        if (Build.VERSION.SDK_INT >= 31) {
            notice.setForegroundServiceBehavior(Notification.FOREGROUND_SERVICE_IMMEDIATE);
        }
        return notice;
    }

    private Notification.Builder builder(String kind, String title, String text) {
        return new Notification.Builder(context, "veyvox_" + kind)
            .setSmallIcon(R.drawable.ic_notification)
            .setColor(context.getColor(R.color.brand))
            .setContentTitle(title)
            .setContentText(text)
            .setVisibility(Notification.VISIBILITY_PRIVATE);
    }

    private Notification.Action button(String label, int fallback, PendingIntent does) {
        return new Notification.Action.Builder((Icon) null, labels.get(label, fallback), does)
            .build();
    }

    private PendingIntent pressed(String name) {
        return Buttons.pressed(context, name, "", CALL);
    }

    /** Opens the app at what a notification is about. */
    private PendingIntent opens(String action, String about, String tag) {
        Intent intent = new Intent(context, VeyvoxActivity.class)
            .setAction(action)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_CLEAR_TOP
                | Intent.FLAG_ACTIVITY_SINGLE_TOP)
            .putExtra(ABOUT, about)
            .putExtra(RingActivity.TAG, tag)
            .putExtra(PROOF, proof);
        return PendingIntent.getActivity(context, tag.hashCode(), intent,
            PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE);
    }

    /** Brings the app back as it was left. */
    private PendingIntent returns() {
        Intent intent = new Intent(Intent.ACTION_MAIN)
            .addCategory(Intent.CATEGORY_LAUNCHER)
            .setClass(context, VeyvoxActivity.class)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
        return PendingIntent.getActivity(context, 0, intent,
            PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE);
    }
}
