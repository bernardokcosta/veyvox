package io.github.bernardokcosta.veyvox;

/** Rules of the Android shell that need no device, run by build-android.mjs. */
public final class HostLogicTest {
    public static void main(String[] args) {
        rendererRecovery();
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

    private static void expect(Object expected, Object actual) {
        if (!java.util.Objects.equals(expected, actual)) {
            throw new AssertionError("Expected " + expected + ", received " + actual);
        }
    }
}
