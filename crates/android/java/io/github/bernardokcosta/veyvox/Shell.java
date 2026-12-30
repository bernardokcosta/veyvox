package io.github.bernardokcosta.veyvox;

import android.content.Context;
import android.content.Intent;
import android.os.Handler;
import android.os.Looper;
import android.util.Log;
import android.view.Surface;
import android.os.Bundle;
import android.view.View;
import android.view.accessibility.AccessibilityNodeInfo;
import android.widget.Toast;

import java.io.File;
import java.lang.ref.WeakReference;
import org.json.JSONException;
import org.json.JSONObject;

/**
 * The way between Java and Rust: `crates/android/src/entry.rs` has the native methods, and
 * `crates/java/src/words.rs` what is said in JSON.
 *
 * The page is drawn by a thread that begins with the first activity and ends with the app, so
 * everything here belongs to the app and asks the activity only while there is one.
 */
final class Shell {
    static final String TAG = "Veyvox";
    /** Under this name is the app that delivers. */
    private static final String PUSH = "push";

    private static final Handler MAIN = new Handler(Looper.getMainLooper());
    private static Context app;
    private static volatile WeakReference<VeyvoxActivity> activity = new WeakReference<>(null);
    private static Secrets secrets;
    private static Clipboard clipboard;
    private static Labels labels;
    private static Permissions permissions;
    private static Sounds sounds;
    private static Cameras cameras;
    private static Screens screens;
    private static Notices notices;
    private static Files files;
    private static Pages pages;
    private static Strength strength;
    private static volatile boolean isRunning;
    private static volatile boolean isSeen;

    static {
        System.loadLibrary("veyvox_android");
    }

    private Shell() {}

    /** What there is without a page: enough to tell somebody something, and to do little. */
    static synchronized void prepare(Context context) {
        if (app != null) return;
        app = context.getApplicationContext();
        secrets = new Secrets(app);
        labels = new Labels(app);
        notices = new Notices(app, labels);
    }

    /** Called on the main thread. Only the first time does something. */
    static void start(Context context, float density) {
        if (isRunning) return;
        prepare(context);
        clipboard = new Clipboard(app);
        permissions = new Permissions(app);
        sounds = new Sounds(app, labels, MAIN);
        cameras = new Cameras(app, labels);
        screens = new Screens(app, MAIN);
        files = new Files(app);
        pages = new Pages(app);
        isRunning = true;
        begin(app.getFilesDir().getPath(), app.getCacheDir().getPath(), density);
        strength = new Strength(app, () -> {
            VeyvoxActivity shown = activity.get();
            if (shown != null) shown.tellLooks();
        });
    }

    static void belongTo(VeyvoxActivity next) {
        activity = new WeakReference<>(next);
    }

    /** The one that is there now, or null. */
    static VeyvoxActivity activity() {
        VeyvoxActivity now = activity.get();
        return now == null || now.isDestroyed() ? null : now;
    }

    static boolean isAllowed(String permission) {
        return permissions.isAllowed(permission);
    }

    /** Whether there is a page. Without one Android began the app only for a notification. */
    static boolean isRunning() {
        return isRunning;
    }

    /** Whether somebody has the app on the screen. */
    static boolean isSeen() {
        return isSeen;
    }

    static void setSeen(boolean next) {
        isSeen = next;
        if (isSeen) CallService.look(app);
        pages.setSeen(isSeen);
    }

    /** The app that delivers what a server says, or null. */
    static String deliverer() {
        return app.getSharedPreferences(PUSH, Context.MODE_PRIVATE).getString(PUSH, null);
    }

    private static void deliverThrough(String next) {
        app.getSharedPreferences(PUSH, Context.MODE_PRIVATE).edit().putString(PUSH, next).apply();
    }

    static Files files() {
        return files;
    }

    static Pages pages() {
        return pages;
    }

    static Notices notices() {
        return notices;
    }

    static Screens screens() {
        return screens;
    }

    static void onMain(Runnable work) {
        MAIN.post(work);
    }

    /** Does something with the activity later, if there still is one then. */
    private static void show(java.util.function.Consumer<VeyvoxActivity> work) {
        MAIN.post(() -> {
            VeyvoxActivity now = activity();
            if (now != null) work.accept(now);
        });
    }

    /** Tells Rust something that nobody asked for. */
    /** Says something for a moment, over whatever is on the screen. */
    static void say(int text) {
        MAIN.post(() -> Toast.makeText(app, text, Toast.LENGTH_LONG).show());
    }

    static void tell(JSONObject words) {
        tell(words.toString());
    }

    static void tell(String name, Object... pairs) {
        tell(words(name, pairs));
    }

    static JSONObject words(String name, Object... pairs) {
        try {
            JSONObject words = new JSONObject().put("tell", name);
            for (int at = 0; at < pairs.length; at += 2) {
                words.put((String) pairs[at], pairs[at + 1]);
            }
            return words;
        } catch (JSONException error) {
            throw new IllegalArgumentException(error);
        }
    }

    /**
     * What Rust asks, from any thread but the main one. The answer is JSON too, or null.
     * Nothing here waits for the main thread unless a person has to answer: the main thread
     * may be waiting for the one that asks, see {@link Page#surfaceDestroyed}.
     */
    static String ask(String words, Surface canvas) throws JSONException {
        JSONObject question = new JSONObject(words);
        String name = question.getString("ask");
        switch (name) {
            case "secret":
                return quoted(secrets.read(question.getString("name")));
            case "keepSecret":
                secrets.keep(question.getString("name"), text(question, "secret"));
                return null;
            case "oldServer":
                // Its activity kept the address here.
                return quoted(app.getSharedPreferences("instance", Context.MODE_PRIVATE)
                    .getString("origin", null));
            case "copied":
                return JSONObject.quote(clipboard.text());
            case "copy":
                clipboard.copy(question.getString("text"));
                return null;
            case "open":
                show(it -> it.open(question.optString("address")));
                return null;
            case "fullScreen":
                show(it -> it.setFull(question.optBoolean("isFull")));
                return null;
            case "colours":
                show(it -> it.setLight(question.optBoolean("isLight")));
                return null;
            case "field":
                JSONObject field = question.optJSONObject("field");
                show(it -> it.page().write(field));
                return null;
            case "showKeyboard":
                show(it -> it.page().showKeyboard());
                return null;
            case "soundDevices":
                return sounds.devices().toString();
            case "callSound":
                sounds.setCall(question.getBoolean("isOn"), text(question, "speakers"));
                return null;
            case "allow":
                return String.valueOf(permissions.allow(question.getString("permission")));
            case "codecs":
                return Codecs.all().toString();
            case "cameras":
                return cameras.all().toString();
            case "openCamera":
                return cameras.open(question.getInt("ticket"), question.getString("id"),
                    question.getJSONObject("mode"), canvas).toString();
            case "openScreen":
                return screens.open(question.getInt("ticket")).toString();
            case "drawScreen":
                return String.valueOf(screens.draw(question.getInt("ticket"),
                    question.getInt("width"), question.getInt("height"), canvas));
            case "close":
                cameras.close(question.getInt("ticket"));
                screens.close(question.getInt("ticket"));
                return null;
            case "permits":
                return permissions.all().toString();
            case "openSettings":
                permissions.openSettings();
                return null;
            case "labels":
                labels.keep(question.getJSONObject("labels"));
                notices.nameKinds();
                return null;
            case "notify":
                notices.show(question);
                return null;
            case "shown":
                return notices.shown().toString();
            case "withdraw":
                notices.withdraw(question.getString("tag"));
                return null;
            case "showCall":
                JSONObject call = question.optJSONObject("call");
                MAIN.post(() -> CallService.show(app, call));
                return null;
            case "chooseFiles":
                return files.choose(new File(question.getString("folder")),
                    question.getJSONArray("types"), question.getBoolean("many")).toString();
            case "copiedFiles":
                return files.copied(new File(question.getString("folder"))).toString();
            case "pageChanged":
                MAIN.post(() -> {
                    VeyvoxActivity shown = activity.get();
                    if (shown != null) spokenChanged(shown.page());
                });
                return null;
            case "handed":
                Intent handed = VeyvoxActivity.takeHanded();
                return handed == null ? null
                    : files.handed(handed, new File(question.getString("folder"))).toString();
            case "saveFile":
                return String.valueOf(files.save(new File(question.getString("path")),
                    question.getString("name")));
            case "copyPicture":
                files.copyPicture(new File(question.getString("path")));
                return null;
            case "openPage":
                MAIN.post(() -> pages.open(question));
                return null;
            case "placePage":
                MAIN.post(() -> pages.place(question.optInt("page"), question.optJSONArray("place")));
                return null;
            case "tellPage":
                MAIN.post(() -> pages.tell(question.optInt("page"), question.optString("text")));
                return null;
            case "focusPage":
                MAIN.post(() -> pages.focus(question.optInt("page"), question.optBoolean("hasFocus")));
                return null;
            case "closePage":
                MAIN.post(() -> pages.close(question.optInt("page")));
                return null;
            case "giveTouch":
                Integer to = question.isNull("page") ? null : question.optInt("page");
                show(it -> it.page().give(question.optInt("gesture"), to));
                return null;
            case "present":
                show(it -> it.present(question.optBoolean("isImmersive"),
                    question.optString("orientation"), question.optBoolean("keepAwake")));
                return null;
            case "pushThrough":
                return quoted(Push.through(app, text(question, "last")));
            case "pushBegin":
                deliverThrough(question.getString("through"));
                Push.begin(app, question.getString("through"), question.getString("token"),
                    question.getString("key"));
                return null;
            case "pushEnd":
                Push.end(app, question.getString("through"), question.getString("token"));
                return null;
            case "leave":
                show(it -> it.moveTaskToBack(true));
                return null;
            default:
                Log.w(TAG, "nobody answers " + name);
                return null;
        }
    }

    /** A text, or null if there is none: JSON has a null of its own. */
    private static String text(JSONObject from, String name) {
        return from.isNull(name) ? null : from.optString(name);
    }

    private static String quoted(String text) {
        return text == null ? "null" : JSONObject.quote(text);
    }

    private static native void begin(String folder, String spare, float density);
    static native void shown(Surface canvas, int width, int height);
    static native void resized(int width, int height);
    /** Comes back when nobody draws any more. */
    static native void hidden();
    static native void finger(int gesture, int id, int mouse, float x, float y, float pressure);
    static native void wheel(float x, float y, float across, float down);
    static native void key(boolean isDown, int code, int letter, int modifiers, boolean isRepeated);
    static native void edit(int round, String text, int start, int end);
    static native void covered(int height);
    static native void density(float density);
    static native void focus(boolean hasFocus);
    private static native void tell(String words);
    /** Something was delivered. Needs no page, but time. */
    static native void receive(String token, byte[] sealed);
    /** Somebody pressed a button while nobody sees the page. Whether it was done. Takes seconds. */
    static native boolean press(String words);

    // For whoever reads the page aloud, all on the main thread. See `spoken.rs`.
    static native AccessibilityNodeInfo spoken(View view, int number);
    static native AccessibilityNodeInfo spokenFocus(View view, int kind);
    static native boolean spokenAct(View view, int number, int action, Bundle more);
    static native boolean spokenHover(View view, int action, float x, float y);
    static native void spokenChanged(View view);
    static native void spokenOver();
    static native void spokenFrame(int color, int width);
}
