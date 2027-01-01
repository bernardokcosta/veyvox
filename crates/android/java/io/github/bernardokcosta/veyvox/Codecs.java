package io.github.bernardokcosta.veyvox;

import android.media.MediaCodecInfo;
import android.media.MediaCodecList;
import android.media.MediaFormat;
import android.os.Build;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

/** The codecs of the phone that calls can use. */
final class Codecs {
    private Codecs() {}

    /** The best first: those that the phone has a part for, in the order that its maker chose. */
    static JSONArray all() throws JSONException {
        JSONArray all = new JSONArray();
        MediaCodecInfo[] codecs = new MediaCodecList(MediaCodecList.REGULAR_CODECS).getCodecInfos();
        for (boolean isHardware : new boolean[] {true, false}) {
            for (MediaCodecInfo codec : codecs) {
                if (isHardware(codec) != isHardware) continue;
                add(all, codec, MediaFormat.MIMETYPE_VIDEO_AVC, "h264");
                add(all, codec, MediaFormat.MIMETYPE_VIDEO_HEVC, "h265");
                add(all, codec, MediaFormat.MIMETYPE_VIDEO_VP9, "vp9");
            }
        }
        return all;
    }

    private static void add(JSONArray all, MediaCodecInfo codec, String type, String coding)
            throws JSONException {
        MediaCodecInfo.CodecCapabilities can;
        try {
            can = codec.getCapabilitiesForType(type);
        } catch (IllegalArgumentException isForSomethingElse) {
            return;
        }
        JSONArray profiles = new JSONArray();
        for (MediaCodecInfo.CodecProfileLevel level : can.profileLevels) profiles.put(level.profile);
        JSONArray colours = new JSONArray();
        for (int colour : can.colorFormats) colours.put(colour);
        all.put(new JSONObject()
            .put("coding", coding)
            .put("name", codec.getName())
            .put("encodes", codec.isEncoder())
            .put("isHardware", isHardware(codec))
            .put("profiles", profiles)
            .put("colours", colours));
    }

    private static boolean isHardware(MediaCodecInfo codec) {
        if (Build.VERSION.SDK_INT >= 29) return codec.isHardwareAccelerated();
        return !codec.getName().startsWith("OMX.google.")
            && !codec.getName().startsWith("c2.android.");
    }
}
