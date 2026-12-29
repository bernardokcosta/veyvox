package io.github.bernardokcosta.veyvox;

import android.content.Intent;

import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.atomic.AtomicInteger;

/** What a person is asked in another window, while a thread of Rust waits for the answer. */
final class Dialogs {
    /** What came back. */
    static final class Answer {
        private final CountDownLatch isThere = new CountDownLatch(1);
        int result;
        Intent data;
    }

    interface Question {
        /** Opens the window, which answers with this number. */
        void ask(VeyvoxActivity activity, int number);
    }

    private static final AtomicInteger LAST = new AtomicInteger();
    /** Android takes no larger numbers. */
    private static final int MOST = 0xFFFF;
    private static final Map<Integer, Answer> OPEN = new ConcurrentHashMap<>();

    private Dialogs() {}

    /** Asks and waits. Null if nobody can be asked or the app was closed meanwhile. */
    static Answer ask(Question question) {
        int number = LAST.incrementAndGet() & MOST;
        Answer answer = new Answer();
        OPEN.put(number, answer);
        Shell.onMain(() -> {
            VeyvoxActivity activity = Shell.activity();
            if (activity == null) {
                drop(number);
                return;
            }
            try {
                question.ask(activity, number);
            } catch (RuntimeException error) {
                android.util.Log.w(Shell.TAG, "nobody can be asked", error);
                drop(number);
            }
        });
        try {
            answer.isThere.await();
        } catch (InterruptedException error) {
            Thread.currentThread().interrupt();
        }
        return OPEN.remove(number) == null ? null : answer;
    }

    static void answered(int number, int result, Intent data) {
        Answer answer = OPEN.get(number);
        if (answer == null) return;
        answer.result = result;
        answer.data = data;
        answer.isThere.countDown();
    }

    private static void drop(int number) {
        Answer answer = OPEN.remove(number);
        if (answer != null) answer.isThere.countDown();
    }

    /** The activity is gone, and with it every window that it opened. */
    static void dropAll() {
        for (Integer number : OPEN.keySet()) drop(number);
    }
}
