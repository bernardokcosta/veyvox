package io.github.bernardokcosta.veyvox;

import android.app.Activity;
import android.content.Context;
import android.content.Intent;
import android.graphics.Point;
import android.hardware.display.DisplayManager;
import android.hardware.display.VirtualDisplay;
import android.media.projection.MediaProjection;
import android.media.projection.MediaProjectionConfig;
import android.media.projection.MediaProjectionManager;
import android.os.Build;
import android.os.Handler;
import android.util.Log;
import android.view.Display;
import android.view.Surface;

import org.json.JSONException;
import org.json.JSONObject;

/** The screen, which is drawn on something that Rust reads. */
final class Screens {
    /** What the phone captures and encodes without heating up. Older ones are the slower ones. */
    private static final int LONGEST =
        Build.VERSION.SDK_INT >= Build.VERSION_CODES.S ? 1920 : 1280;

    private final Context context;
    private final DisplayManager displays;
    private final Handler handler;
    private Open open;

    Screens(Context context, Handler handler) {
        this.context = context;
        this.handler = handler;
        displays = context.getSystemService(DisplayManager.class);
    }

    /**
     * Asks for the whole screen. Android 14 suggests a single app otherwise, which would most
     * likely be this one.
     */
    private static Intent question(MediaProjectionManager manager) {
        return Build.VERSION.SDK_INT >= 34
            ? manager.createScreenCaptureIntent(MediaProjectionConfig.createConfigForDefaultDisplay())
            : manager.createScreenCaptureIntent();
    }

    /** Asks the person each time, as Android wants it, and waits for the answer. */
    JSONObject open(int ticket) throws JSONException {
        closeAll();
        MediaProjectionManager manager = context.getSystemService(MediaProjectionManager.class);
        Dialogs.Answer answer = Dialogs.ask((activity, number) ->
            activity.startActivityForResult(question(manager), number));
        if (answer == null || answer.result != Activity.RESULT_OK || answer.data == null) {
            return new JSONObject().put("refused", "cancelled");
        }
        // Android gives the screen only to an app that shows a notification for it.
        if (!ScreenService.begin(context)) return new JSONObject().put("refused", "denied");
        Open next;
        try {
            next = new Open(ticket, manager.getMediaProjection(answer.result, answer.data));
        } catch (RuntimeException error) {
            Log.w(Shell.TAG, "the screen cannot be captured", error);
            ScreenService.end(context);
            return new JSONObject().put("refused", "failed");
        }
        synchronized (this) {
            open = next;
        }
        Point size = next.size;
        return new JSONObject().put("open", new JSONObject()
            .put("width", size.x).put("height", size.y).put("longest", LONGEST));
    }

    synchronized boolean draw(int ticket, int width, int height, Surface canvas) {
        if (open == null || open.ticket != ticket) return false;
        try {
            open.draw(width, height, canvas);
            return true;
        } catch (RuntimeException error) {
            Log.w(Shell.TAG, "the screen is not drawn", error);
            return false;
        }
    }

    void close(int ticket) {
        synchronized (this) {
            if (open == null || open.ticket != ticket) return;
            open.close();
            open = null;
        }
        ScreenService.end(context);
    }

    /** Somebody ended it outside of the page. */
    void lose() {
        Open lost;
        synchronized (this) {
            lost = open;
        }
        if (lost == null) return;
        close(lost.ticket);
        Shell.tell("lost", "ticket", lost.ticket);
    }

    private void closeAll() {
        Open last;
        synchronized (this) {
            last = open;
        }
        if (last != null) close(last.ticket);
    }

    /** How large the whole screen is, as it is held now. */
    @SuppressWarnings("deprecation") // the replacement needs a window
    private Point size() {
        Point size = new Point();
        displays.getDisplay(Display.DEFAULT_DISPLAY).getRealSize(size);
        return size;
    }

    private final class Open extends MediaProjection.Callback
            implements DisplayManager.DisplayListener {
        final int ticket;
        private final MediaProjection projection;
        private VirtualDisplay display;
        private Point size = size();
        /** Somebody shares one app, which has a size of its own. */
        private boolean isPart;

        Open(int ticket, MediaProjection projection) {
            this.ticket = ticket;
            this.projection = projection;
            // Android wants to know who listens before anything is drawn.
            projection.registerCallback(this, handler);
            displays.registerDisplayListener(this, handler);
        }

        /** There can be only one display for each time that somebody was asked. */
        void draw(int width, int height, Surface canvas) {
            int density = context.getResources().getDisplayMetrics().densityDpi;
            if (display == null) {
                display = projection.createVirtualDisplay("Veyvox", width, height, density,
                    DisplayManager.VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR, canvas, null, handler);
            } else {
                display.resize(width, height, density);
                display.setSurface(canvas);
            }
        }

        void close() {
            displays.unregisterDisplayListener(this);
            projection.unregisterCallback(this);
            if (display != null) display.release();
            projection.stop();
        }

        @Override
        public void onStop() {
            lose();
        }

        // Android 14 calls it.
        public void onCapturedContentResize(int width, int height) {
            Point whole = size();
            isPart = width != whole.x || height != whole.y;
            resized(new Point(width, height));
        }

        @Override
        public void onDisplayChanged(int changed) {
            if (changed == Display.DEFAULT_DISPLAY && !isPart) resized(size());
        }

        private void resized(Point next) {
            if (next.equals(size)) return;
            size = next;
            Shell.tell("screenResized", "ticket", ticket, "width", next.x, "height", next.y);
        }

        @Override
        public void onDisplayAdded(int added) {}

        @Override
        public void onDisplayRemoved(int removed) {}
    }
}
