package ro.athena;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;

/** An answer pressed in the notification of an app's request, when the panel could not be drawn; see {@link PermissionPanel}. */
public final class PanelReceiver extends BroadcastReceiver {
    @Override
    public void onReceive(Context context, Intent intent) {
        if (RivalNotice.ACTION_STOP.equals(intent.getAction())) {
            PendingResult result = goAsync();
            Context app = context.getApplicationContext();
            new Thread(() -> {
                RivalNotice.stopAll(app);
                result.finish();
            }, "athena-stop-rivals").start();
            return;
        }
        if (!PermissionPanel.ACTION_ANSWER.equals(intent.getAction())) {
            return;
        }
        String key = intent.getStringExtra("key");
        int how = intent.getIntExtra("how", -1);
        if (key != null && how >= 0 && how <= 2) {
            PermissionPanel.answered(context.getApplicationContext(), key, how);
        }
    }
}
