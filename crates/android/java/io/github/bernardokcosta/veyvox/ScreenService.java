package io.github.bernardokcosta.veyvox;

import android.app.Notification;
import android.app.Service;
import android.content.Context;
import android.content.Intent;
import android.content.pm.ServiceInfo;
import android.os.Build;
import android.os.IBinder;
import android.util.Log;

import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;

/** Shows that the screen is shared. Android gives it to nobody without this. */
public final class ScreenService extends Service {
    private static final int NUMBER = 4201;
    private static final long PATIENCE_S = 5;

    /** Whoever waits until it is in front. */
    private static volatile CountDownLatch isDecided = new CountDownLatch(0);
    private static volatile boolean isShown;

    /** Whether it is shown now. Waits for the main thread, which a person just had. */
    static boolean begin(Context context) {
        CountDownLatch decided = new CountDownLatch(1);
        isDecided = decided;
        isShown = false;
        try {
            context.startService(new Intent(context, ScreenService.class));
            return decided.await(PATIENCE_S, TimeUnit.SECONDS) && isShown;
        } catch (InterruptedException error) {
            Thread.currentThread().interrupt();
            return false;
        } catch (RuntimeException error) {
            Log.w(Shell.TAG, "the screen cannot be shared now", error);
            return false;
        }
    }

    static void end(Context context) {
        context.stopService(new Intent(context, ScreenService.class));
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int number) {
        try {
            Notification notice = Shell.notices().screen();
            if (Build.VERSION.SDK_INT >= 29) {
                startForeground(NUMBER, notice, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PROJECTION);
            } else {
                startForeground(NUMBER, notice);
            }
            isShown = true;
        } catch (RuntimeException error) {
            Log.w(Shell.TAG, "the screen cannot be shared now", error);
            stopSelf();
        }
        isDecided.countDown();
        return START_NOT_STICKY;
    }

    @Override
    public IBinder onBind(Intent intent) {
        return null;
    }
}
