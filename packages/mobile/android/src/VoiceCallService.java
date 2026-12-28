package io.github.bernardokcosta.veyvox;

import android.Manifest;
import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.graphics.drawable.Icon;
import android.os.Build;
import android.os.IBinder;

/**
 * Keeps the process, and with it the call in the WebView, running while the
 * user is in a call and the app is not on screen. It holds no media: the page
 * owns the call, and the notification actions only ask it to act.
 */
public final class VoiceCallService extends Service {
    private static final String CHANNEL_ID = "veyvox_call";
    private static final int NOTIFICATION_ID = 4202;

    /** What the notification shows. */
    static final class Call {
        final String title;
        final String text;
        final boolean muted;
        final boolean canToggleMute;

        Call(String title, String text, boolean muted, boolean canToggleMute) {
            this.title = title;
            this.text = text;
            this.muted = muted;
            this.canToggleMute = canToggleMute;
        }
    }

    // One process and one page: the service reads the call its page reported.
    private static Call call;
    private static VoiceCallService running;
    private static int runningTypes;
    private static Runnable onDenied;

    static boolean active() {
        return call != null;
    }

    /**
     * Shows the call. A service starts, or adds the microphone type, only while
     * the Activity is on screen: Android refuses both from the background, and
     * a call joined with the app open is what the service is for.
     */
    static void show(Context context, Call next, boolean visible, Runnable denied) {
        call = next;
        onDenied = denied;
        if (visible && (running == null || !CallServicePolicy.covers(runningTypes, wantedTypes(context)))) {
            try {
                // Not startForegroundService: the app is on screen, and that form
                // crashes it when the call ends before the service has started.
                context.startService(new Intent(context, VoiceCallService.class));
            } catch (RuntimeException refused) {
                denied.run();
            }
        } else if (running != null) {
            running.getSystemService(NotificationManager.class).notify(NOTIFICATION_ID, running.notification());
        }
    }

    static void end(Context context) {
        if (call == null) return;
        call = null;
        onDenied = null;
        context.stopService(new Intent(context, VoiceCallService.class));
    }

    private static int wantedTypes(Context context) {
        return CallServicePolicy.types(Build.VERSION.SDK_INT,
            context.checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED);
    }

    @Override
    public IBinder onBind(Intent intent) {
        return null;
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int startId) {
        int wanted = wantedTypes(this);
        if (call == null || !(enterForeground(wanted)
            || (wanted != CallServicePolicy.types(Build.VERSION.SDK_INT, false)
                && enterForeground(CallServicePolicy.types(Build.VERSION.SDK_INT, false))))) {
            Runnable denied = onDenied;
            stopSelf();
            if (call != null && denied != null) denied.run();
        }
        return START_NOT_STICKY;
    }

    private boolean enterForeground(int types) {
        try {
            if (types == 0) startForeground(NOTIFICATION_ID, notification());
            else startForeground(NOTIFICATION_ID, notification(), types);
        } catch (RuntimeException refused) {
            // ForegroundServiceStartNotAllowedException (Android 12) when the app
            // left the screen meanwhile; SecurityException (Android 14) for a
            // microphone the app may not use now. The call itself goes on.
            return false;
        }
        running = this;
        runningTypes = types;
        return true;
    }

    private Notification notification() {
        NotificationChannel channel = new NotificationChannel(CHANNEL_ID,
            HostLabels.get(this, "channelCall"), NotificationManager.IMPORTANCE_LOW);
        channel.setShowBadge(false);
        getSystemService(NotificationManager.class).createNotificationChannel(channel);

        // The launcher intent brings the task back as it was left.
        Intent open = new Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER)
            .setClass(this, VeyvoxActivity.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
        Notification.Builder builder = builder(call.title)
            .setContentIntent(PendingIntent.getActivity(this, 0, open,
                PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE))
            .setVisibility(Notification.VISIBILITY_PRIVATE)
            .setPublicVersion(builder(getString(R.string.app_name)).build());
        if (call.canToggleMute) {
            builder.addAction(call.muted
                ? action(NotificationActionReceiver.UNMUTE, "unmute")
                : action(NotificationActionReceiver.MUTE, "mute"));
        }
        return builder.addAction(action(NotificationActionReceiver.LEAVE, "leave")).build();
    }

    private Notification.Builder builder(String title) {
        return new Notification.Builder(this, CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(title)
            .setContentText(call.text)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setShowWhen(false)
            .setCategory(Notification.CATEGORY_CALL);
    }

    private Notification.Action action(String action, String label) {
        return new Notification.Action.Builder((Icon) null, HostLabels.get(this, label),
            NotificationActionReceiver.intent(this, action, null)).build();
    }

    @Override
    public void onTaskRemoved(Intent rootIntent) {
        // Swiped away from the recent apps: the page goes, and the call with it.
        end(this);
    }

    @Override
    public void onDestroy() {
        if (running == this) {
            running = null;
            runningTypes = 0;
        }
        super.onDestroy();
    }
}
