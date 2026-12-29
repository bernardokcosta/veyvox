package io.github.bernardokcosta.veyvox;

import android.content.Context;
import android.content.SharedPreferences;

import org.json.JSONObject;

import java.util.Iterator;

/**
 * What the app says outside of its page, in the language that was chosen there. It is kept for
 * what happens while no page is there.
 */
final class Labels {
    private final Context context;
    private final SharedPreferences kept;

    Labels(Context context) {
        this.context = context;
        kept = context.getSharedPreferences("labels", Context.MODE_PRIVATE);
    }

    void keep(JSONObject labels) {
        SharedPreferences.Editor editor = kept.edit().clear();
        for (Iterator<String> names = labels.keys(); names.hasNext();) {
            String name = names.next();
            editor.putString(name, labels.optString(name));
        }
        editor.apply();
    }

    /** What to say, or what the resources have before anybody chose a language. */
    String get(String name, int fallback) {
        String label = kept.getString(name, "");
        return label.isEmpty() ? context.getString(fallback) : label;
    }
}
