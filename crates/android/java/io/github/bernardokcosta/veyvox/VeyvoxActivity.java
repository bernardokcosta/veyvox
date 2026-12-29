package io.github.bernardokcosta.veyvox;

import android.app.Activity;
import android.content.ActivityNotFoundException;
import android.content.Intent;
import android.content.pm.ActivityInfo;
import android.content.res.Configuration;
import android.graphics.Point;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.provider.Settings;
import android.util.DisplayMetrics;
import android.view.View;
import android.view.Window;
import android.view.WindowInsets;
import android.view.WindowManager;
import android.widget.FrameLayout;
import android.widget.Toast;

import java.util.concurrent.atomic.AtomicReference;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

/** The window of the app: a page that Rust draws, between the bars of the system. */
public final class VeyvoxActivity extends Activity {
    /** A phone that is set to larger letters than this still has to show the page. */
    private static final float SMALLEST_LETTERS = 0.85f;
    private static final float LARGEST_LETTERS = 1.3f;
    @SuppressWarnings("deprecation") // the replacements need Android 11
    private static final int HIDES = View.SYSTEM_UI_FLAG_FULLSCREEN
        | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION | View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY;
    @SuppressWarnings("deprecation")
    private static final int COVERS = View.SYSTEM_UI_FLAG_LAYOUT_STABLE
        | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION;
    private static final String THEME = "theme";
    private static final String IS_LIGHT = "is-light";

    private FrameLayout frame;
    private Page page;
    private static final AtomicReference<Intent> handed = new AtomicReference<>();
    private boolean isSeen;
    private boolean isFull;
    /** What a game wants, beside {@link #isFull}. */
    private boolean isImmersive;
    private float density;

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        density = pixels();
        Shell.start(this, density);
        Shell.belongTo(this);
        frame = new FrameLayout(this);
        page = new Page(this, Shell.pages());
        frame.addView(page);
        Shell.pages().belongTo(this, frame);
        frame.setOnApplyWindowInsetsListener((view, insets) -> fit(insets));
        setContentView(frame);
        takeWholeScreen();
        setLight(getSharedPreferences(THEME, MODE_PRIVATE).getBoolean(IS_LIGHT, isSystemLight()));
        page.requestFocus();
        tellLooks();
        // One that was there before comes with what opened it long ago.
        if (state == null) hear(getIntent());
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        hear(intent);
    }

    /**
     * What the app was opened for: a notification, or something to send. Any other app can say
     * the same.
     */
    private static void hear(Intent intent) {
        if ((intent.getFlags() & Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY) != 0) return;
        String action = intent.getAction();
        if (Intent.ACTION_SEND.equals(action) || Intent.ACTION_SEND_MULTIPLE.equals(action)) {
            handed.set(intent);
            Shell.tell("handed");
            return;
        }
        String about = intent.getStringExtra(Notices.ABOUT);
        if (about == null) return;
        boolean isOwn = Shell.notices().isOwn(intent);
        boolean accepts = "accept".equals(action) && isOwn;
        // The call may be over by now, and then nothing else ends the ringing.
        if (accepts) Shell.notices().withdraw(intent.getStringExtra(RingActivity.TAG));
        Shell.tell("pressed", "button", accepts ? "accept" : "open", "about", about, "text", "");
    }

    /** What is beside the page is coloured here, see {@link #setLight}. */
    @SuppressWarnings("deprecation") // since Android 15 the bars have no colour of their own
    private void takeWholeScreen() {
        Window window = getWindow();
        window.setStatusBarColor(0);
        window.setNavigationBarColor(0);
        window.getAttributes().layoutInDisplayCutoutMode =
            WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES;
        if (Build.VERSION.SDK_INT >= 29) window.setNavigationBarContrastEnforced(false);
    }

    /** What another app sent last, once. */
    static Intent takeHanded() {
        return handed.getAndSet(null);
    }

    Page page() {
        return page;
    }

    @Override
    protected void onDestroy() {
        if (Shell.activity() == null) Dialogs.dropAll();
        Shell.pages().leave(frame);
        super.onDestroy();
    }

    @Override
    protected void onActivityResult(int number, int result, Intent data) {
        Dialogs.answered(number, result, data);
    }

    @Override
    public void onRequestPermissionsResult(int number, String[] names, int[] results) {
        Dialogs.answered(number, results.length, null);
    }

    @Override
    protected void onStart() {
        super.onStart();
        isSeen = true;
        Shell.setSeen(true);
        tellLooks();
    }

    @Override
    protected void onStop() {
        isSeen = false;
        Shell.setSeen(false);
        tellLooks();
        super.onStop();
    }

    @Override
    public void onWindowFocusChanged(boolean hasFocus) {
        super.onWindowFocusChanged(hasFocus);
        Shell.focus(hasFocus);
    }

    @Override
    public void onConfigurationChanged(Configuration next) {
        super.onConfigurationChanged(next);
        if (density != pixels()) {
            density = pixels();
            Shell.density(density);
        }
        tellLooks();
    }

    @Override
    @SuppressWarnings("deprecation") // it is still what every version calls
    public void onBackPressed() {
        Shell.tell("back");
    }

    /** How many pixels of the screen one of the page is, with letters as large as wanted. */
    private float pixels() {
        float letters = getResources().getConfiguration().fontScale;
        return getResources().getDisplayMetrics().density
            * Math.max(SMALLEST_LETTERS, Math.min(LARGEST_LETTERS, letters));
    }

    private boolean isSystemLight() {
        int night = getResources().getConfiguration().uiMode & Configuration.UI_MODE_NIGHT_MASK;
        return night != Configuration.UI_MODE_NIGHT_YES;
    }

    @SuppressWarnings("deprecation") // the replacement needs Android 11
    private void tellLooks() {
        Point size = new Point();
        getWindowManager().getDefaultDisplay().getRealSize(size);
        JSONArray languages = new JSONArray();
        android.os.LocaleList chosen = getResources().getConfiguration().getLocales();
        for (int at = 0; at < chosen.size(); at++) languages.put(chosen.get(at).toLanguageTag());
        float speed = Settings.Global.getFloat(getContentResolver(),
            Settings.Global.ANIMATOR_DURATION_SCALE, 1);
        try {
            Shell.tell(new JSONObject()
                .put("tell", "looks")
                .put("isLight", isSystemLight())
                .put("lessMotion", speed == 0)
                .put("languages", languages)
                .put("screen", new JSONArray().put(size.x / density).put(size.y / density))
                .put("isSeen", isSeen));
        } catch (JSONException error) {
            throw new IllegalStateException(error);
        }
    }

    /** The bars get the darkest surface of the page, and marks that can be seen on it. */
    @SuppressWarnings("deprecation") // the replacement needs Android 11
    void setLight(boolean isLight) {
        getSharedPreferences(THEME, MODE_PRIVATE).edit().putBoolean(IS_LIGHT, isLight).apply();
        frame.setBackgroundColor(getColor(isLight ? R.color.page_light : R.color.page_dark));
        View decor = getWindow().getDecorView();
        int dark = View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR | View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR;
        int flags = decor.getSystemUiVisibility();
        decor.setSystemUiVisibility(isLight ? flags | dark : flags & ~dark);
        setFull(isFull);
    }

    /** The window always has the whole screen, and {@link #fit} leaves out the bars. */
    @SuppressWarnings("deprecation") // the replacement needs Android 11
    void setFull(boolean next) {
        isFull = next;
        if (hasWholeScreen()) {
            hideBars(getWindow());
        } else {
            View decor = getWindow().getDecorView();
            decor.setSystemUiVisibility(decor.getSystemUiVisibility() & ~HIDES | COVERS);
        }
        frame.requestApplyInsets();
    }

    private boolean hasWholeScreen() {
        return isFull || isImmersive;
    }

    @SuppressWarnings("deprecation") // the replacement needs Android 11
    static void hideBars(Window window) {
        View decor = window.getDecorView();
        decor.setSystemUiVisibility(decor.getSystemUiVisibility() | HIDES | COVERS);
    }

    /** How a game wants the screen. */
    void present(boolean isImmersive, String orientation, boolean keepsAwake) {
        this.isImmersive = isImmersive;
        setFull(isFull);
        int awake = WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON;
        getWindow().setFlags(keepsAwake ? awake : 0, awake);
        setRequestedOrientation("landscape".equals(orientation)
            ? ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
            : "portrait".equals(orientation) ? ActivityInfo.SCREEN_ORIENTATION_SENSOR_PORTRAIT
            : ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED);
    }

    /** The page is between the bars, and the keyboard covers a part of it. */
    @SuppressWarnings("deprecation") // the replacement needs Android 11
    private WindowInsets fit(WindowInsets insets) {
        int left = 0;
        int top = 0;
        int right = 0;
        int bottom = 0;
        int keyboard;
        if (Build.VERSION.SDK_INT >= 30) {
            android.graphics.Insets bars = insets.getInsets(
                WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout());
            if (!hasWholeScreen()) {
                left = bars.left;
                top = bars.top;
                right = bars.right;
                bottom = bars.bottom;
            }
            keyboard = insets.getInsets(WindowInsets.Type.ime()).bottom;
        } else {
            if (!hasWholeScreen()) {
                left = insets.getStableInsetLeft();
                top = insets.getStableInsetTop();
                right = insets.getStableInsetRight();
                bottom = insets.getStableInsetBottom();
            }
            keyboard = insets.getSystemWindowInsetBottom();
        }
        frame.setPadding(left, top, right, bottom);
        Shell.covered(Math.max(0, keyboard - bottom));
        return insets;
    }

    /** Shows a page or writes a mail in the app for it. */
    void open(String address) {
        Intent intent = new Intent(Intent.ACTION_VIEW, Uri.parse(address));
        try {
            startActivity(intent.addCategory(Intent.CATEGORY_BROWSABLE));
        } catch (ActivityNotFoundException error) {
            Toast.makeText(this, R.string.no_external_app, Toast.LENGTH_LONG).show();
        }
    }
}
