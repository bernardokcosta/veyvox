package io.github.bernardokcosta.veyvox;

/**
 * Which foreground service types keep a call running, by Android version.
 * Free of Android classes: tested on the host by HostLogicTest.
 */
final class CallServicePolicy {
    // ServiceInfo.FOREGROUND_SERVICE_TYPE_*, which API 28 does not have.
    static final int MEDIA_PLAYBACK = 0x2;
    static final int MICROPHONE = 0x80;

    /**
     * 0 means the form of startForeground without types (Android 9). The
     * microphone type exists since Android 11, and Android 14 refuses it
     * without the microphone permission: a call joined to listen only runs as
     * media playback.
     */
    static int types(int sdk, boolean microphoneGranted) {
        if (sdk < 29) return 0;
        return sdk >= 30 && microphoneGranted ? MEDIA_PLAYBACK | MICROPHONE : MEDIA_PLAYBACK;
    }

    /** Whether a service running with one set of types already covers another. */
    static boolean covers(int running, int wanted) {
        return (running & wanted) == wanted;
    }
}
