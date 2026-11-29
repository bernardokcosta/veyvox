package io.github.bernardokcosta.veyvox;

import android.app.Activity;
import android.content.ActivityNotFoundException;
import android.content.ClipData;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.database.Cursor;
import android.net.Uri;
import android.os.Process;
import android.provider.OpenableColumns;
import android.webkit.MimeTypeMap;
import android.webkit.WebMessage;
import android.webkit.WebMessagePort;
import android.webkit.WebResourceRequest;
import android.webkit.WebResourceResponse;
import android.webkit.WebView;
import android.widget.Toast;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.io.ByteArrayInputStream;
import java.io.InputStream;
import java.util.ArrayList;
import java.util.Collections;
import java.util.HashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.UUID;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

final class AndroidFilePicker {
    static final int REQUEST = 2;
    private static final String PORT_MESSAGE = "veyvox.android.file-picker.v1";
    private static final String FILE_PREFIX = "/__veyvox_android_picked_file/";

    private final Activity activity;
    private final ExecutorService io = Executors.newSingleThreadExecutor();
    private final ConcurrentHashMap<String, Uri> files = new ConcurrentHashMap<>();
    private WebMessagePort page;
    private WebMessagePort pending;
    private boolean pickerOpen;

    AndroidFilePicker(Activity activity) {
        this.activity = activity;
    }

    void connect(WebView view, String origin) {
        if (page != null) return;
        WebMessagePort[] channel = view.createWebMessageChannel();
        page = channel[0];
        page.setWebMessageCallback(new WebMessagePort.WebMessageCallback() {
            @Override
            public void onMessage(WebMessagePort source, WebMessage message) {
                if (source != page || !ServerAddress.matches(origin, view.getUrl())) return;
                handle(source, message.getData());
            }
        });
        // Only the selected origin's top-level document receives this port.
        view.postWebMessage(new WebMessage(PORT_MESSAGE, new WebMessagePort[] { channel[1] }), Uri.parse(origin));
    }

    private void handle(WebMessagePort source, String data) {
        try {
            if (data == null || data.length() > 2048) return;
            JSONObject request = new JSONObject(data);
            if ("read-failed".equals(request.optString("type"))) {
                Toast.makeText(activity, R.string.file_read_failed, Toast.LENGTH_SHORT).show();
                return;
            }
            if (!"pick".equals(request.optString("type"))) return;
            if (pickerOpen) {
                send(source, null);
                return;
            }
            files.clear();
            Intent chooser = new Intent(Intent.ACTION_OPEN_DOCUMENT)
                .addCategory(Intent.CATEGORY_OPENABLE)
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                .putExtra(Intent.EXTRA_ALLOW_MULTIPLE, request.optBoolean("multiple"));
            String[] accepted = mimeTypes(request.optString("accept"));
            chooser.setType(accepted.length == 1 ? accepted[0] : "*/*");
            if (accepted.length > 1) chooser.putExtra(Intent.EXTRA_MIME_TYPES, accepted);
            pickerOpen = true;
            pending = source;
            activity.startActivityForResult(chooser, REQUEST);
        } catch (ActivityNotFoundException | SecurityException | JSONException rejected) {
            pending = null;
            pickerOpen = false;
            send(source, null);
        }
    }

    private static String[] mimeTypes(String accept) {
        List<String> types = new ArrayList<>();
        for (String item : accept.split(",")) {
            String type = item.trim().toLowerCase(Locale.ROOT);
            if (type.startsWith(".")) type = MimeTypeMap.getSingleton().getMimeTypeFromExtension(type.substring(1));
            if (type != null && type.matches("[a-z0-9.+-]+/[a-z0-9.*+-]+")) types.add(type);
        }
        return types.toArray(new String[0]);
    }

    void finish(int result, Intent data) {
        WebMessagePort source = pending;
        pending = null;
        if (source == null || source != page || result != Activity.RESULT_OK || data == null) {
            pickerOpen = false;
            if (source != null) send(source, null);
            return;
        }

        List<Uri> selected = new ArrayList<>();
        ClipData clip = data.getClipData();
        if (clip != null) {
            for (int i = 0; i < clip.getItemCount(); i++) selected.add(clip.getItemAt(i).getUri());
        } else if (data.getData() != null) {
            selected.add(data.getData());
        }
        io.execute(() -> {
            JSONArray response = new JSONArray();
            Map<String, Uri> opened = new HashMap<>();
            for (Uri uri : selected) {
                try {
                    JSONObject file = describe(uri);
                    if (file == null) continue;
                    String id = UUID.randomUUID().toString();
                    file.put("path", FILE_PREFIX + id);
                    response.put(file);
                    opened.put(id, uri);
                } catch (JSONException | RuntimeException unavailable) {
                    // A provider can remove permission before the result is read.
                }
            }
            activity.runOnUiThread(() -> {
                pickerOpen = false;
                if (page != source) return;
                files.putAll(opened);
                send(source, response);
            });
        });
    }

    private JSONObject describe(Uri uri) throws JSONException {
        if (uri == null || !"content".equals(uri.getScheme())
            || activity.getPackageName().equals(uri.getAuthority())
            || activity.checkUriPermission(uri, Process.myPid(), Process.myUid(), Intent.FLAG_GRANT_READ_URI_PERMISSION)
                != PackageManager.PERMISSION_GRANTED) return null;
        try (Cursor cursor = activity.getContentResolver().query(uri, new String[] { OpenableColumns.DISPLAY_NAME },
            null, null, null)) {
            if (cursor == null || !cursor.moveToFirst()) return null;
            String name = cursor.getString(0);
            if (name == null || name.isEmpty()) return null;
            return new JSONObject().put("name", name).put("mime", activity.getContentResolver().getType(uri));
        }
    }

    private void send(WebMessagePort target, JSONArray selection) {
        if (target == page) target.postMessage(new WebMessage(selection == null ? "[]" : selection.toString()));
    }

    WebResourceResponse selectedFile(WebResourceRequest request, String origin) {
        String path = request.getUrl().getPath();
        if (path == null || !path.startsWith(FILE_PREFIX)) return null;
        if (!request.isForMainFrame() && "GET".equals(request.getMethod())
            && ServerAddress.matches(origin, request.getUrl().toString())) {
            Uri uri = files.remove(path.substring(FILE_PREFIX.length()));
            if (uri != null) {
                try {
                    InputStream stream = activity.getContentResolver().openInputStream(uri);
                    if (stream != null) {
                        Map<String, String> headers = new HashMap<>();
                        headers.put("Cache-Control", "no-store");
                        headers.put("X-Content-Type-Options", "nosniff");
                        return new WebResourceResponse("application/octet-stream", null, 200, "OK", headers, stream);
                    }
                } catch (java.io.IOException | SecurityException unavailable) {
                    // Keep local file errors inside the app; do not try this path on the server.
                }
            }
        }
        return new WebResourceResponse("text/plain", "UTF-8", 404, "Not Found",
            Collections.emptyMap(), new ByteArrayInputStream(new byte[0]));
    }

    void reset() {
        files.clear();
        pending = null;
        if (page != null) {
            page.close();
            page = null;
        }
    }

    void destroy() {
        reset();
        io.shutdownNow();
    }

    void explainUnavailable() {
        Toast.makeText(activity, R.string.file_picker_unavailable, Toast.LENGTH_SHORT).show();
    }
}
