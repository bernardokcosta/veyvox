package io.github.bernardokcosta.veyvox;

import android.app.Activity;
import android.content.Intent;
import android.os.Bundle;

/**
 * What other apps send with their "share" arrives here. Android opens it on top of the other
 * app; the page is in a window of its own, of which there is only one, and that comes to the
 * front instead.
 */
public final class HandedActivity extends Activity {
    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        Intent intent = getIntent();
        boolean isNew = (intent.getFlags() & Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY) == 0;
        if (isNew) handOver(intent);
        finish();
    }

    private void handOver(Intent intent) {
        // The other app lets this one read its files for as long as a window has the intent.
        Intent opens = new Intent(this, VeyvoxActivity.class)
            .setAction(intent.getAction())
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_CLEAR_TOP
                | Intent.FLAG_ACTIVITY_SINGLE_TOP | Intent.FLAG_GRANT_READ_URI_PERMISSION);
        opens.setClipData(intent.getClipData());
        opens.putExtra(Intent.EXTRA_TEXT, intent.getCharSequenceExtra(Intent.EXTRA_TEXT));
        startActivity(opens);
    }
}
