package io.github.bernardokcosta.veyvox;

import android.app.PendingIntent;
import android.app.RemoteInput;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.os.Build;
import android.os.Bundle;

import org.json.JSONObject;

/** Hears of the buttons on notifications. No other app can reach it. */
public final class Buttons extends BroadcastReceiver {
    private static final String TAG = "tag";

    static PendingIntent pressed(Context context, String name, String about, String tag) {
        Intent intent = new Intent(context, Buttons.class)
            .setAction(name)
            .putExtra(Notices.ABOUT, about)
            .putExtra(TAG, tag);
        // Android writes what somebody answers into this one.
        boolean isFilled = Notices.REPLY.equals(name) && Build.VERSION.SDK_INT >= 31;
        return PendingIntent.getBroadcast(context, tag.hashCode(), intent,
            PendingIntent.FLAG_UPDATE_CURRENT
                | (isFilled ? PendingIntent.FLAG_MUTABLE : PendingIntent.FLAG_IMMUTABLE));
    }

    @Override
    public void onReceive(Context context, Intent intent) {
        String name = intent.getAction();
        String tag = intent.getStringExtra(TAG);
        String about = intent.getStringExtra(Notices.ABOUT);
        if (name == null || tag == null || about == null) return;
        if (Notices.STOP_SCREEN.equals(name)) {
            if (Shell.isRunning()) Shell.screens().lose();
            return;
        }
        Bundle answers = RemoteInput.getResultsFromIntent(intent);
        CharSequence text = answers == null ? null : answers.getCharSequence(Notices.REPLY);
        JSONObject words = Shell.words("pressed",
            "button", name,
            "about", about,
            "text", text == null ? "" : text.toString());
        // That of a call that goes on belongs to its service.
        boolean isLeft = about.isEmpty();
        // Android stops the connection of a page that nobody sees, so then this makes its own.
        boolean isAlone = !Shell.isSeen();
        boolean isReply = Notices.REPLY.equals(name);
        // Android ended the app since it was shown, or it was closed already.
        if (!Shell.isRunning()) Shell.prepare(context);
        // It is said twice, which changes nothing. A reply would be there twice.
        else if (!isAlone || !isReply) Shell.tell(words);
        if (isLeft) return;
        PendingResult pending = goAsync();
        new Thread(() -> {
            try {
                boolean isDone = !isAlone || Shell.press(words.toString());
                if (!isDone && isReply) Shell.notices().lament(about, tag);
                else clear(name, tag);
            } finally {
                pending.finish();
            }
        }, "press").start();
    }

    private static void clear(String name, String tag) {
        if (Notices.REPLY.equals(name)) Shell.notices().answered(tag);
        else Shell.notices().withdraw(tag);
    }
}
