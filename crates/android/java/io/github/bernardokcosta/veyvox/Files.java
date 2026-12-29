package io.github.bernardokcosta.veyvox;

import android.app.Activity;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.ContentResolver;
import android.content.ContentValues;
import android.content.Context;
import android.content.Intent;
import android.database.Cursor;
import android.net.Uri;
import android.os.Build;
import android.os.Environment;
import android.provider.MediaStore;
import android.provider.OpenableColumns;
import android.util.Log;
import android.webkit.MimeTypeMap;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.ArrayList;
import java.util.List;
import java.util.UUID;

/**
 * Files of other apps. They are copied before the app uses them: the other app can take one away
 * at any time, and one that is on a server somewhere can only be read once, from its beginning.
 */
final class Files {
    private static final int PIECE = 128 * 1024;
    private static final String ANY = "*/*";

    private final Context context;
    private final ContentResolver system;

    Files(Context context) {
        this.context = context;
        system = context.getContentResolver();
    }

    /** Lets somebody choose, and says where they are now: below this folder. */
    JSONArray choose(File folder, JSONArray types, boolean many) throws JSONException {
        String[] kinds = new String[types.length()];
        for (int at = 0; at < kinds.length; at++) kinds[at] = types.getString(at);
        Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT)
            .addCategory(Intent.CATEGORY_OPENABLE)
            .setType(kinds.length == 1 ? kinds[0] : ANY)
            .putExtra(Intent.EXTRA_ALLOW_MULTIPLE, many);
        if (kinds.length > 1) intent.putExtra(Intent.EXTRA_MIME_TYPES, kinds);
        Dialogs.Answer answer = Dialogs.ask((activity, number) ->
            activity.startActivityForResult(intent, number));
        boolean isChosen = answer != null && answer.result == Activity.RESULT_OK
            && answer.data != null;
        if (!isChosen) return new JSONArray();
        List<Uri> chosen = addresses(answer.data.getClipData());
        if (chosen.isEmpty() && answer.data.getData() != null) chosen.add(answer.data.getData());
        return fetch(chosen, folder);
    }

    /** The files that were copied. */
    JSONArray copied(File folder) throws JSONException {
        ClipData copied = context.getSystemService(ClipboardManager.class).getPrimaryClip();
        return fetch(addresses(copied), folder);
    }

    /** What another app hands over with this. */
    JSONObject handed(Intent intent, File folder) throws JSONException {
        List<Uri> sent = addresses(intent.getClipData());
        JSONArray files = fetch(sent, folder);
        if (files.length() < sent.size()) Shell.say(R.string.unreadable_file);
        CharSequence text = intent.getCharSequenceExtra(Intent.EXTRA_TEXT);
        return new JSONObject().put("text", text == null ? "" : text.toString())
            .put("files", files);
    }

    private static List<Uri> addresses(ClipData data) {
        List<Uri> all = new ArrayList<>();
        for (int at = 0; data != null && at < data.getItemCount(); at++) {
            Uri address = data.getItemAt(at).getUri();
            if (address != null) all.add(address);
        }
        return all;
    }

    JSONArray fetch(List<Uri> addresses, File folder) throws JSONException {
        JSONArray all = new JSONArray();
        for (Uri address : addresses) {
            // With another kind of address, somebody could make the app send its own files.
            boolean isForeign = ContentResolver.SCHEME_CONTENT.equals(address.getScheme())
                && !SharedFiles.isOwn(context, address);
            if (!isForeign) continue;
            File file = new File(folder, UUID.randomUUID().toString());
            try (InputStream from = system.openInputStream(address);
                 OutputStream to = new FileOutputStream(file)) {
                if (from == null) throw new IOException("nothing is there");
                copy(from, to);
                all.put(new JSONObject().put("path", file.getPath()).put("name", name(address)));
            } catch (IOException | RuntimeException error) {
                Log.w(Shell.TAG, "a file cannot be read", error);
                file.delete();
            }
        }
        return all;
    }

    private String name(Uri address) {
        String[] wanted = {OpenableColumns.DISPLAY_NAME};
        try (Cursor about = system.query(address, wanted, null, null, null)) {
            if (about != null && about.moveToFirst() && !about.isNull(0)) {
                // Some apps say a whole path.
                String name = new File(about.getString(0)).getName();
                if (!name.isEmpty()) return name;
            }
        } catch (RuntimeException error) {
            Log.w(Shell.TAG, "a file has no name", error);
        }
        String extension =
            MimeTypeMap.getSingleton().getExtensionFromMimeType(system.getType(address));
        return extension == null ? "file" : "file." + extension;
    }

    /** Moves a file to where everything is that was downloaded. Whether that worked. */
    boolean save(File file, String name) {
        try {
            if (Build.VERSION.SDK_INT >= 29) saveInStore(file, name);
            else saveInFolder(file, name);
            file.delete();
            return true;
        } catch (IOException | RuntimeException error) {
            Log.w(Shell.TAG, "a file cannot be saved", error);
            return false;
        }
    }

    private void saveInStore(File file, String name) throws IOException {
        ContentValues about = new ContentValues();
        about.put(MediaStore.Downloads.DISPLAY_NAME, name);
        about.put(MediaStore.Downloads.MIME_TYPE, type(name));
        about.put(MediaStore.Downloads.IS_PENDING, 1);
        Uri place = system.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, about);
        if (place == null) throw new IOException("there is no place for it");
        try (InputStream from = new FileInputStream(file);
             OutputStream to = system.openOutputStream(place)) {
            if (to == null) throw new IOException("its place is gone");
            copy(from, to);
        } catch (IOException | RuntimeException error) {
            system.delete(place, null, null);
            throw error;
        }
        about.clear();
        about.put(MediaStore.Downloads.IS_PENDING, 0);
        system.update(place, about, null, null);
    }

    @SuppressWarnings("deprecation") // only for Android 9, which has nothing else
    private void saveInFolder(File file, String name) throws IOException {
        File folder =
            Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS);
        folder.mkdirs();
        int dot = name.lastIndexOf('.');
        String base = dot > 0 ? name.substring(0, dot) : name;
        String extension = dot > 0 ? name.substring(dot) : "";
        File place = new File(folder, name);
        for (int number = 1; !place.createNewFile(); number++) {
            place = new File(folder, base + " (" + number + ")" + extension);
        }
        try (InputStream from = new FileInputStream(file);
             OutputStream to = new FileOutputStream(place)) {
            copy(from, to);
        } catch (IOException error) {
            place.delete();
            throw error;
        }
        android.media.MediaScannerConnection
            .scanFile(context, new String[] {place.getPath()}, null, null);
    }

    static String type(String name) {
        int dot = name.lastIndexOf('.');
        String extension = name.substring(dot + 1).toLowerCase(java.util.Locale.ROOT);
        String type = MimeTypeMap.getSingleton().getMimeTypeFromExtension(extension);
        return type == null ? "application/octet-stream" : type;
    }

    private static void copy(InputStream from, OutputStream to) throws IOException {
        byte[] piece = new byte[PIECE];
        for (int count; (count = from.read(piece)) >= 0;) to.write(piece, 0, count);
    }

    /** Copies a picture, for other apps too. */
    void copyPicture(File file) {
        context.getSystemService(ClipboardManager.class).setPrimaryClip(
            ClipData.newUri(system, "Veyvox", SharedFiles.address(context, file)));
    }
}
