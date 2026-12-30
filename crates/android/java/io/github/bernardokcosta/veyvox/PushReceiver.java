package io.github.bernardokcosta.veyvox;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;

/**
 * Hears of the app that delivers, see {@link Push}. Any app can say something here: what counts
 * has the token that only that one knows, and Rust reads only what the server sealed.
 */
public final class PushReceiver extends BroadcastReceiver {
    private static final String OURS = "org.unifiedpush.android.connector.";
    /** No server may send more. */
    private static final int MOST = 4096;
    /**
     * An app that sleeps hears of it by itself as soon as this wakes it. It knows best what is
     * worth a notification, so it goes first.
     */
    private static final long PRECEDENCE_MS = 1500;

    @Override
    public void onReceive(Context context, Intent intent) {
        String token = intent.getStringExtra(Push.TOKEN);
        String action = intent.getAction();
        if (token == null || action == null) return;
        switch (action) {
            case OURS + "NEW_ENDPOINT":
                String address = intent.getStringExtra("endpoint");
                if (address != null && Shell.isRunning()) {
                    Shell.tell("pushAddress", "token", token, "address", address);
                }
                break;
            case OURS + "REGISTRATION_FAILED":
            case OURS + "UNREGISTERED":
                // An app that is closed asks again when it is opened.
                if (Shell.isRunning()) Shell.tell("pushOver", "token", token);
                break;
            case OURS + "MESSAGE":
                byte[] sealed = intent.getByteArrayExtra("bytesMessage");
                if (sealed != null && sealed.length <= MOST) read(context, token, sealed);
                break;
            default:
                return;
        }
        Shell.prepare(context);
        String id = intent.getStringExtra(Push.ID);
        String through = Shell.deliverer();
        if (id != null && through != null) Push.thank(context, through, token, id);
    }

    private void read(Context context, String token, byte[] sealed) {
        Shell.prepare(context);
        PendingResult pending = goAsync();
        new Thread(() -> {
            try {
                if (Shell.isRunning()) Thread.sleep(PRECEDENCE_MS);
                if (!Shell.isSeen()) Shell.receive(token, sealed);
            } catch (InterruptedException error) {
                Thread.currentThread().interrupt();
            } finally {
                pending.finish();
            }
        }, "push").start();
    }
}
