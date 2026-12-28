package io.github.bernardokcosta.veyvox;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.Intent;
import android.content.pm.ServiceInfo;
import android.graphics.Bitmap;
import android.graphics.PixelFormat;
import android.graphics.drawable.Icon;
import android.hardware.display.DisplayManager;
import android.hardware.display.VirtualDisplay;
import android.media.Image;
import android.media.ImageReader;
import android.media.projection.MediaProjection;
import android.media.projection.MediaProjectionManager;
import android.os.Build;
import android.os.Handler;
import android.os.HandlerThread;
import android.os.IBinder;
import android.os.Looper;
import android.util.DisplayMetrics;
import android.view.Display;

import java.io.ByteArrayOutputStream;
import java.io.InputStream;
import java.nio.ByteBuffer;

public final class ScreenShareService extends Service {
    static final String ACTION_START = "io.github.bernardokcosta.veyvox.action.START_SCREEN_SHARE";
    static final String ACTION_STOP = "io.github.bernardokcosta.veyvox.action.STOP_SCREEN_SHARE";
    static final String EXTRA_RESULT_CODE = "result_code";
    static final String EXTRA_RESULT_DATA = "result_data";
    static final String EXTRA_WIDTH = "width";
    static final String EXTRA_HEIGHT = "height";
    static final String EXTRA_FPS = "fps";

    private static final String CHANNEL_ID = "veyvox_screen_share";
    private static final int NOTIFICATION_ID = 4201;
    private static final int JPEG_QUALITY = 80;

    interface Listener {
        void onStarted(int width, int height, int fps);
        void onStopped(String reason);
        void onError(String code);
    }

    static final class FrameStream extends InputStream {
        private final Object lock = new Object();
        private byte[] pending;
        private byte[] current;
        private int offset;
        private boolean closed;

        void offer(byte[] payload) {
            if (payload == null || payload.length == 0) return;
            byte[] framed = new byte[4 + payload.length];
            int len = payload.length;
            framed[0] = (byte) ((len >>> 24) & 0xff);
            framed[1] = (byte) ((len >>> 16) & 0xff);
            framed[2] = (byte) ((len >>> 8) & 0xff);
            framed[3] = (byte) (len & 0xff);
            System.arraycopy(payload, 0, framed, 4, len);
            synchronized (lock) {
                if (closed) return;
                // Keep only the freshest frame so capture never builds lag.
                pending = framed;
                lock.notifyAll();
            }
        }

        @Override
        public int read() {
            byte[] single = new byte[1];
            int n = read(single, 0, 1);
            return n == -1 ? -1 : (single[0] & 0xff);
        }

        @Override
        public int read(byte[] out, int off, int len) {
            if (len == 0) return 0;
            synchronized (lock) {
                while (current == null || offset >= current.length) {
                    if (pending != null) {
                        current = pending;
                        pending = null;
                        offset = 0;
                        break;
                    }
                    if (closed) return -1;
                    try {
                        lock.wait();
                    } catch (InterruptedException interrupted) {
                        Thread.currentThread().interrupt();
                        return -1;
                    }
                }
                int available = current.length - offset;
                int count = Math.min(len, available);
                System.arraycopy(current, offset, out, off, count);
                offset += count;
                if (offset >= current.length) {
                    current = null;
                    offset = 0;
                }
                return count;
            }
        }

        @Override
        public void close() {
            synchronized (lock) {
                closed = true;
                pending = null;
                current = null;
                offset = 0;
                lock.notifyAll();
            }
        }
    }

    private static volatile Listener activeListener;
    private static volatile FrameStream activeStream;

    static void setListener(Listener listener) {
        activeListener = listener;
    }

    static InputStream openFrameStream() {
        return activeStream;
    }

    private final Handler mainHandler = new Handler(Looper.getMainLooper());
    private MediaProjection projection;
    private MediaProjection.Callback projectionCallback;
    private VirtualDisplay virtualDisplay;
    private ImageReader imageReader;
    private HandlerThread captureThread;
    private Handler captureHandler;
    private Bitmap reusableBitmap;
    private final ByteArrayOutputStream jpegBuffer = new ByteArrayOutputStream(65536);
    private DisplayManager displays;
    private int maxWidth;
    private int maxHeight;
    private int captureWidth;
    private int captureHeight;
    private long minIntervalNs;
    private long lastFrameNs;
    private boolean framePending;
    private volatile boolean stopping;

    private final DisplayManager.DisplayListener displayListener = new DisplayManager.DisplayListener() {
        @Override
        public void onDisplayAdded(int displayId) {
        }

        @Override
        public void onDisplayRemoved(int displayId) {
        }

        @Override
        public void onDisplayChanged(int displayId) {
            if (displayId == Display.DEFAULT_DISPLAY) followDisplay();
        }
    };

    @Override
    public IBinder onBind(Intent intent) {
        return null;
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int startId) {
        String action = intent == null ? null : intent.getAction();
        if (ACTION_STOP.equals(action)) {
            stopCapture("user");
            return START_NOT_STICKY;
        }
        if (!ACTION_START.equals(action)) {
            stopSelf();
            return START_NOT_STICKY;
        }
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) {
            notifyError("unsupported");
            stopSelf();
            return START_NOT_STICKY;
        }

        int resultCode = intent.getIntExtra(EXTRA_RESULT_CODE, 0);
        Intent resultData = getResultData(intent);
        if (resultData == null) {
            notifyError("projection_unavailable");
            stopSelf();
            return START_NOT_STICKY;
        }

        maxWidth = clamp(intent.getIntExtra(EXTRA_WIDTH, 720), 320, 1920);
        maxHeight = clamp(intent.getIntExtra(EXTRA_HEIGHT, 1280), 320, 1920);
        int fps = clamp(intent.getIntExtra(EXTRA_FPS, 20), 5, 30);

        teardownCaptureOnly();
        stopping = false;

        try {
            Notification notification = buildNotification();
            // Required before MediaProjectionManager.getMediaProjection on Android 10–15+.
            startForeground(NOTIFICATION_ID, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PROJECTION);
        } catch (RuntimeException foregroundFailure) {
            notifyError("foreground_service_denied");
            stopSelf();
            return START_NOT_STICKY;
        }

        MediaProjectionManager manager = getSystemService(MediaProjectionManager.class);
        if (manager == null) {
            notifyError("projection_unavailable");
            stopCapture("error");
            return START_NOT_STICKY;
        }

        try {
            projection = manager.getMediaProjection(resultCode, resultData);
        } catch (RuntimeException projectionFailure) {
            notifyError("projection_unavailable");
            stopCapture("error");
            return START_NOT_STICKY;
        }
        if (projection == null) {
            notifyError("projection_unavailable");
            stopCapture("error");
            return START_NOT_STICKY;
        }

        displays = getSystemService(DisplayManager.class);
        int dpi = measureDisplay();
        int startWidth = captureWidth;
        int startHeight = captureHeight;

        captureThread = new HandlerThread("VeyvoxScreenCapture");
        captureThread.start();
        captureHandler = new Handler(captureThread.getLooper());

        // Mandatory on Android 14+ (API 34): register callback before createVirtualDisplay.
        projectionCallback = new MediaProjection.Callback() {
            @Override
            public void onStop() {
                mainHandler.post(() -> stopCapture("system"));
            }
        };
        projection.registerCallback(projectionCallback, captureHandler);

        FrameStream stream = new FrameStream();
        activeStream = stream;
        lastFrameNs = 0L;
        framePending = false;
        minIntervalNs = 1_000_000_000L / fps;
        imageReader = openReader(stream);

        try {
            virtualDisplay = projection.createVirtualDisplay(
                "VeyvoxScreenShare",
                startWidth,
                startHeight,
                dpi,
                DisplayManager.VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR,
                imageReader.getSurface(),
                null,
                captureHandler
            );
        } catch (RuntimeException displayFailure) {
            notifyError("virtual_display_failed");
            stopCapture("error");
            return START_NOT_STICKY;
        }

        displays.registerDisplayListener(displayListener, captureHandler);

        Listener listener = activeListener;
        if (listener != null) {
            mainHandler.post(() -> listener.onStarted(startWidth, startHeight, fps));
        }
        return START_NOT_STICKY;
    }

    /**
     * Fit the whole screen, as it is held now, into the requested size. The
     * real metrics include the system bars, which the capture shows too.
     */
    @SuppressWarnings("deprecation")
    private int measureDisplay() {
        DisplayMetrics metrics = new DisplayMetrics();
        displays.getDisplay(Display.DEFAULT_DISPLAY).getRealMetrics(metrics);
        int width = Math.max(metrics.widthPixels, 1);
        int height = Math.max(metrics.heightPixels, 1);
        double scale = Math.min(1.0, Math.min((double) maxWidth / width, (double) maxHeight / height));
        captureWidth = makeEven(Math.max(320, (int) Math.round(width * scale)));
        captureHeight = makeEven(Math.max(320, (int) Math.round(height * scale)));
        return Math.max(metrics.densityDpi, 160);
    }

    /** The phone was turned or folded. Runs on the capture thread. */
    private void followDisplay() {
        FrameStream stream = activeStream;
        VirtualDisplay display = virtualDisplay;
        if (stopping || stream == null || display == null) return;
        int width = captureWidth;
        int height = captureHeight;
        int dpi = measureDisplay();
        if (width == captureWidth && height == captureHeight) return;
        try {
            ImageReader previous = imageReader;
            ImageReader next = openReader(stream);
            imageReader = next;
            display.resize(captureWidth, captureHeight, dpi);
            display.setSurface(next.getSurface());
            if (previous != null) previous.close();
        } catch (RuntimeException resizeFailure) {
            // The capture ended meanwhile, or keeps its old shape until it does.
        }
    }

    private ImageReader openReader(FrameStream stream) {
        int width = captureWidth;
        int height = captureHeight;
        ImageReader reader = ImageReader.newInstance(width, height, PixelFormat.RGBA_8888, 2);
        reader.setOnImageAvailableListener(source -> {
            // Too soon for the frame rate: take it when its turn comes. Dropping
            // it could leave viewers with an old picture, as a screen that
            // stands still sends no other.
            if (framePending) return;
            long waitNs = lastFrameNs == 0L ? 0L : lastFrameNs + minIntervalNs - System.nanoTime();
            if (waitNs <= 0L) {
                sendFrame(source, width, height, stream);
                return;
            }
            Handler handler = captureHandler;
            if (handler == null) return;
            framePending = true;
            handler.postDelayed(() -> {
                framePending = false;
                if (source == imageReader) sendFrame(source, width, height, stream);
            }, waitNs / 1_000_000L + 1L);
        }, captureHandler);
        return reader;
    }

    private void sendFrame(ImageReader reader, int width, int height, FrameStream stream) {
        Image image = null;
        try {
            image = reader.acquireLatestImage();
            if (image == null) return;
            lastFrameNs = System.nanoTime();

            Image.Plane[] planes = image.getPlanes();
            if (planes == null || planes.length == 0) return;
            ByteBuffer buffer = planes[0].getBuffer();
            int pixelStride = planes[0].getPixelStride();
            int rowPadding = planes[0].getRowStride() - pixelStride * width;
            int bitmapWidth = width + (pixelStride > 0 ? rowPadding / pixelStride : 0);

            if (reusableBitmap == null
                || reusableBitmap.getWidth() != bitmapWidth
                || reusableBitmap.getHeight() != height) {
                if (reusableBitmap != null) reusableBitmap.recycle();
                reusableBitmap = Bitmap.createBitmap(bitmapWidth, height, Bitmap.Config.ARGB_8888);
            }
            buffer.rewind();
            reusableBitmap.copyPixelsFromBuffer(buffer);

            Bitmap frame = bitmapWidth == width
                ? reusableBitmap : Bitmap.createBitmap(reusableBitmap, 0, 0, width, height);
            jpegBuffer.reset();
            frame.compress(Bitmap.CompressFormat.JPEG, JPEG_QUALITY, jpegBuffer);
            if (frame != reusableBitmap) frame.recycle();
            stream.offer(jpegBuffer.toByteArray());
        } catch (RuntimeException ignored) {
            // Skip transient frame read errors during display rotation or teardown.
        } finally {
            if (image != null) image.close();
        }
    }

    @SuppressWarnings("deprecation")
    private static Intent getResultData(Intent intent) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            return intent.getParcelableExtra(EXTRA_RESULT_DATA, Intent.class);
        }
        return intent.getParcelableExtra(EXTRA_RESULT_DATA);
    }

    private Notification buildNotification() {
        NotificationManager manager = getSystemService(NotificationManager.class);
        if (manager != null) {
            NotificationChannel channel = new NotificationChannel(
                CHANNEL_ID,
                getString(R.string.screen_share_channel_name),
                NotificationManager.IMPORTANCE_LOW
            );
            manager.createNotificationChannel(channel);
        }
        Intent stopIntent = new Intent(this, ScreenShareService.class).setAction(ACTION_STOP);
        PendingIntent stopPending = PendingIntent.getService(
            this,
            0,
            stopIntent,
            PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE
        );
        Notification.Action stopAction = new Notification.Action.Builder(
            (Icon) null,
            getString(R.string.screen_share_stop_action),
            stopPending
        ).build();

        return new Notification.Builder(this, CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(getString(R.string.screen_share_notification_title))
            .setContentText(getString(R.string.screen_share_notification_text))
            .setOngoing(true)
            .setCategory(Notification.CATEGORY_SERVICE)
            .addAction(stopAction)
            .build();
    }

    private void teardownCaptureOnly() {
        FrameStream stream = activeStream;
        activeStream = null;
        if (stream != null) stream.close();
        if (displays != null) displays.unregisterDisplayListener(displayListener);

        if (virtualDisplay != null) {
            virtualDisplay.release();
            virtualDisplay = null;
        }
        if (imageReader != null) {
            imageReader.setOnImageAvailableListener(null, null);
            imageReader.close();
            imageReader = null;
        }
        if (projection != null) {
            if (projectionCallback != null) {
                try {
                    projection.unregisterCallback(projectionCallback);
                } catch (RuntimeException ignored) {
                }
                projectionCallback = null;
            }
            try {
                projection.stop();
            } catch (RuntimeException ignored) {
            }
            projection = null;
        }
        if (reusableBitmap != null) {
            reusableBitmap.recycle();
            reusableBitmap = null;
        }
        if (captureThread != null) {
            captureThread.quitSafely();
            captureThread = null;
            captureHandler = null;
        }
    }

    private void stopCapture(String reason) {
        if (stopping) return;
        stopping = true;
        teardownCaptureOnly();
        try {
            stopForeground(STOP_FOREGROUND_REMOVE);
        } catch (RuntimeException ignored) {
        }
        stopSelf();
        Listener listener = activeListener;
        if (listener != null) {
            mainHandler.post(() -> listener.onStopped(reason));
        }
    }

    private void notifyError(String code) {
        Listener listener = activeListener;
        if (listener != null) {
            mainHandler.post(() -> listener.onError(code));
        }
    }

    @Override
    public void onDestroy() {
        teardownCaptureOnly();
        super.onDestroy();
    }

    private static int clamp(int value, int min, int max) {
        return Math.max(min, Math.min(max, value));
    }

    private static int makeEven(int value) {
        return value % 2 == 0 ? value : value - 1;
    }
}
