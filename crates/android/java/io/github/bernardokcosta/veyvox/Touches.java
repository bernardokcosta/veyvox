package io.github.bernardokcosta.veyvox;

import android.view.MotionEvent;
import android.view.View;
import android.view.ViewConfiguration;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

/**
 * For whom fingers are while a page of others is seen. Only Rust knows what lies in front of
 * one, so what a finger does waits here until it says so. That is before the next picture.
 */
final class Touches {
    /** More than this wait only if Rust never heard of them. */
    private static final int WAITING = 8;

    /** From the first finger that goes down to the last that goes up. */
    private static final class Gesture {
        final List<MotionEvent> events = new ArrayList<>();
        /** The page it is for, or null. */
        Integer page;
        float startX;
        float startY;
        /** Whether it is clear that this is not about scrolling what is around the page. */
        boolean stays;

        void forget() {
            for (MotionEvent event : events) event.recycle();
            events.clear();
        }
    }

    /** What Rust hears. */
    interface Ours {
        void begin(MotionEvent start);
        void goOn(MotionEvent event);
    }

    private final Pages pages;
    private final View view;
    private final Ours ours;
    private final Map<Integer, Gesture> waiting = new HashMap<>();
    private final int slop;
    private int last = -1;
    private Gesture now = new Gesture();

    Touches(View view, Pages pages, Ours ours) {
        this.view = view;
        this.pages = pages;
        this.ours = ours;
        slop = ViewConfiguration.get(view.getContext()).getScaledTouchSlop();
    }

    /** Whether Rust shall not hear of this any more. */
    boolean takes(MotionEvent event) {
        if (event.getActionMasked() == MotionEvent.ACTION_DOWN) {
            last++;
            now = new Gesture();
            now.startX = event.getX();
            now.startY = event.getY();
            if (pages.isAnyShown()) {
                if (waiting.size() >= WAITING) {
                    for (Gesture old : waiting.values()) old.forget();
                    waiting.clear();
                }
                waiting.put(last, now);
            }
        }
        if (now.page != null) {
            hand(now, event);
            return true;
        }
        if (waiting.containsKey(last)) now.events.add(MotionEvent.obtain(event));
        return false;
    }

    /** Rust says for which page the fingers are that went down, or null for its own. */
    void give(int number, Integer page) {
        Gesture gesture = waiting.remove(number);
        if (gesture == null) return;
        gesture.page = page;
        if (page != null) {
            for (MotionEvent event : gesture.events) {
                if (gesture.page != null) hand(gesture, event);
                else ours.goOn(event);
            }
        }
        gesture.forget();
    }

    private void hand(Gesture gesture, MotionEvent event) {
        if (!gesture.stays && isScrolling(gesture, event)) {
            MotionEvent end = MotionEvent.obtain(event);
            end.setAction(MotionEvent.ACTION_CANCEL);
            pages.touch(gesture.page, end, view);
            end.recycle();
            gesture.page = null;
            MotionEvent start = MotionEvent.obtain(event);
            start.setAction(MotionEvent.ACTION_DOWN);
            start.offsetLocation(gesture.startX - event.getX(), gesture.startY - event.getY());
            ours.begin(start);
            start.recycle();
            ours.goOn(event);
            return;
        }
        pages.touch(gesture.page, event, view);
    }

    private boolean isScrolling(Gesture gesture, MotionEvent event) {
        if (event.getPointerCount() > 1 || !pages.isPartOfList(gesture.page)) {
            gesture.stays = true;
            return false;
        }
        if (event.getActionMasked() != MotionEvent.ACTION_MOVE) return false;
        float across = Math.abs(event.getX() - gesture.startX);
        float down = Math.abs(event.getY() - gesture.startY);
        if (Math.max(across, down) < slop) return false;
        gesture.stays = across >= down;
        return !gesture.stays;
    }
}
