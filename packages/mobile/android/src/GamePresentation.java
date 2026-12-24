package io.github.bernardokcosta.veyvox;

import android.app.Activity;
import android.content.pm.ActivityInfo;
import android.view.View;
import android.view.WindowManager;

/** The screen as the game in the page asked for it: no system bars, one orientation, staying on. */
final class GamePresentation {
    @SuppressWarnings("deprecation") // the replacement needs Android 11
    private static final int IMMERSIVE = View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY
        | View.SYSTEM_UI_FLAG_FULLSCREEN | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION;

    private final Activity activity;
    private boolean immersive;

    GamePresentation(Activity activity) {
        this.activity = activity;
    }

    void set(boolean immersive, String orientation, boolean keepAwake) {
        if (this.immersive != immersive) {
            this.immersive = immersive;
            apply();
        }
        int requested = requestedOrientation(orientation);
        if (activity.getRequestedOrientation() != requested) activity.setRequestedOrientation(requested);
        if (keepAwake) activity.getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        else activity.getWindow().clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
    }

    void restore() {
        if (immersive) apply();
    }

    /** Either way up, whatever the rotation lock says; otherwise the system decides again. */
    static int requestedOrientation(String orientation) {
        if ("landscape".equals(orientation)) return ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE;
        if ("portrait".equals(orientation)) return ActivityInfo.SCREEN_ORIENTATION_SENSOR_PORTRAIT;
        return ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED;
    }

    /** ShellTheme keeps the colours of the bars in the same flags. */
    @SuppressWarnings("deprecation")
    private void apply() {
        View decor = activity.getWindow().getDecorView();
        int flags = decor.getSystemUiVisibility();
        decor.setSystemUiVisibility(immersive ? flags | IMMERSIVE : flags & ~IMMERSIVE);
    }
}
