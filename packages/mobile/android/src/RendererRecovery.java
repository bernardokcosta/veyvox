package io.github.bernardokcosta.veyvox;

/**
 * Remembers the last page of the selected server and how often its renderer
 * was restarted, so a renderer that keeps dying ends on the error screen.
 * Free of Android classes: tested on the host by HostLogicTest.
 */
final class RendererRecovery {
    private static final int LIMIT = 2;
    private static final long WINDOW_MS = 60_000;

    private final long[] restarts = new long[LIMIT];
    private int count;
    private String lastPage;

    void visited(String origin, String url) {
        if (ServerAddress.matches(origin, url)) lastPage = url;
    }

    /** The page to restore, or null when there is none for this origin. */
    String page(String origin) {
        return ServerAddress.matches(origin, lastPage) ? lastPage : null;
    }

    void forget() {
        lastPage = null;
        count = 0;
    }

    /** Whether another restart fits: at most LIMIT within WINDOW_MS. */
    boolean allow(long now) {
        int kept = 0;
        for (int i = 0; i < count; i++) {
            if (now - restarts[i] < WINDOW_MS) restarts[kept++] = restarts[i];
        }
        count = kept;
        if (count == LIMIT) return false;
        restarts[count++] = now;
        return true;
    }
}
