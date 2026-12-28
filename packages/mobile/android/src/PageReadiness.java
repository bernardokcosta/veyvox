package io.github.bernardokcosta.veyvox;

/** The visual commit and the load-finished callback may arrive in either order. */
final class PageReadiness {
    boolean visible;
    boolean finished;

    void reset() {
        visible = false;
        finished = false;
    }

    boolean ready() {
        return visible && finished;
    }
}
