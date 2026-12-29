package io.github.bernardokcosta.veyvox;

import android.text.Editable;
import android.text.InputType;
import android.text.Selection;
import android.text.SpannableStringBuilder;
import android.view.KeyEvent;
import android.view.View;
import android.view.inputmethod.BaseInputConnection;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputMethodManager;

import org.json.JSONArray;
import org.json.JSONObject;

/**
 * What the keyboard of the screen writes in: a copy of the field that somebody chose. The
 * keyboard changes it at once, and Rust hears what came of it, see `text.rs`.
 */
final class Typing extends BaseInputConnection {
    private final View view;
    private final InputMethodManager keyboard;
    private final Editable text;
    private final String purpose;
    private final boolean isLong;
    private int round;
    private int batches;
    private String toldText;
    private int toldStart;
    private int toldEnd;

    Typing(View view, InputMethodManager keyboard, JSONObject field) {
        super(view, true);
        this.view = view;
        this.keyboard = keyboard;
        purpose = field.optString("purpose");
        isLong = field.optBoolean("isLong");
        round = field.optInt("round");
        toldText = field.optString("text");
        text = new SpannableStringBuilder(toldText);
        select(field);
    }

    private void select(JSONObject field) {
        JSONArray selection = field.optJSONArray("selection");
        toldStart = Math.min(selection.optInt(0), text.length());
        toldEnd = Math.min(selection.optInt(1), text.length());
        Selection.setSelection(text, toldStart, toldEnd);
    }

    /**
     * Takes over what the page says of the same field if only the caret is elsewhere. For
     * another text the keyboard has to begin anew.
     */
    boolean goesOn(JSONObject field) {
        boolean isSame = purpose.equals(field.optString("purpose"))
            && isLong == field.optBoolean("isLong")
            && text.toString().contentEquals(field.optString("text"));
        if (!isSame) return false;
        round = field.optInt("round");
        removeComposingSpans(text);
        select(field);
        keyboard.updateSelection(view, toldStart, toldEnd, -1, -1);
        return true;
    }

    void describe(EditorInfo about) {
        about.initialSelStart = Selection.getSelectionStart(text);
        about.initialSelEnd = Selection.getSelectionEnd(text);
        about.inputType = kind();
        about.imeOptions = EditorInfo.IME_FLAG_NO_FULLSCREEN | EditorInfo.IME_FLAG_NO_EXTRACT_UI;
        if (isLong) {
            about.imeOptions |= EditorInfo.IME_FLAG_NO_ENTER_ACTION;
        } else {
            about.imeOptions |= "search".equals(purpose)
                ? EditorInfo.IME_ACTION_SEARCH : EditorInfo.IME_ACTION_DONE;
        }
        if (android.os.Build.VERSION.SDK_INT >= 30) about.setInitialSurroundingText(text);
    }

    private int kind() {
        int words = InputType.TYPE_CLASS_TEXT;
        switch (purpose) {
            case "password":
                return words | InputType.TYPE_TEXT_VARIATION_PASSWORD;
            case "email":
                return words | InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS;
            case "address":
                return words | InputType.TYPE_TEXT_VARIATION_URI;
            case "number":
                return InputType.TYPE_CLASS_NUMBER | InputType.TYPE_NUMBER_FLAG_DECIMAL;
            default:
                if (!isLong) return words;
                return words | InputType.TYPE_TEXT_FLAG_MULTI_LINE
                    | InputType.TYPE_TEXT_FLAG_AUTO_CORRECT | InputType.TYPE_TEXT_FLAG_CAP_SENTENCES;
        }
    }

    @Override
    public Editable getEditable() {
        return text;
    }

    @Override
    public boolean beginBatchEdit() {
        batches++;
        return true;
    }

    @Override
    public boolean endBatchEdit() {
        if (batches > 0) batches--;
        if (batches == 0) say();
        return batches > 0;
    }

    /** Tells Rust and the keyboard what is there now, if that is something else than before. */
    private void say() {
        if (batches > 0) return;
        int start = Math.max(0, Selection.getSelectionStart(text));
        int end = Math.max(0, Selection.getSelectionEnd(text));
        String now = text.toString();
        keyboard.updateSelection(view, start, end, getComposingSpanStart(text),
            getComposingSpanEnd(text));
        if (now.equals(toldText) && start == toldStart && end == toldEnd) return;
        toldText = now;
        toldStart = start;
        toldEnd = end;
        Shell.edit(round, now, start, end);
    }

    @Override
    public boolean commitText(CharSequence written, int caret) {
        // The key for a new line sends in most fields, and Rust knows which.
        if ("\n".contentEquals(written)) return press(KeyEvent.KEYCODE_ENTER);
        boolean isDone = super.commitText(written, caret);
        say();
        return isDone;
    }

    @Override
    public boolean setComposingText(CharSequence written, int caret) {
        boolean isDone = super.setComposingText(written, caret);
        say();
        return isDone;
    }

    @Override
    public boolean setComposingRegion(int start, int end) {
        boolean isDone = super.setComposingRegion(start, end);
        say();
        return isDone;
    }

    @Override
    public boolean finishComposingText() {
        boolean isDone = super.finishComposingText();
        say();
        return isDone;
    }

    @Override
    public boolean deleteSurroundingText(int before, int after) {
        boolean isDone = super.deleteSurroundingText(before, after);
        say();
        return isDone;
    }

    @Override
    public boolean deleteSurroundingTextInCodePoints(int before, int after) {
        boolean isDone = super.deleteSurroundingTextInCodePoints(before, after);
        say();
        return isDone;
    }

    @Override
    public boolean setSelection(int start, int end) {
        boolean isDone = super.setSelection(start, end);
        say();
        return isDone;
    }

    @Override
    public boolean performEditorAction(int action) {
        return press(KeyEvent.KEYCODE_ENTER);
    }

    @Override
    public boolean performContextMenuAction(int id) {
        int start = Math.min(Selection.getSelectionStart(text), Selection.getSelectionEnd(text));
        int end = Math.max(Selection.getSelectionStart(text), Selection.getSelectionEnd(text));
        Clipboard clipboard = new Clipboard(view.getContext());
        if (id == android.R.id.selectAll) {
            return setSelection(0, text.length());
        } else if (id == android.R.id.copy || id == android.R.id.cut) {
            if (start == end) return true;
            clipboard.copy(text.subSequence(start, end).toString());
            return id == android.R.id.copy || commitText("", 1);
        } else if (id == android.R.id.paste || id == android.R.id.pasteAsPlainText) {
            return commitText(clipboard.text(), 1);
        }
        return false;
    }

    @Override
    public boolean sendKeyEvent(KeyEvent event) {
        boolean isDelete = event.getKeyCode() == KeyEvent.KEYCODE_DEL;
        // In an empty field it is for the page.
        if (!isDelete || text.length() == 0) return view.dispatchKeyEvent(event);
        if (event.getAction() == KeyEvent.ACTION_DOWN) delete();
        return true;
    }

    /** What is selected, or the letter before the caret, with everything that belongs to it. */
    private void delete() {
        int start = Math.min(Selection.getSelectionStart(text), Selection.getSelectionEnd(text));
        int end = Math.max(Selection.getSelectionStart(text), Selection.getSelectionEnd(text));
        if (start == end) {
            java.text.BreakIterator letters = java.text.BreakIterator.getCharacterInstance();
            letters.setText(text.toString());
            start = Math.max(0, letters.preceding(end));
        }
        beginBatchEdit();
        removeComposingSpans(text);
        text.delete(start, end);
        endBatchEdit();
    }

    private boolean press(int code) {
        finishComposingText();
        view.dispatchKeyEvent(new KeyEvent(KeyEvent.ACTION_DOWN, code));
        view.dispatchKeyEvent(new KeyEvent(KeyEvent.ACTION_UP, code));
        return true;
    }
}
