package io.github.bernardokcosta.veyvox;

import android.content.Context;

import org.json.JSONObject;

import java.util.HashMap;
import java.util.Map;

/**
 * Text of the notifications the shell shows for the page. The page sends it in
 * the language chosen in Veyvox; the resources cover the time before that.
 */
final class HostLabels {
    private static final int MAX_LENGTH = 60;
    private static final Map<String, Integer> FALLBACKS = new HashMap<>();
    static {
        FALLBACKS.put("channelDm", R.string.channel_dm);
        FALLBACKS.put("channelMention", R.string.channel_mention);
        FALLBACKS.put("channelChannel", R.string.channel_channel);
        FALLBACKS.put("channelIncomingCall", R.string.channel_incoming_call);
        FALLBACKS.put("channelCall", R.string.channel_call);
        FALLBACKS.put("newMessage", R.string.new_message);
        FALLBACKS.put("accept", R.string.call_accept);
        FALLBACKS.put("decline", R.string.call_decline);
        FALLBACKS.put("mute", R.string.call_mute);
        FALLBACKS.put("unmute", R.string.call_unmute);
        FALLBACKS.put("leave", R.string.call_leave);
    }
    private static final Map<String, String> SENT = new HashMap<>();

    static void set(JSONObject labels) {
        if (labels == null) return;
        for (String name : FALLBACKS.keySet()) {
            String value = clip(labels.optString(name), MAX_LENGTH);
            if (!value.isEmpty()) SENT.put(name, value);
        }
    }

    static String get(Context context, String name) {
        String sent = SENT.get(name);
        return sent != null ? sent : context.getString(FALLBACKS.get(name));
    }

    /** One line of page text, cut to what a notification can use. */
    static String clip(String value, int length) {
        String line = value.replaceAll("\\p{Cntrl}+", " ").trim();
        if (line.length() <= length) return line;
        int end = Character.isHighSurrogate(line.charAt(length - 1)) ? length - 1 : length;
        return line.substring(0, end);
    }
}
