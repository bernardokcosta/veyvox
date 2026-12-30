package io.github.bernardokcosta.veyvox;

import android.content.Context;
import android.media.AudioAttributes;
import android.media.AudioDeviceCallback;
import android.media.AudioDeviceInfo;
import android.media.AudioFocusRequest;
import android.media.AudioManager;
import android.os.Build;
import android.os.Handler;
import android.os.PowerManager;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.util.Arrays;
import java.util.HashSet;
import java.util.List;
import java.util.Set;

/** Microphones and speakers, and which of them a call uses. */
final class Sounds {
    /** What somebody puts on or connects is meant to be used. The first is the best. */
    private static final List<Integer> SPEAKERS = Arrays.asList(
        26, // TYPE_BLE_HEADSET, Android 12
        AudioDeviceInfo.TYPE_BLUETOOTH_SCO,
        AudioDeviceInfo.TYPE_HEARING_AID,
        AudioDeviceInfo.TYPE_USB_HEADSET,
        AudioDeviceInfo.TYPE_WIRED_HEADSET,
        AudioDeviceInfo.TYPE_WIRED_HEADPHONES,
        AudioDeviceInfo.TYPE_USB_DEVICE,
        AudioDeviceInfo.TYPE_BUILTIN_SPEAKER,
        AudioDeviceInfo.TYPE_BUILTIN_EARPIECE);
    private static final List<Integer> MICROPHONES = Arrays.asList(
        26,
        AudioDeviceInfo.TYPE_BLUETOOTH_SCO,
        AudioDeviceInfo.TYPE_USB_HEADSET,
        AudioDeviceInfo.TYPE_WIRED_HEADSET,
        AudioDeviceInfo.TYPE_USB_DEVICE,
        AudioDeviceInfo.TYPE_BUILTIN_MIC);

    private final AudioManager audio;
    private final Labels labels;
    /** Others are quieter during a call, and do not stop. */
    private final AudioFocusRequest attention;
    /** Turns the screen off while the phone is at an ear, or null if it cannot. */
    private final PowerManager.WakeLock atEar;
    private boolean isInCall;
    /** The key of the speakers that somebody chose, or null. */
    private String chosen;

    Sounds(Context context, Labels labels, Handler handler) {
        audio = context.getSystemService(AudioManager.class);
        this.labels = labels;
        attention = new AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN_TRANSIENT_MAY_DUCK)
            .setAudioAttributes(new AudioAttributes.Builder()
                .setUsage(AudioAttributes.USAGE_VOICE_COMMUNICATION)
                .setContentType(AudioAttributes.CONTENT_TYPE_SPEECH)
                .build())
            .setOnAudioFocusChangeListener(change -> {}, handler)
            .build();
        PowerManager power = context.getSystemService(PowerManager.class);
        atEar = power.isWakeLockLevelSupported(PowerManager.PROXIMITY_SCREEN_OFF_WAKE_LOCK)
            ? power.newWakeLock(PowerManager.PROXIMITY_SCREEN_OFF_WAKE_LOCK, "veyvox:ear")
            : null;
        audio.registerAudioDeviceCallback(new AudioDeviceCallback() {
            @Override
            public void onAudioDevicesAdded(AudioDeviceInfo[] added) {
                changed();
            }

            @Override
            public void onAudioDevicesRemoved(AudioDeviceInfo[] removed) {
                changed();
            }
        }, handler);
    }

    private void changed() {
        synchronized (this) {
            if (isInCall) route();
        }
        Shell.tell("soundDevices");
    }

    JSONArray devices() throws JSONException {
        JSONArray all = new JSONArray();
        put(all, Arrays.asList(audio.getDevices(AudioManager.GET_DEVICES_INPUTS)), true);
        put(all, speakers(), false);
        return all;
    }

    /** What can play a call. */
    private List<AudioDeviceInfo> speakers() {
        return Build.VERSION.SDK_INT >= 31
            ? audio.getAvailableCommunicationDevices()
            : Arrays.asList(audio.getDevices(AudioManager.GET_DEVICES_OUTPUTS));
    }

    private void put(JSONArray all, List<AudioDeviceInfo> devices, boolean hears)
            throws JSONException {
        AudioDeviceInfo best = best(devices, hears ? MICROPHONES : SPEAKERS);
        Set<String> known = new HashSet<>();
        for (AudioDeviceInfo device : devices) {
            // A phone can have several microphones that it uses as one.
            boolean isOne = (hears ? MICROPHONES : SPEAKERS).contains(device.getType())
                && known.add(key(device));
            if (!isOne) continue;
            all.put(new JSONObject()
                .put("id", device.getId())
                .put("key", key(device))
                .put("name", name(device))
                .put("hears", hears)
                .put("isDefault", best != null && key(best).equals(key(device))));
        }
    }

    private static AudioDeviceInfo best(List<AudioDeviceInfo> devices, List<Integer> order) {
        for (int type : order) {
            for (AudioDeviceInfo device : devices) {
                if (device.getType() == type) return device;
            }
        }
        return null;
    }

    /** Numbers are given anew each time something is connected. */
    private static String key(AudioDeviceInfo device) {
        return device.getType() + ":" + device.getProductName();
    }

    private String name(AudioDeviceInfo device) {
        switch (device.getType()) {
            case AudioDeviceInfo.TYPE_BUILTIN_SPEAKER:
                return labels.get("speaker", R.string.speaker);
            case AudioDeviceInfo.TYPE_BUILTIN_EARPIECE:
                return labels.get("earpiece", R.string.earpiece);
            case AudioDeviceInfo.TYPE_BUILTIN_MIC:
                return labels.get("microphone", R.string.microphone);
            case AudioDeviceInfo.TYPE_WIRED_HEADSET:
            case AudioDeviceInfo.TYPE_WIRED_HEADPHONES:
                return labels.get("headphones", R.string.headphones);
            default:
                return device.getProductName().toString();
        }
    }

    /** The phone is in a call now, with these speakers or the best ones, or not any more. */
    synchronized void setCall(boolean isOn, String speakers) {
        chosen = speakers;
        if (isOn) {
            if (!isInCall) {
                isInCall = true;
                audio.setMode(AudioManager.MODE_IN_COMMUNICATION);
                audio.requestAudioFocus(attention);
            }
            route();
        } else if (isInCall) {
            isInCall = false;
            unroute();
            audio.setMode(AudioManager.MODE_NORMAL);
            audio.abandonAudioFocusRequest(attention);
        }
    }

    private void route() {
        List<AudioDeviceInfo> all = speakers();
        AudioDeviceInfo wanted = best(all, SPEAKERS);
        for (AudioDeviceInfo device : all) {
            if (key(device).equals(chosen)) wanted = device;
        }
        if (wanted == null) return;
        watchEar(wanted.getType() == AudioDeviceInfo.TYPE_BUILTIN_EARPIECE);
        if (Build.VERSION.SDK_INT >= 31) {
            audio.setCommunicationDevice(wanted);
        } else {
            routeBefore12(wanted.getType());
        }
    }

    @SuppressWarnings("deprecation") // there is nothing else before Android 12
    private void routeBefore12(int type) {
        boolean isBluetooth = type == AudioDeviceInfo.TYPE_BLUETOOTH_SCO;
        if (isBluetooth != audio.isBluetoothScoOn()) {
            if (isBluetooth) audio.startBluetoothSco();
            else audio.stopBluetoothSco();
            audio.setBluetoothScoOn(isBluetooth);
        }
        audio.setSpeakerphoneOn(type == AudioDeviceInfo.TYPE_BUILTIN_SPEAKER);
    }

    /** A cheek must not press anything while somebody listens as to a telephone. */
    private void watchEar(boolean isListening) {
        if (atEar == null || atEar.isHeld() == isListening) return;
        if (isListening) atEar.acquire();
        else atEar.release(PowerManager.RELEASE_FLAG_WAIT_FOR_NO_PROXIMITY);
    }

    private void unroute() {
        watchEar(false);
        if (Build.VERSION.SDK_INT >= 31) audio.clearCommunicationDevice();
        else routeBefore12(AudioDeviceInfo.TYPE_BUILTIN_EARPIECE);
    }
}
