package io.github.bernardokcosta.veyvox;

import android.Manifest;
import android.app.Activity;
import android.app.NotificationManager;
import android.content.ActivityNotFoundException;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.pm.PackageManager;
import android.net.Uri;
import android.os.Build;
import android.provider.Settings;

import org.json.JSONException;
import org.json.JSONObject;

/** Reads the state of the app's permissions, asks for them and opens their settings. */
final class AndroidPermissions {
    static final int REQUEST = 4;
    private static final String NOTIFICATIONS = "android.permission.POST_NOTIFICATIONS"; // API 33
    private static final String BLUETOOTH = "android.permission.BLUETOOTH_CONNECT"; // API 31

    private final Activity activity;
    private final SharedPreferences denied;
    private boolean requesting;

    AndroidPermissions(Activity activity) {
        this.activity = activity;
        denied = activity.getSharedPreferences("denied-permissions", Context.MODE_PRIVATE);
    }

    String state(String permission) {
        boolean granted = activity.checkSelfPermission(permission) == PackageManager.PERMISSION_GRANTED;
        boolean explain = !granted && activity.shouldShowRequestPermissionRationale(permission);
        // Android stops asking for an explanation at the second denial, so the
        // first one is remembered; a grant, even for one time, starts over.
        if (explain) denied.edit().putBoolean(permission, true).apply();
        else if (granted) denied.edit().remove(permission).apply();
        return PermissionState.of(granted, explain, denied.contains(permission));
    }

    private String notifications() {
        boolean enabled = activity.getSystemService(NotificationManager.class).areNotificationsEnabled();
        return PermissionState.ofNotifications(Build.VERSION.SDK_INT, enabled,
            Build.VERSION.SDK_INT < 33 ? PermissionState.GRANTED : state(NOTIFICATIONS));
    }

    void describe(JSONObject message) throws JSONException {
        message.put("notifications", notifications())
            .put("microphone", state(Manifest.permission.RECORD_AUDIO))
            .put("camera", state(Manifest.permission.CAMERA));
        // Before Android 12 the headset needs no answer from the user.
        if (Build.VERSION.SDK_INT >= 31) message.put("bluetooth", state(BLUETOOTH));
    }

    boolean requesting() {
        return requesting;
    }

    /** Ask, or open the settings where asking no longer shows a dialog. */
    void request(String name) {
        if (requesting) return;
        if ("notifications".equals(name)) {
            if (PermissionState.BLOCKED.equals(notifications())) openSettings(true);
            else ask(NOTIFICATIONS);
        } else if ("bluetooth".equals(name) && Build.VERSION.SDK_INT >= 31) {
            if (PermissionState.BLOCKED.equals(state(BLUETOOTH))) openSettings(false);
            else ask(BLUETOOTH);
        }
    }

    private void ask(String permission) {
        requesting = true;
        activity.requestPermissions(new String[] { permission }, REQUEST);
    }

    void answered() {
        requesting = false;
    }

    void openSettings(boolean notifications) {
        Intent settings = notifications
            ? new Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS)
                .putExtra(Settings.EXTRA_APP_PACKAGE, activity.getPackageName())
            : new Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                Uri.fromParts("package", activity.getPackageName(), null));
        try {
            activity.startActivity(settings);
        } catch (ActivityNotFoundException | SecurityException unavailable) {
            // A device without that screen keeps the state it shows.
        }
    }
}
