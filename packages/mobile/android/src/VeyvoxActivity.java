package io.github.bernardokcosta.veyvox;

import android.app.AlertDialog;
import android.app.NativeActivity;
import android.text.InputType;
import android.view.View;
import android.view.WindowManager;
import android.view.inputmethod.EditorInfo;
import android.widget.EditText;
import android.widget.FrameLayout;
import java.util.concurrent.atomic.AtomicReference;

/**
 * Supplies the native InputConnection missing from NativeActivity. The Rust
 * client owns all navigation, drafts, sign-in and networking.
 */
public final class VeyvoxActivity extends NativeActivity {
    private final AtomicReference<String> editResult = new AtomicReference<>();
    private AlertDialog editor;

    public void showTextEditor(String title, String initial, int role, boolean masked) {
        editResult.set(null);
        runOnUiThread(() -> {
            if (isFinishing() || isDestroyed() || editor != null) {
                editResult.set("0");
                return;
            }

            EditText input = new EditText(this);
            input.setSingleLine(true);
            input.setSaveEnabled(false);
            input.setImeOptions(EditorInfo.IME_ACTION_DONE | EditorInfo.IME_FLAG_NO_EXTRACT_UI);
            input.setContentDescription(title);
            switch (role) {
                case 1:
                    input.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_URI);
                    input.setImportantForAutofill(View.IMPORTANT_FOR_AUTOFILL_NO);
                    break;
                case 2:
                    input.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS);
                    input.setAutofillHints(View.AUTOFILL_HINT_USERNAME);
                    break;
                case 3:
                    input.setInputType(InputType.TYPE_CLASS_TEXT | (masked
                        ? InputType.TYPE_TEXT_VARIATION_PASSWORD : InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD));
                    input.setAutofillHints(View.AUTOFILL_HINT_PASSWORD);
                    input.setImeOptions(input.getImeOptions() | EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING);
                    break;
                default:
                    input.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_CAP_SENTENCES);
                    input.setImportantForAutofill(View.IMPORTANT_FOR_AUTOFILL_NO);
                    break;
            }
            input.setText(initial);
            input.setSelection(input.length());
            FrameLayout body = new FrameLayout(this);
            int padding = Math.round(24 * getResources().getDisplayMetrics().density);
            body.setPadding(padding, 0, padding, 0);
            body.addView(input, new FrameLayout.LayoutParams(
                FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.WRAP_CONTENT));

            AlertDialog dialog = new AlertDialog.Builder(this)
                .setTitle(title)
                .setView(body)
                .setNegativeButton(android.R.string.cancel, null)
                .setPositiveButton(android.R.string.ok, (ignored, button) ->
                    editResult.set("1" + input.getText().toString()))
                .create();
            editor = dialog;
            dialog.setOnDismissListener(ignored -> {
                editResult.compareAndSet(null, "0");
                input.getText().clear();
                editor = null;
            });
            input.setOnEditorActionListener((view, action, event) -> {
                if (action != EditorInfo.IME_ACTION_DONE) return false;
                editResult.set("1" + input.getText().toString());
                dialog.dismiss();
                return true;
            });
            input.requestFocus();
            if (dialog.getWindow() != null) {
                dialog.getWindow().setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE
                    | WindowManager.LayoutParams.SOFT_INPUT_STATE_ALWAYS_VISIBLE);
            }
            dialog.show();
        });
    }

    public String takeTextEditResult() {
        return editResult.getAndSet(null);
    }
}
