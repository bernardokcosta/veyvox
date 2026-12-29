package io.github.bernardokcosta.veyvox;

import android.content.Context;
import android.graphics.PixelFormat;
import android.os.Build;
import android.os.Bundle;
import android.view.InputDevice;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.SurfaceHolder;
import android.view.SurfaceView;
import android.view.accessibility.AccessibilityManager;
import android.view.accessibility.AccessibilityManager.AccessibilityStateChangeListener;
import android.view.accessibility.AccessibilityNodeInfo;
import android.view.accessibility.AccessibilityNodeProvider;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.InputMethodManager;

import org.json.JSONObject;

/** What Rust draws on. Fingers, keys and what somebody writes go to Rust as they come. */
final class Page extends SurfaceView implements SurfaceHolder.Callback {
    /** As `entry.rs` numbers them. The last is a finger that was down before. */
    private static final int DOWN = 0;
    private static final int MOVE = 1;
    private static final int UP = 2;
    private static final int CANCEL = 3;
    private static final int FIRST = 4;
    private static final int AGAIN = 5;
    private static final int NO_BUTTON = 3;

    private final Touches touches;
    private final Pages pages;
    private Typing typing;
    private boolean isShown;
    private final AccessibilityManager listeners;
    private final AccessibilityStateChangeListener whenListening = isAnybody -> {
        if (isAnybody) frame();
        else Shell.spokenOver();
    };
    private final AccessibilityNodeProvider spoken = new AccessibilityNodeProvider() {
        @Override
        public AccessibilityNodeInfo createAccessibilityNodeInfo(int number) {
            return Shell.spoken(Page.this, number);
        }

        @Override
        public AccessibilityNodeInfo findFocus(int kind) {
            return Shell.spokenFocus(Page.this, kind);
        }

        @Override
        public boolean performAction(int number, int action, Bundle more) {
            return Shell.spokenAct(Page.this, number, action, more);
        }
    };

    Page(Context context, Pages pages) {
        super(context);
        this.pages = pages;
        listeners = context.getSystemService(AccessibilityManager.class);
        touches = new Touches(this, pages, new Touches.Ours() {
            @Override
            public void begin(MotionEvent start) {
                finger(start, 0, AGAIN);
            }

            @Override
            public void goOn(MotionEvent event) {
                fingers(event);
            }
        });
        // Pages of others are seen through it.
        setZOrderOnTop(true);
        setFocusable(true);
        setFocusableInTouchMode(true);
        setDefaultFocusHighlightEnabled(false);
        getHolder().setFormat(PixelFormat.TRANSLUCENT);
        getHolder().addCallback(this);
    }

    @Override
    public void surfaceCreated(SurfaceHolder holder) {}

    @Override
    public void surfaceChanged(SurfaceHolder holder, int format, int width, int height) {
        if (isShown) {
            Shell.resized(width, height);
        } else {
            isShown = true;
            Shell.shown(holder.getSurface(), width, height);
        }
    }

    @Override
    public void surfaceDestroyed(SurfaceHolder holder) {
        if (!isShown) return;
        isShown = false;
        // Android takes the canvas away as soon as this comes back.
        Shell.hidden();
    }

    @Override
    public boolean onTouchEvent(MotionEvent event) {
        if (isMouse(event)) {
            if (event.getActionMasked() == MotionEvent.ACTION_MOVE) mouse(event, MOVE, NO_BUTTON);
        } else if (!touches.takes(event)) {
            fingers(event);
        }
        return true;
    }

    /** While a page of others is seen a mouse is a finger too, or it could not press there. */
    private boolean isMouse(MotionEvent event) {
        return event.getToolType(event.getActionIndex()) == MotionEvent.TOOL_TYPE_MOUSE
            && !pages.isAnyShown();
    }

    /** Android draws the frame around what is read below this surface, so the page does it. */
    private void frame() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) return;
        Shell.spokenFrame(
                listeners.getAccessibilityFocusColor(),
                listeners.getAccessibilityFocusStrokeWidth());
    }

    @Override
    public AccessibilityNodeProvider getAccessibilityNodeProvider() {
        return spoken;
    }

    @Override
    protected boolean dispatchHoverEvent(MotionEvent event) {
        // Only then a finger looks for something. Else it is a mouse.
        if (!listeners.isTouchExplorationEnabled()) return super.dispatchHoverEvent(event);
        return Shell.spokenHover(this, event.getActionMasked(), event.getX(), event.getY());
    }

    @Override
    protected void onAttachedToWindow() {
        super.onAttachedToWindow();
        listeners.addAccessibilityStateChangeListener(whenListening);
        frame();
    }

    @Override
    protected void onDetachedFromWindow() {
        listeners.removeAccessibilityStateChangeListener(whenListening);
        super.onDetachedFromWindow();
    }

    /** Rust says for whom the fingers are, see {@link Touches#give}. */
    void give(int gesture, Integer to) {
        touches.give(gesture, to);
    }

    private void fingers(MotionEvent event) {
        switch (event.getActionMasked()) {
            case MotionEvent.ACTION_DOWN:
                finger(event, 0, FIRST);
                break;
            case MotionEvent.ACTION_POINTER_DOWN:
                finger(event, event.getActionIndex(), DOWN);
                break;
            case MotionEvent.ACTION_UP:
            case MotionEvent.ACTION_POINTER_UP:
                finger(event, event.getActionIndex(), UP);
                break;
            case MotionEvent.ACTION_MOVE:
                for (int index = 0; index < event.getPointerCount(); index++) {
                    finger(event, index, MOVE);
                }
                break;
            case MotionEvent.ACTION_CANCEL:
                for (int index = 0; index < event.getPointerCount(); index++) {
                    finger(event, index, CANCEL);
                }
                break;
            default:
        }
    }

    @Override
    public boolean onGenericMotionEvent(MotionEvent event) {
        if (!event.isFromSource(InputDevice.SOURCE_CLASS_POINTER)) {
            return super.onGenericMotionEvent(event);
        }
        switch (event.getActionMasked()) {
            case MotionEvent.ACTION_HOVER_MOVE:
                mouse(event, MOVE, NO_BUTTON);
                return true;
            case MotionEvent.ACTION_BUTTON_PRESS:
                if (isMouse(event)) mouse(event, DOWN, button(event));
                return true;
            case MotionEvent.ACTION_BUTTON_RELEASE:
                if (isMouse(event)) mouse(event, UP, button(event));
                return true;
            case MotionEvent.ACTION_SCROLL:
                Shell.wheel(event.getX(), event.getY(),
                    -event.getAxisValue(MotionEvent.AXIS_HSCROLL),
                    event.getAxisValue(MotionEvent.AXIS_VSCROLL));
                return true;
            default:
                return super.onGenericMotionEvent(event);
        }
    }

    private static int button(MotionEvent event) {
        return event.getActionButton() == MotionEvent.BUTTON_SECONDARY ? 2 : 1;
    }

    private static void finger(MotionEvent event, int index, int gesture) {
        Shell.finger(gesture, event.getPointerId(index), 0, event.getX(index), event.getY(index),
            event.getPressure(index));
    }

    private static void mouse(MotionEvent event, int gesture, int button) {
        Shell.finger(gesture, 0, button, event.getX(), event.getY(), event.getPressure());
    }

    @Override
    public boolean onKeyDown(int code, KeyEvent event) {
        return key(code, event) || super.onKeyDown(code, event);
    }

    @Override
    public boolean onKeyUp(int code, KeyEvent event) {
        return key(code, event) || super.onKeyUp(code, event);
    }

    /** Whether it is for the page: the keys of the phone itself are not. */
    private static boolean key(int code, KeyEvent event) {
        if (code == KeyEvent.KEYCODE_BACK || event.isSystem()) return false;
        Shell.key(event.getAction() == KeyEvent.ACTION_DOWN, code, event.getUnicodeChar(),
            event.getMetaState(), event.getRepeatCount() > 0);
        return true;
    }

    /** Rust says what somebody writes in, or that they do not write any more. */
    void write(JSONObject field) {
        InputMethodManager keyboard = getContext().getSystemService(InputMethodManager.class);
        boolean isNew = typing == null;
        if (field == null) {
            typing = null;
            keyboard.restartInput(this);
            keyboard.hideSoftInputFromWindow(getWindowToken(), 0);
            return;
        }
        if (typing != null && typing.goesOn(field)) return;
        typing = new Typing(this, keyboard, field);
        keyboard.restartInput(this);
        if (isNew) showKeyboard();
    }

    boolean isWriting() {
        return typing != null;
    }

    void showKeyboard() {
        if (typing == null) return;
        requestFocus();
        getContext().getSystemService(InputMethodManager.class).showSoftInput(this, 0);
    }

    @Override
    public boolean onCheckIsTextEditor() {
        return typing != null;
    }

    @Override
    public InputConnection onCreateInputConnection(EditorInfo about) {
        if (typing != null) typing.describe(about);
        return typing;
    }
}
