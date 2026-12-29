package io.github.bernardokcosta.veyvox;

import android.app.Activity;
import android.app.KeyguardManager;
import android.app.PendingIntent;
import android.os.Build;
import android.os.Bundle;
import android.util.Log;
import android.view.WindowManager;
import android.widget.Button;
import android.widget.TextView;

import java.lang.ref.WeakReference;

/** Somebody calls while the phone is locked. It shows who, and nothing else of the app. */
public final class RingActivity extends Activity {
    static final String NAME = "name";
    static final String TEXT = "text";
    static final String TAG = "tag";
    static final String ACCEPT = "accept";
    static final String DECLINE = "decline";

    private static WeakReference<RingActivity> open = new WeakReference<>(null);

    /** The call with this tag is over, or was answered elsewhere. */
    static void end(String tag) {
        Shell.onMain(() -> {
            RingActivity now = open.get();
            if (now != null && tag.equals(now.getIntent().getStringExtra(TAG))) now.finish();
        });
    }

    @Override
    @SuppressWarnings("deprecation") // the replacements need Android 13
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        open = new WeakReference<>(this);
        setShowWhenLocked(true);
        setTurnScreenOn(true);
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        setContentView(R.layout.ring);
        this.<TextView>findViewById(R.id.name).setText(getIntent().getStringExtra(NAME));
        this.<TextView>findViewById(R.id.text).setText(getIntent().getStringExtra(TEXT));
        Labels labels = new Labels(this);
        button(R.id.accept, labels.get("accept", R.string.call_accept), ACCEPT);
        button(R.id.decline, labels.get("decline", R.string.call_decline), DECLINE);
    }

    @SuppressWarnings("deprecation")
    private void button(int id, String label, String does) {
        Button button = findViewById(id);
        button.setText(label);
        PendingIntent intent = getIntent().getParcelableExtra(does);
        button.setOnClickListener(view -> {
            if (!ACCEPT.equals(does)) {
                send(intent);
                return;
            }
            // The app itself is only for whoever can unlock the phone.
            getSystemService(KeyguardManager.class).requestDismissKeyguard(this,
                new KeyguardManager.KeyguardDismissCallback() {
                    @Override
                    public void onDismissSucceeded() {
                        send(intent);
                    }

                    @Override
                    public void onDismissError() {
                        send(intent); // it was not locked
                    }
                });
        });
    }

    @SuppressWarnings("deprecation") // the replacement needs Android 16
    private void send(PendingIntent intent) {
        try {
            if (Build.VERSION.SDK_INT >= 34) {
                android.app.ActivityOptions options = android.app.ActivityOptions.makeBasic()
                    .setPendingIntentBackgroundActivityStartMode(
                        android.app.ActivityOptions.MODE_BACKGROUND_ACTIVITY_START_ALLOWED);
                intent.send(this, 0, null, null, null, null, options.toBundle());
            } else {
                intent.send();
            }
        } catch (PendingIntent.CanceledException error) {
            Log.w(Shell.TAG, "the call is over", error);
        }
        finish();
    }
}
