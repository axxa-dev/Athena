package ro.athena;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;

import java.util.ArrayList;
import java.util.List;

/**
 * Another app's privileged service running beside Athena's (Shizuku, Stellar or any other). Each hands apps its Binder and an
 * app keeps the first that reaches it, so some apps see the other service and never Athena. The person is told when Athena's
 * process reaches the app, and may stop it from the notification or from the service card; nothing is stopped without being
 * asked.
 */
final class RivalNotice {
    static final String ACTION_STOP = "ro.athena.STOP_RIVALS";
    private static final String CHANNEL = "rivals";
    private static final int ID = 7;
    /** The managers of those services, by the name the person knows them by. */
    static final String[][] MANAGERS = {
            {"Shizuku", "moe.shizuku.privileged.api"},
            {"Stellar", "roro.stellar.manager"},
    };

    private RivalNotice() {
    }

    /** The name the launcher shows for `packageName`, or the package itself when the system will not say. */
    static String label(Context context, String packageName) {
        try {
            PackageManager packages = context.getPackageManager();
            return packages.getApplicationLabel(packages.getApplicationInfo(packageName, 0)).toString();
        } catch (PackageManager.NameNotFoundException | RuntimeException e) {
            return packageName;
        }
    }

    /** The managers installed on this phone, by name. */
    static List<String> installed(Context context) {
        List<String> names = new ArrayList<>();
        PackageManager packages = context.getPackageManager();
        for (String[] manager : MANAGERS) {
            try {
                packages.getPackageInfo(manager[1], 0);
                names.add(manager[0]);
            } catch (PackageManager.NameNotFoundException e) {
                // Not installed.
            }
        }
        return names;
    }

    /** Looks once, off the caller's thread, and tells the person when another service runs. */
    static void check(Context context) {
        Context app = context.getApplicationContext();
        new Thread(() -> {
            String rivals = ManagerLink.rivals();
            NotificationManager manager = app.getSystemService(NotificationManager.class);
            if (rivals == null || rivals.trim().isEmpty()) {
                manager.cancel(ID);
                return;
            }
            List<String> names = new ArrayList<>();
            for (String line : rivals.trim().split("\n")) {
                String[] parts = line.trim().split(" ");
                if (parts.length != 2) {
                    continue;
                }
                String name = label(app, parts[1]);
                if (!names.contains(name)) {
                    names.add(name);
                }
            }
            String who = names.get(0);
            for (String name : names.subList(1, names.size())) {
                who = Words.of(app, "{names} and {name}", "names", who, "name", name);
            }
            manager.createNotificationChannel(new NotificationChannel(CHANNEL, Words.of(app, "Other services"),
                    NotificationManager.IMPORTANCE_HIGH));
            PendingIntent open = PendingIntent.getActivity(app, 0,
                    new Intent(app, MainActivity.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK), PendingIntent.FLAG_IMMUTABLE);
            PendingIntent stop = PendingIntent.getBroadcast(app, 1,
                    new Intent(ACTION_STOP).setClass(app, PanelReceiver.class), PendingIntent.FLAG_IMMUTABLE);
            Notification notification = new Notification.Builder(app, CHANNEL)
                    .setSmallIcon(R.drawable.ic_notification)
                    .setContentTitle(Words.of(app, "{names}'s service is running too", "names", who))
                    .setContentText(Words.of(app, "Apps take whichever service reaches them first, so some will not see Athena. Stop it while Athena runs."))
                    .setStyle(new Notification.BigTextStyle().bigText(Words.of(app,
                            "Apps take whichever service reaches them first, so some will not see Athena. Stop {names}'s service while Athena runs; you can start it again in {names} later.",
                            "names", who)))
                    .setOnlyAlertOnce(true)
                    .setContentIntent(open)
                    .addAction(new Notification.Action.Builder(null, Words.of(app, "Stop it"), stop).build())
                    .build();
            manager.notify(ID, notification);
        }, "athena-rivals").start();
    }

    /** The person asked: every rival running now is ended. How many were. The process checks each one again before ending it. */
    static int stopAll(Context context) {
        // What the window showed when Stop was pressed; asked of the process only when nothing was seen yet (the notification).
        String rivals = ManagerLink.rivalsSeen(context);
        if (rivals == null) {
            rivals = ManagerLink.rivals();
        }
        int stopped = 0;
        if (rivals != null) {
            for (String line : rivals.trim().split("\n")) {
                String[] parts = line.trim().split(" ");
                if (parts.length >= 2) {
                    try {
                        if (ManagerLink.stopRival(Integer.parseInt(parts[0]))) {
                            stopped++;
                        }
                    } catch (NumberFormatException e) {
                        // Not a line the process writes.
                    }
                }
            }
        }
        context.getSystemService(NotificationManager.class).cancel(ID);
        ManagerLink.forgetRivals(context);
        return stopped;
    }
}
