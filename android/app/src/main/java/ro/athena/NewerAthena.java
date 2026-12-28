package ro.athena;

import android.app.PendingIntent;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageInstaller;
import android.os.Build;
import java.io.File;
import java.io.FileInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;

/**
 * Gives Android a newer Athena, which was fetched and compared with what was published (athena-app, updates.rs). Android looks
 * by itself whether the same key signed it, and asks its person.
 */
public final class NewerAthena extends BroadcastReceiver {
    static {
        System.loadLibrary("athena_android");
    }

    /** Implemented in Rust (java.rs): it was not installed. {@code problem} is null when its person did not want it now. */
    private static native void refused(String problem);

    static void give(Context context, File file) throws IOException {
        PackageInstaller installer = context.getPackageManager().getPackageInstaller();
        PackageInstaller.SessionParams about =
                new PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL);
        about.setAppPackageName(context.getPackageName());
        about.setSize(file.length());
        if (Build.VERSION.SDK_INT >= 31) {
            // Who installed it once this way is not asked again: Android decides.
            about.setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_NOT_REQUIRED);
        }
        int id = installer.createSession(about);
        try (PackageInstaller.Session session = installer.openSession(id)) {
            try (InputStream from = new FileInputStream(file);
                    OutputStream to = session.openWrite("athena.apk", 0, file.length())) {
                byte[] part = new byte[1 << 16];
                for (int length; (length = from.read(part)) > 0;) {
                    to.write(part, 0, length);
                }
                session.fsync(to);
            }
            // Android writes its answer into it.
            int flags = PendingIntent.FLAG_UPDATE_CURRENT
                    | (Build.VERSION.SDK_INT >= 31 ? PendingIntent.FLAG_MUTABLE : 0);
            Intent answer = new Intent(context, NewerAthena.class);
            session.commit(PendingIntent.getBroadcast(context, id, answer, flags).getIntentSender());
        } catch (IOException | RuntimeException e) {
            installer.abandonSession(id);
            throw e;
        }
    }

    @Override
    public void onReceive(Context context, Intent answer) {
        int status = answer.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE);
        if (status == PackageInstaller.STATUS_PENDING_USER_ACTION) {
            Intent ask = answer.getParcelableExtra(Intent.EXTRA_INTENT);
            try {
                context.startActivity(ask.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
            } catch (RuntimeException e) {
                refused("");
            }
        } else if (status == PackageInstaller.STATUS_FAILURE_ABORTED) {
            refused(null);
        } else if (status != PackageInstaller.STATUS_SUCCESS) {
            String why = answer.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE);
            refused(why == null ? "" : why);
        }
    }
}
