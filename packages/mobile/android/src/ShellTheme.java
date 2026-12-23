package io.github.bernardokcosta.veyvox;

import android.app.Activity;
import android.content.Context;
import android.content.SharedPreferences;
import android.content.res.Configuration;
import android.view.View;
import android.view.Window;

/**
 * Colours of the native screens and of the bars around the page. The server
 * picker and error screens follow the system through `values` and
 * `values-night`; the page has its own setting, so the bars take whatever theme
 * it reports, and that is kept for the moment before the next page paints.
 */
final class ShellTheme {
    private static final String PREFERENCES = "theme";
    private static final String PAGE_DARK = "page_dark";

    private ShellTheme() {}

    static boolean systemDark(Context context) {
        int night = context.getResources().getConfiguration().uiMode & Configuration.UI_MODE_NIGHT_MASK;
        return night == Configuration.UI_MODE_NIGHT_YES;
    }

    static boolean pageDark(Context context) {
        SharedPreferences saved = context.getSharedPreferences(PREFERENCES, Context.MODE_PRIVATE);
        return saved.getBoolean(PAGE_DARK, systemDark(context));
    }

    static void savePage(Context context, boolean dark) {
        context.getSharedPreferences(PREFERENCES, Context.MODE_PRIVATE).edit().putBoolean(PAGE_DARK, dark).apply();
    }

    /** Colours the bars and the area behind the content; returns that colour. */
    @SuppressWarnings("deprecation") // the replacement needs Android 11
    static int apply(Activity activity, View content, boolean dark) {
        Configuration configuration = new Configuration(activity.getResources().getConfiguration());
        configuration.uiMode = configuration.uiMode & ~Configuration.UI_MODE_NIGHT_MASK
            | (dark ? Configuration.UI_MODE_NIGHT_YES : Configuration.UI_MODE_NIGHT_NO);
        int background = activity.createConfigurationContext(configuration).getColor(R.color.shell_background);
        Window window = activity.getWindow();
        window.setStatusBarColor(background);
        window.setNavigationBarColor(background);
        View decor = window.getDecorView();
        int darkIcons = View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR | View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR;
        int flags = decor.getSystemUiVisibility();
        decor.setSystemUiVisibility(dark ? flags & ~darkIcons : flags | darkIcons);
        content.setBackgroundColor(background);
        return background;
    }
}
