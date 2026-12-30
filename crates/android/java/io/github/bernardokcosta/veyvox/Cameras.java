package io.github.bernardokcosta.veyvox;

import android.content.Context;
import android.graphics.ImageFormat;
import android.hardware.camera2.CameraAccessException;
import android.hardware.camera2.CameraCaptureSession;
import android.hardware.camera2.CameraCharacteristics;
import android.hardware.camera2.CameraDevice;
import android.hardware.camera2.CameraManager;
import android.hardware.camera2.CaptureRequest;
import android.hardware.camera2.params.StreamConfigurationMap;
import android.hardware.display.DisplayManager;
import android.os.Handler;
import android.os.HandlerThread;
import android.util.Log;
import android.util.Range;
import android.util.Size;
import android.view.Display;
import android.view.Surface;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.util.Collections;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ExecutionException;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.TimeoutException;

/** The cameras. What they see is drawn on something that Rust reads. */
final class Cameras {
    /** Some phones never say that a camera does not open. */
    private static final long PATIENCE_S = 10;

    private final CameraManager cameras;
    private final DisplayManager displays;
    private final Labels labels;
    /** What Android tells of cameras comes here, and one after the other. */
    private Handler thread;
    private Open open;

    Cameras(Context context, Labels labels) {
        cameras = context.getSystemService(CameraManager.class);
        displays = context.getSystemService(DisplayManager.class);
        this.labels = labels;
    }

    /** Those that look at the person come first. */
    JSONArray all() throws JSONException {
        JSONArray all = new JSONArray();
        try {
            for (int side : new int[] {
                CameraCharacteristics.LENS_FACING_FRONT,
                CameraCharacteristics.LENS_FACING_BACK,
                CameraCharacteristics.LENS_FACING_EXTERNAL,
            }) {
                int count = 0;
                for (String id : cameras.getCameraIdList()) {
                    CameraCharacteristics about = cameras.getCameraCharacteristics(id);
                    Integer own = about.get(CameraCharacteristics.LENS_FACING);
                    if (own == null || own != side) continue;
                    JSONArray modes = modes(about);
                    if (modes.length() == 0) continue;
                    count++;
                    String name = name(side) + (count > 1 ? " " + count : "");
                    all.put(new JSONObject().put("id", id).put("name", name).put("modes", modes));
                }
            }
        } catch (CameraAccessException | IllegalArgumentException error) {
            Log.w(Shell.TAG, "cameras are not known", error);
        }
        return all;
    }

    private String name(int side) {
        switch (side) {
            case CameraCharacteristics.LENS_FACING_FRONT:
                return labels.get("frontCamera", R.string.front_camera);
            case CameraCharacteristics.LENS_FACING_BACK:
                return labels.get("backCamera", R.string.back_camera);
            default:
                return labels.get("otherCamera", R.string.other_camera);
        }
    }

    private static JSONArray modes(CameraCharacteristics about) throws JSONException {
        JSONArray modes = new JSONArray();
        StreamConfigurationMap map =
            about.get(CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP);
        Size[] sizes = map == null ? null : map.getOutputSizes(ImageFormat.YUV_420_888);
        if (sizes == null) return modes;
        int most = 0;
        for (Range<Integer> rates : rates(about)) most = Math.max(most, rates.getUpper());
        for (Size size : sizes) {
            long each = map.getOutputMinFrameDuration(ImageFormat.YUV_420_888, size);
            long rate = each > 0 ? Math.min(most, Math.round(1e9 / each)) : most;
            modes.put(new JSONObject()
                .put("width", size.getWidth())
                .put("height", size.getHeight())
                .put("rate", rate));
        }
        return modes;
    }

    private static Range<Integer>[] rates(CameraCharacteristics about) {
        return about.get(CameraCharacteristics.CONTROL_AE_AVAILABLE_TARGET_FPS_RANGES);
    }

    /** Opens one and waits until it draws. */
    JSONObject open(int ticket, String id, JSONObject mode, Surface canvas) throws JSONException {
        closeAll();
        Open next;
        synchronized (this) {
            if (thread == null) {
                HandlerThread own = new HandlerThread("cameras");
                own.start();
                thread = new Handler(own.getLooper());
            }
            next = new Open(ticket);
            open = next;
        }
        try {
            next.about = cameras.getCameraCharacteristics(id);
            next.rate = rate(next.about, mode.getInt("rate"));
            next.canvas = canvas;
            cameras.openCamera(id, next, thread);
            next.isOpen.get(PATIENCE_S, TimeUnit.SECONDS);
        } catch (InterruptedException error) {
            Thread.currentThread().interrupt();
            return refused(next, "failed");
        } catch (Exception error) {
            Log.w(Shell.TAG, "a camera does not open", error);
            return refused(next, reason(error));
        }
        displays.registerDisplayListener(next, thread);
        return new JSONObject().put("open", new JSONObject().put("degrees", next.degrees()));
    }

    private JSONObject refused(Open own, String why) throws JSONException {
        close(own.ticket);
        return new JSONObject().put("refused", why);
    }

    private static String reason(Exception error) {
        Throwable cause = error instanceof ExecutionException ? error.getCause() : error;
        if (cause instanceof SecurityException) return "denied";
        if (cause instanceof IllegalArgumentException) return "missing";
        if (cause instanceof CameraAccessException) {
            switch (((CameraAccessException) cause).getReason()) {
                case CameraAccessException.CAMERA_IN_USE:
                case CameraAccessException.MAX_CAMERAS_IN_USE:
                    return "busy";
                case CameraAccessException.CAMERA_DISABLED:
                    return "denied";
                case CameraAccessException.CAMERA_DISCONNECTED:
                    return "missing";
                default:
                    return "failed";
            }
        }
        return "failed";
    }

    /** As fast as wanted, and slower in the dark, where that gives a better picture. */
    private static Range<Integer> rate(CameraCharacteristics about, int wanted) {
        Range<Integer> best = null;
        for (Range<Integer> rates : rates(about)) {
            if (best == null || cost(rates, wanted) < cost(best, wanted)) best = rates;
        }
        return best;
    }

    private static int cost(Range<Integer> rates, int wanted) {
        int tooSlow = Math.max(0, wanted - rates.getUpper());
        int tooFast = Math.max(0, rates.getUpper() - wanted);
        int tooDark = Math.max(0, rates.getLower() - wanted / 2);
        int tooJerky = Math.max(0, wanted / 2 - rates.getLower());
        return tooSlow * 1000 + tooFast * 100 + tooJerky * 10 + tooDark;
    }

    synchronized void close(int ticket) {
        if (open == null || open.ticket != ticket) return;
        open.close();
        open = null;
    }

    private synchronized void closeAll() {
        if (open != null) close(open.ticket);
    }

    /** One that is open, or will be. */
    private final class Open extends CameraDevice.StateCallback
            implements DisplayManager.DisplayListener {
        final int ticket;
        final CompletableFuture<Void> isOpen = new CompletableFuture<>();
        CameraCharacteristics about;
        Range<Integer> rate;
        Surface canvas;
        private CameraDevice camera;
        private boolean isClosed;
        private int told = -1;

        Open(int ticket) {
            this.ticket = ticket;
        }

        @Override
        @SuppressWarnings("deprecation") // the replacement needs Android 9 and an executor
        public void onOpened(CameraDevice device) {
            synchronized (this) {
                camera = device;
                if (isClosed) {
                    device.close();
                    return;
                }
            }
            try {
                device.createCaptureSession(Collections.singletonList(canvas),
                    new CameraCaptureSession.StateCallback() {
                        @Override
                        public void onConfigured(CameraCaptureSession session) {
                            begin(session);
                        }

                        @Override
                        public void onConfigureFailed(CameraCaptureSession session) {
                            fail(new IllegalStateException("it cannot draw like this"));
                        }
                    }, thread);
            } catch (CameraAccessException | IllegalStateException error) {
                fail(error);
            }
        }

        private void begin(CameraCaptureSession session) {
            try {
                CaptureRequest.Builder wish =
                    session.getDevice().createCaptureRequest(CameraDevice.TEMPLATE_RECORD);
                wish.addTarget(canvas);
                wish.set(CaptureRequest.CONTROL_AE_TARGET_FPS_RANGE, rate);
                session.setRepeatingRequest(wish.build(), null, thread);
                isOpen.complete(null);
            } catch (CameraAccessException | IllegalStateException error) {
                fail(error);
            }
        }

        @Override
        public void onDisconnected(CameraDevice device) {
            camera = device;
            fail(new CameraAccessException(CameraAccessException.CAMERA_IN_USE));
        }

        @Override
        public void onError(CameraDevice device, int error) {
            camera = device;
            boolean isBusy = error == ERROR_CAMERA_IN_USE || error == ERROR_MAX_CAMERAS_IN_USE;
            int reason = isBusy ? CameraAccessException.CAMERA_IN_USE
                : error == ERROR_CAMERA_DISABLED ? CameraAccessException.CAMERA_DISABLED
                : CameraAccessException.CAMERA_ERROR;
            fail(new CameraAccessException(reason));
        }

        private void fail(Exception error) {
            boolean wasOpen = !isOpen.completeExceptionally(error);
            synchronized (this) {
                if (isClosed) return;
            }
            Log.w(Shell.TAG, "a camera is gone", error);
            Cameras.this.close(ticket);
            if (wasOpen) Shell.tell("lost", "ticket", ticket);
        }

        synchronized void close() {
            isClosed = true;
            displays.unregisterDisplayListener(this);
            if (camera != null) camera.close();
        }

        /** How far its pictures have to be turned to the right. */
        int degrees() {
            Integer built = about.get(CameraCharacteristics.SENSOR_ORIENTATION);
            Integer side = about.get(CameraCharacteristics.LENS_FACING);
            int held = displays.getDisplay(Display.DEFAULT_DISPLAY).getRotation() * 90;
            boolean isFront = side != null && side == CameraCharacteristics.LENS_FACING_FRONT;
            told = ((built == null ? 0 : built) + (isFront ? held : 360 - held)) % 360;
            return told;
        }

        @Override
        public void onDisplayChanged(int display) {
            if (display != Display.DEFAULT_DISPLAY) return;
            int before = told;
            int now = degrees();
            if (now != before) Shell.tell("cameraTurned", "ticket", ticket, "degrees", now);
        }

        @Override
        public void onDisplayAdded(int display) {}

        @Override
        public void onDisplayRemoved(int display) {}
    }
}
