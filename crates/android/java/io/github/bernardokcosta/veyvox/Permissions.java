package io.github.bernardokcosta.veyvox;

import android.Manifest;
import android.app.NotificationManager;
import android.content.ActivityNotFoundException;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.pm.PackageManager;
import android.net.Uri;
import android.os.Build;
import android.provider.Settings;
import android.util.Log;

import org.json.JSONException;
import org.json.JSONObject;

/** What the person allows the app. */
final class Permissions {
    static final String NOTICES = "notices";
    static final String BLUETOOTH = "bluetooth";

    private final Context context;
    /** Those that somebody refused once. Android does not say so. */
    private final SharedPreferences refused;

    Permissions(Context context) {
        this.context = context;
        refused = context.getSharedPreferences("refused-permissions", Context.MODE_PRIVATE);
    }

    JSONObject all() throws JSONException {
        JSONObject all = new JSONObject()
            .put(NOTICES, state(NOTICES))
            .put("microphone", state("microphone"))
            .put("camera", state("camera"));
        if (Build.VERSION.SDK_INT >= 31) all.put(BLUETOOTH, state(BLUETOOTH));
        return all;
    }

    private String state(String name) {
        if (isAllowed(name)) return "yes";
        String permission = permission(name);
        // Somebody turned it off where the app cannot turn it on.
        if (permission == null || isGranted(permission)) return "onlyInSettings";
        if (canExplain(permission)) return "no";
        return refused.getBoolean(permission, false) ? "onlyInSettings" : "notAsked";
    }

    /** Whether this is allowed, after asking if that can change it. Waits for the answer. */
    boolean allow(String name) {
        String permission = permission(name);
        if (permission == null) return isAllowed(name);
        // Android shows one question at a time, and drops the others.
        synchronized (this) {
            if (!isGranted(permission)) {
                Dialogs.Answer answer = Dialogs.ask((activity, number) ->
                    activity.requestPermissions(new String[] {permission}, number));
                // Whoever closes the question said nothing. They can be asked again.
                boolean isAnswered = answer != null && answer.result > 0;
                if (isAnswered && !isGranted(permission)) {
                    refused.edit().putBoolean(permission, true).apply();
                }
            }
        }
        return isAllowed(name);
    }

    boolean isAllowed(String name) {
        if (NOTICES.equals(name)) {
            return context.getSystemService(NotificationManager.class).areNotificationsEnabled();
        }
        String permission = permission(name);
        return permission == null || isGranted(permission);
    }

    private boolean isGranted(String permission) {
        return context.checkSelfPermission(permission) == PackageManager.PERMISSION_GRANTED;
    }

    /** Android says this between the first time that somebody refuses and the last. */
    private static boolean canExplain(String permission) {
        VeyvoxActivity activity = Shell.activity();
        return activity != null && activity.shouldShowRequestPermissionRationale(permission);
    }

    /** Opens what Android lets somebody choose for the app. */
    void openSettings() {
        Intent settings = new Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
            Uri.fromParts("package", context.getPackageName(), null));
        Shell.onMain(() -> {
            VeyvoxActivity activity = Shell.activity();
            if (activity == null) return;
            try {
                activity.startActivity(settings);
            } catch (ActivityNotFoundException | SecurityException error) {
                Log.w(Shell.TAG, "the phone has no such settings", error);
            }
        });
    }

    /** What Android calls it. Null if this version does not ask for it. */
    private static String permission(String name) {
        switch (name) {
            case "microphone":
                return Manifest.permission.RECORD_AUDIO;
            case "camera":
                return Manifest.permission.CAMERA;
            case NOTICES:
                return Build.VERSION.SDK_INT >= 33 ? Manifest.permission.POST_NOTIFICATIONS : null;
            case BLUETOOTH:
                return Build.VERSION.SDK_INT >= 31 ? Manifest.permission.BLUETOOTH_CONNECT : null;
            case "storage":
                return Build.VERSION.SDK_INT >= 29 ? null
                    : Manifest.permission.WRITE_EXTERNAL_STORAGE;
            default:
                throw new IllegalArgumentException(name);
        }
    }
}
