package io.github.bernardokcosta.veyvox;

import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;

/** What was copied, here or in another app. */
final class Clipboard {
    private final Context context;
    private final ClipboardManager system;

    Clipboard(Context context) {
        this.context = context;
        system = context.getSystemService(ClipboardManager.class);
    }

    String text() {
        ClipData copied = system.getPrimaryClip();
        if (copied == null || copied.getItemCount() == 0) return "";
        CharSequence text = copied.getItemAt(0).coerceToText(context);
        return text == null ? "" : text.toString();
    }

    void copy(String text) {
        system.setPrimaryClip(ClipData.newPlainText("Veyvox", text));
    }
}
