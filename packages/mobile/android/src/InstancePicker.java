package io.github.bernardokcosta.veyvox;

import android.app.Activity;
import android.content.res.ColorStateList;
import android.graphics.Color;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.graphics.drawable.RippleDrawable;
import android.text.InputType;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.view.inputmethod.EditorInfo;
import android.widget.Button;
import android.widget.EditText;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;

import java.util.function.Consumer;

final class InstancePicker {
    private final Activity activity;
    private final Typeface regular;
    private final Typeface bold;

    InstancePicker(Activity activity) {
        this.activity = activity;
        regular = Typeface.createFromAsset(activity.getAssets(), "DMSans-Regular.ttf");
        bold = Typeface.createFromAsset(activity.getAssets(), "DMSans-Bold.ttf");
    }

    View address(String current, Consumer<String> connect, Runnable cancel) {
        LinearLayout card = card();
        header(card, R.string.picker_title, R.string.picker_description);

        TextView label = text(R.string.server_address, 14, R.color.shell_text, bold);
        label.setLabelFor(R.id.server_address);
        add(card, label, 24);

        EditText field = new EditText(activity);
        field.setId(R.id.server_address);
        field.setSingleLine(true);
        field.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_URI);
        field.setImeOptions(EditorInfo.IME_ACTION_GO);
        field.setImportantForAutofill(View.IMPORTANT_FOR_AUTOFILL_NO);
        field.setTypeface(regular);
        field.setTextColor(activity.getColor(R.color.shell_text));
        field.setHintTextColor(activity.getColor(R.color.shell_muted));
        field.setHint(R.string.server_address_example);
        field.setText(current);
        field.setMinHeight(dp(52));
        field.setPadding(dp(14), 0, dp(14), 0);
        field.setBackground(rounded(R.color.shell_input, 12));
        add(card, field, 6);

        Runnable submit = () -> {
            String address = ServerAddress.parse(field.getText().toString());
            if (address == null) {
                field.setError(activity.getText(R.string.invalid_address));
                field.requestFocus();
                return;
            }
            connect.accept(address);
        };
        field.setOnEditorActionListener((view, action, event) -> {
            if (action != EditorInfo.IME_ACTION_GO) return false;
            submit.run();
            return true;
        });
        add(card, button(R.string.connect, true, submit), 16);
        if (cancel != null) add(card, button(android.R.string.cancel, false, cancel), 8);
        return scroll(card);
    }

    View error(int description, Runnable retry, Runnable changeServer) {
        LinearLayout card = card();
        header(card, R.string.cannot_open, description);
        add(card, button(R.string.retry, true, retry), 20);
        add(card, button(R.string.change_server, false, changeServer), 8);
        return scroll(card);
    }

    private LinearLayout card() {
        LinearLayout card = new LinearLayout(activity) {
            @Override
            protected void onMeasure(int widthSpec, int heightSpec) {
                int width = Math.min(MeasureSpec.getSize(widthSpec), dp(440));
                super.onMeasure(MeasureSpec.makeMeasureSpec(width, MeasureSpec.EXACTLY), heightSpec);
            }
        };
        card.setOrientation(LinearLayout.VERTICAL);
        card.setPadding(dp(24), dp(24), dp(24), dp(24));
        card.setBackground(rounded(R.color.shell_surface, 22));
        card.setFocusableInTouchMode(true);
        return card;
    }

    private View scroll(LinearLayout card) {
        ScrollView scroll = new ScrollView(activity);
        scroll.setFillViewport(true);
        scroll.setBackgroundColor(activity.getColor(R.color.shell_background));
        LinearLayout wrapper = new LinearLayout(activity);
        wrapper.setGravity(Gravity.CENTER);
        wrapper.setPadding(dp(20), dp(20), dp(20), dp(20));
        scroll.addView(wrapper, new ScrollView.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));
        wrapper.addView(card, new LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));
        card.requestFocus();
        return scroll;
    }

    private void header(LinearLayout card, int title, int description) {
        ImageView logo = new ImageView(activity);
        logo.setImageResource(R.drawable.ic_launcher);
        logo.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);
        LinearLayout.LayoutParams logoParams = new LinearLayout.LayoutParams(dp(58), dp(58));
        logoParams.gravity = Gravity.CENTER;
        card.addView(logo, logoParams);
        TextView heading = text(title, 25, R.color.shell_text, bold);
        heading.setGravity(Gravity.CENTER);
        heading.setAccessibilityHeading(true);
        add(card, heading, 14);
        TextView summary = text(description, 15, R.color.shell_muted, regular);
        summary.setGravity(Gravity.CENTER);
        add(card, summary, 8);
    }

    private TextView text(int value, int size, int color, Typeface typeface) {
        TextView view = new TextView(activity);
        view.setText(value);
        view.setTextSize(size);
        view.setTypeface(typeface);
        view.setTextColor(activity.getColor(color));
        return view;
    }

    private Button button(int label, boolean primary, Runnable action) {
        Button button = new Button(activity);
        button.setText(label);
        button.setAllCaps(false);
        button.setTypeface(bold);
        button.setMinHeight(dp(48));
        button.setBackground(new RippleDrawable(
            ColorStateList.valueOf(activity.getColor(R.color.shell_muted)).withAlpha(64),
            rounded(primary ? R.color.shell_primary : R.color.shell_input, 14), null));
        button.setStateListAnimator(null);
        button.setTextColor(primary ? Color.WHITE : activity.getColor(R.color.shell_text));
        button.setOnClickListener(view -> action.run());
        return button;
    }

    private void add(LinearLayout layout, View child, int marginTop) {
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        lp.topMargin = dp(marginTop);
        layout.addView(child, lp);
    }

    private GradientDrawable rounded(int color, int radius) {
        GradientDrawable drawable = new GradientDrawable();
        drawable.setColor(activity.getColor(color));
        drawable.setCornerRadius(dp(radius));
        return drawable;
    }

    private int dp(int value) {
        return Math.round(value * activity.getResources().getDisplayMetrics().density);
    }
}
