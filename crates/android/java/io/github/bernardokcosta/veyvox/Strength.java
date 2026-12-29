package io.github.bernardokcosta.veyvox;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.os.Build;
import android.os.PowerManager;

import org.json.JSONException;
import org.json.JSONObject;

/**
 * Tells how much the phone can do: less while it is warm, or while somebody spares the battery.
 * A phone that gets too hot slows down everything, and the sound of a call breaks up.
 */
final class Strength {
    private final PowerManager power;
    private int heat;
    private String told = "";

    /** Everything happens on the main thread. `whenSparing` runs when that begins or ends. */
    Strength(Context app, Runnable whenSparing) {
        power = app.getSystemService(PowerManager.class);
        app.registerReceiver(new BroadcastReceiver() {
            @Override
            public void onReceive(Context context, Intent intent) {
                look();
                whenSparing.run();
            }
        }, new IntentFilter(PowerManager.ACTION_POWER_SAVE_MODE_CHANGED));
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            power.addThermalStatusListener(app.getMainExecutor(), next -> {
                heat = next;
                look();
            });
        }
        look();
    }

    private void look() {
        String effort = effort(heat, power.isPowerSaveMode());
        if (effort.equals(told)) return;
        told = effort;
        try {
            Shell.tell(new JSONObject().put("tell", "strength").put("effort", effort));
        } catch (JSONException error) {
            throw new IllegalStateException(error);
        }
    }

    private static String effort(int heat, boolean isSparing) {
        if (heat >= PowerManager.THERMAL_STATUS_SEVERE) return "least";
        if (heat >= PowerManager.THERMAL_STATUS_MODERATE || isSparing) return "spare";
        return "full";
    }
}
