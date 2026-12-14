package ro.athena;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;

// For trying Athena on a phone from a shell, and only in the debug build (this file is in the debug source set; a release build
// has neither the receiver nor its manifest entry):
//   am broadcast -a ro.athena.TEST_GRANT -n ro.athena/.DebugReceiver --es package <name> --el seconds <n>
// allows that app, as the Allow button does, for that many seconds, so that what happens when a grant runs out can be watched in
// seconds instead of an hour. The manifest requires INTERACT_ACROSS_USERS_FULL of the sender, which the shell has and an
// ordinary app does not, so no app can allow itself this way.
public class DebugReceiver extends BroadcastReceiver {
    public static final String TEST_GRANT = "ro.athena.TEST_GRANT";

    @Override
    public void onReceive(Context context, Intent intent) {
        if (!TEST_GRANT.equals(intent.getAction())) {
            return;
        }
        String name = intent.getStringExtra("package");
        long seconds = intent.getLongExtra("seconds", 0);
        if (name == null || seconds <= 0) {
            return;
        }
        try {
            int uid = context.getPackageManager().getPackageUid(name, 0);
            Callers.Caller caller = Callers.of(context, uid);
            if (caller != null) {
                DebugNative.testGrant(caller.user, caller.packageName, caller.certificate,
                        context.getFilesDir().getAbsolutePath(), seconds);
            }
        } catch (PackageManager.NameNotFoundException | RuntimeException e) {
            // Nothing to allow.
        }
    }
}
