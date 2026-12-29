package io.github.bernardokcosta.veyvox;

import android.app.NotificationManager;
import android.app.Service;
import android.content.Context;
import android.content.Intent;
import android.net.wifi.WifiManager;
import android.os.Build;
import android.os.IBinder;
import android.os.PowerManager;
import android.util.Log;

import org.json.JSONObject;

/**
 * Keeps a call going while somebody does something else, and shows it. The call itself is in
 * Rust, and does not need this to go on.
 */
public final class CallService extends Service {
    private static final int NUMBER = 4202;
    // ServiceInfo.FOREGROUND_SERVICE_TYPE_*, which Android 9 does not have.
    private static final int PLAYS = 0x2;
    private static final int HEARS = 0x80;

    /** All of these belong to the main thread. */
    private static JSONObject call;
    private static CallService running;
    private static int types;

    private PowerManager.WakeLock awake;
    private WifiManager.WifiLock connected;

    /** Shows this call, or none. Called on the main thread. */
    static void show(Context context, JSONObject next) {
        call = next;
        if (next == null) {
            context.stopService(new Intent(context, CallService.class));
            return;
        }
        boolean isEnough = running != null && (types & wanted()) == wanted();
        // Android starts it, and lets it hear, only while the app is on the screen.
        if (!isEnough && Shell.isSeen()) {
            try {
                // Not `startForegroundService`: that ends the app if the call is over before the
                // service is there.
                context.startService(new Intent(context, CallService.class));
                return;
            } catch (RuntimeException error) {
                Log.w(Shell.TAG, "the call is not kept going", error);
            }
        }
        if (running != null) {
            running.getSystemService(NotificationManager.class)
                .notify(NUMBER, Shell.notices().call(call));
        }
    }

    /** Somebody came back to the app, which may be allowed more now. */
    static void look(Context context) {
        if (call != null) show(context, call);
    }

    /** Whoever only listens to a call may not have allowed the microphone. */
    private static int wanted() {
        if (Build.VERSION.SDK_INT < 29) return 0;
        boolean hears = Build.VERSION.SDK_INT >= 30 && Shell.isAllowed("microphone");
        return hears ? PLAYS | HEARS : PLAYS;
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int number) {
        int wanted = wanted();
        boolean isShown = call != null
            && (enter(wanted) || ((wanted & HEARS) != 0 && enter(PLAYS)));
        if (isShown) stayAwake();
        else stopSelf();
        return START_NOT_STICKY;
    }

    private boolean enter(int next) {
        try {
            if (next == 0) startForeground(NUMBER, Shell.notices().call(call));
            else startForeground(NUMBER, Shell.notices().call(call), next);
        } catch (RuntimeException error) {
            // Somebody left the app meanwhile, or it may not use the microphone now.
            Log.w(Shell.TAG, "the call is not kept going like this", error);
            return false;
        }
        running = this;
        types = next;
        return true;
    }

    /** A phone in a pocket sleeps, and its network with it. */
    @SuppressWarnings("deprecation") // the better one needs Android 10
    private void stayAwake() {
        if (awake != null) return;
        awake = getSystemService(PowerManager.class)
            .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "veyvox:call");
        awake.acquire();
        connected = getApplicationContext().getSystemService(WifiManager.class)
            .createWifiLock(Build.VERSION.SDK_INT >= 29
                ? WifiManager.WIFI_MODE_FULL_LOW_LATENCY
                : WifiManager.WIFI_MODE_FULL_HIGH_PERF, "veyvox:call");
        connected.acquire();
    }

    /** Somebody swiped the app away, and wants its call to end. */
    @Override
    public void onTaskRemoved(Intent intent) {
        Shell.tell("pressed", "button", "leave", "about", "", "text", "");
    }

    @Override
    public void onDestroy() {
        if (awake != null) {
            awake.release();
            connected.release();
        }
        if (running == this) {
            running = null;
            types = 0;
        }
        super.onDestroy();
    }

    @Override
    public IBinder onBind(Intent intent) {
        return null;
    }
}
