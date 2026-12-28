package io.github.bernardokcosta.veyvox;

/** Rules of the Android shell that need no device, run by build-android.mjs. */
public final class HostLogicTest {
    public static void main(String[] args) {
        rendererRecovery();
        callServiceTypes();
        permissionStates();
        System.out.println("Android host logic tests passed");
    }

    private static void rendererRecovery() {
        String origin = "https://chat.example";
        RendererRecovery recovery = new RendererRecovery();
        expect(null, recovery.page(origin));
        recovery.visited(origin, "https://chat.example/channels/1/2");
        recovery.visited(origin, "https://another.example/channels/3");
        recovery.visited(origin, "about:blank");
        expect("https://chat.example/channels/1/2", recovery.page(origin));
        expect(null, recovery.page("https://another.example"));

        expect(true, recovery.allow(1_000));
        expect(true, recovery.allow(2_000));
        expect(false, recovery.allow(60_999));
        // The first restart leaves the window; the second still counts.
        expect(true, recovery.allow(61_000));
        expect(false, recovery.allow(61_500));

        recovery.forget();
        expect(null, recovery.page(origin));
        expect(true, recovery.allow(61_600));
    }

    private static void callServiceTypes() {
        int both = CallServicePolicy.MEDIA_PLAYBACK | CallServicePolicy.MICROPHONE;
        expect(0, CallServicePolicy.types(28, true));
        expect(CallServicePolicy.MEDIA_PLAYBACK, CallServicePolicy.types(29, true));
        expect(both, CallServicePolicy.types(30, true));
        expect(both, CallServicePolicy.types(34, true));
        // Android 14 throws for a microphone service without the permission.
        expect(CallServicePolicy.MEDIA_PLAYBACK, CallServicePolicy.types(34, false));

        // Granting the microphone in a running call upgrades the service once.
        expect(false, CallServicePolicy.covers(CallServicePolicy.MEDIA_PLAYBACK, both));
        expect(true, CallServicePolicy.covers(both, both));
        expect(true, CallServicePolicy.covers(both, CallServicePolicy.MEDIA_PLAYBACK));
    }

    private static void permissionStates() {
        expect("prompt", PermissionState.of(false, false, false));
        // Swiping the first dialog away changes nothing: asking still works.
        expect("denied", PermissionState.of(false, true, true));
        expect("blocked", PermissionState.of(false, false, true));
        expect("granted", PermissionState.of(true, false, false));

        expect("granted", PermissionState.ofNotifications(34, true, "granted"));
        expect("prompt", PermissionState.ofNotifications(34, false, "prompt"));
        // Turned off in the settings with the permission still granted.
        expect("blocked", PermissionState.ofNotifications(34, false, "granted"));
        expect("blocked", PermissionState.ofNotifications(30, false, "granted"));

        // One question per permission: Android's, or ours where it has none left.
        expect(false, PermissionState.asksAboutServer(false, false));
        expect(true, PermissionState.asksAboutServer(false, true));
        expect(false, PermissionState.asksAboutServer(true, true));
        expect(false, PermissionState.asksAboutServer(true, false));
    }

    private static void expect(Object expected, Object actual) {
        if (!java.util.Objects.equals(expected, actual)) {
            throw new AssertionError("Expected " + expected + ", received " + actual);
        }
    }
}
