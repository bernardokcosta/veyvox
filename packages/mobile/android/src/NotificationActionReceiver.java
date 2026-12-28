package io.github.bernardokcosta.veyvox;

import android.app.PendingIntent;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;

/** Hands a notification button to the page. Not exported: only our own PendingIntents reach it. */
public final class NotificationActionReceiver extends BroadcastReceiver {
    static final String MUTE = "mute";
    static final String UNMUTE = "unmute";
    static final String LEAVE = "leave";
    static final String DECLINE = "decline";
    private static final String EXTRA_CHANNEL = "channel";

    static PendingIntent intent(Context context, String action, String channelId) {
        return PendingIntent.getBroadcast(context, String.valueOf(channelId).hashCode(),
            new Intent(context, NotificationActionReceiver.class).setAction(action).putExtra(EXTRA_CHANNEL, channelId),
            PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE);
    }

    @Override
    public void onReceive(Context context, Intent intent) {
        AndroidHost.notificationAction(context, intent.getAction(), intent.getStringExtra(EXTRA_CHANNEL));
    }
}
