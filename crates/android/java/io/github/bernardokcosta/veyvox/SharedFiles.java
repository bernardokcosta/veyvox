package io.github.bernardokcosta.veyvox;

import android.content.ContentProvider;
import android.content.ContentValues;
import android.content.Context;
import android.database.Cursor;
import android.database.MatrixCursor;
import android.net.Uri;
import android.os.ParcelFileDescriptor;
import android.provider.OpenableColumns;

import java.io.File;
import java.io.FileNotFoundException;

/**
 * Lets another app read a file that somebody copied here. It is only for whoever gets its
 * address, and only for what is in one folder.
 */
public final class SharedFiles extends ContentProvider {
    /** `crates/android/src/files.rs` puts them there. */
    private static final String FOLDER = "shared";

    private static String authority(Context context) {
        return context.getPackageName() + ".shared";
    }

    static boolean isOwn(Context context, Uri address) {
        return authority(context).equals(address.getAuthority());
    }

    static Uri address(Context context, File file) {
        return new Uri.Builder().scheme("content").authority(authority(context))
            .appendPath(file.getName()).build();
    }

    private File file(Uri address) throws FileNotFoundException {
        String name = address.getLastPathSegment();
        // Nobody leaves the folder with a name that is a path.
        boolean isName = name != null && name.equals(new File(name).getName())
            && !name.startsWith(".");
        if (!isName) throw new FileNotFoundException();
        return new File(new File(getContext().getCacheDir(), FOLDER), name);
    }

    @Override
    public ParcelFileDescriptor openFile(Uri address, String mode) throws FileNotFoundException {
        return ParcelFileDescriptor.open(file(address), ParcelFileDescriptor.MODE_READ_ONLY);
    }

    @Override
    public String getType(Uri address) {
        return Files.type(String.valueOf(address.getLastPathSegment()));
    }

    @Override
    public Cursor query(Uri address, String[] wanted, String which, String[] with, String order) {
        String[] columns = {OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE};
        MatrixCursor about = new MatrixCursor(columns, 1);
        try {
            File file = file(address);
            about.addRow(new Object[] {file.getName(), file.length()});
        } catch (FileNotFoundException error) {
            return about;
        }
        return about;
    }

    @Override
    public boolean onCreate() {
        return true;
    }

    @Override
    public Uri insert(Uri address, ContentValues values) {
        return null;
    }

    @Override
    public int delete(Uri address, String which, String[] with) {
        return 0;
    }

    @Override
    public int update(Uri address, ContentValues values, String which, String[] with) {
        return 0;
    }
}
