package io.github.bernardokcosta.veyvox;

/**
 * What the page shows for a permission. Android only says whether it is
 * granted and whether an explanation is due, so one more fact is kept: that
 * the user denied it before.
 * Free of Android classes: tested on the host by HostLogicTest.
 */
final class PermissionState {
    static final String GRANTED = "granted";
    /** Never answered, or the dialog was swiped away: asking shows it. */
    static final String PROMPT = "prompt";
    /** Denied once: asking shows the dialog again. */
    static final String DENIED = "denied";
    /** Denied for good: only the Android settings can change it. */
    static final String BLOCKED = "blocked";

    static String of(boolean granted, boolean explain, boolean deniedBefore) {
        if (granted) return GRANTED;
        if (explain) return DENIED;
        return deniedBefore ? BLOCKED : PROMPT;
    }

    /**
     * Whether to ask about this server before giving it a camera or microphone
     * Android already allows. Asked once per server, and never next to
     * Android's own dialog, which the user answers for the server on screen.
     */
    static boolean asksAboutServer(boolean approvedBefore, boolean granted) {
        return granted && !approvedBefore;
    }

    /**
     * Notifications can be off with the permission granted, and before
     * Android 13 there is no permission at all: only the settings help then.
     */
    static String ofNotifications(int sdk, boolean enabled, String permission) {
        if (enabled) return GRANTED;
        return sdk < 33 || GRANTED.equals(permission) ? BLOCKED : permission;
    }
}
