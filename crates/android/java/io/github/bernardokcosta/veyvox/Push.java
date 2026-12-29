package io.github.bernardokcosta.veyvox;

import android.app.Activity;
import android.app.BroadcastOptions;
import android.app.PendingIntent;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.content.pm.ResolveInfo;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;

import java.util.ArrayList;
import java.util.List;

/**
 * Asks another app to deliver what a server says while this one is closed, by the rules of
 * UnifiedPush (https://unifiedpush.org/developers/spec/android/). What it answers comes to
 * {@link PushReceiver}.
 */
final class Push {
    static final String TOKEN = "token";
    static final String ID = "id";

    private static final String THEIRS = "org.unifiedpush.android.distributor.";
    private static final String REGISTER = THEIRS + "REGISTER";
    /** Opens what somebody chose for all of their apps, or lets them choose. */
    private static final Uri CHOICE = Uri.parse("unifiedpush://link");
    /** It is not there. Android lets nobody else send what names it. */
    private static final String NOBODY = "org.unifiedpush.dummy_app";
    private static final String IDENTITY = "pi";

    private Push() {}

    /**
     * The app that delivers: the last one for as long as it is there, or the one that is chosen
     * now. Null if there is none. Waits for a person if there are several.
     */
    static String through(Context context, String last) {
        List<String> all = new ArrayList<>();
        for (ResolveInfo app : context.getPackageManager()
                .queryBroadcastReceivers(new Intent(REGISTER), PackageManager.GET_RESOLVED_FILTER)) {
            all.add(app.activityInfo.packageName);
        }
        if (all.isEmpty()) return null;
        if (last != null && all.contains(last)) return last;
        String chosen = all.size() == 1 ? null : choose();
        return chosen != null && all.contains(chosen) ? chosen : all.get(0);
    }

    private static String choose() {
        Dialogs.Answer answer = Dialogs.ask((activity, number) ->
            activity.startActivityForResult(new Intent(Intent.ACTION_VIEW, CHOICE), number));
        if (answer == null || answer.result != Activity.RESULT_OK || answer.data == null) {
            return null;
        }
        PendingIntent from = identity(answer.data);
        return from == null ? null : from.getCreatorPackage();
    }

    @SuppressWarnings("deprecation") // the other one is there from Android 13 on, with a defect
    private static PendingIntent identity(Intent data) {
        return data.getParcelableExtra(IDENTITY);
    }

    static void begin(Context context, String through, String token, String key) {
        say(context, through, new Intent(REGISTER).putExtra(TOKEN, token).putExtra("vapid", key));
    }

    static void end(Context context, String through, String token) {
        say(context, through, new Intent(THEIRS + "UNREGISTER").putExtra(TOKEN, token));
    }

    /** Says that something arrived, or it may be delivered again. */
    static void thank(Context context, String through, String token, String id) {
        say(context, through,
            new Intent(THEIRS + "MESSAGE_ACK").putExtra(TOKEN, token).putExtra(ID, id));
    }

    /** They want to know who says it. */
    private static void say(Context context, String through, Intent words) {
        words.setPackage(through).addFlags(Intent.FLAG_INCLUDE_STOPPED_PACKAGES);
        if (Build.VERSION.SDK_INT >= 34) {
            Bundle shares = BroadcastOptions.makeBasic().setShareIdentityEnabled(true).toBundle();
            context.sendBroadcast(words, null, shares);
        } else {
            words.putExtra(IDENTITY, PendingIntent.getBroadcast(context, 0,
                new Intent().setPackage(NOBODY), PendingIntent.FLAG_IMMUTABLE));
            context.sendBroadcast(words);
        }
    }
}
