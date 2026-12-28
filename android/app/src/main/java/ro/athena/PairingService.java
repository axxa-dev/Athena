package ro.athena;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.RemoteInput;
import android.app.Service;
import android.content.Context;
import android.content.Intent;
import android.os.Bundle;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;

// Pairing with the phone's own ADB, the way Shizuku does it: the person opens Wireless debugging and taps "Pair device with
// pairing code"; the dialog shows six digits and announces a port on the local network while it is open. Leaving Settings to
// type the code here would close the dialog, so the code is typed into this service's notification instead. The service looks
// for the announcement, asks for the code once it is found, pairs, and says how it went. Cancel, a success or five minutes end
// it, and nothing it started speaks after that.
public class PairingService extends Service {
    static final String START = "ro.athena.PAIRING_START";
    static final String CODE = "ro.athena.PAIRING_CODE";
    private static final String STOP = "ro.athena.PAIRING_STOP";
    private static final String CHANNEL = "pairing";
    private static final String QUIET_CHANNEL = "pairing-progress";
    private static final String KEY_CODE = "code";
    private static final int ID = 2;
    private static final long LIFETIME_MS = 5 * 60_000;

    private volatile AdbDiscovery.Found found;
    private volatile Thread searcher;
    private volatile boolean ended;
    private final Handler timer = new Handler(Looper.getMainLooper());

    /** Opens the pairing flow: the service and its notification. */
    static void begin(Context context) {
        context.startForegroundService(new Intent(context, PairingService.class).setAction(START));
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int startId) {
        String action = intent == null ? null : intent.getAction();
        channel();
        if (STOP.equals(action)) {
            ended = true;
            stopForeground(STOP_FOREGROUND_REMOVE);
            stopSelf();
            return START_NOT_STICKY;
        }
        if (CODE.equals(action)) {
            Bundle reply = RemoteInput.getResultsFromIntent(intent);
            CharSequence code = reply == null ? null : reply.getCharSequence(KEY_CODE);
            pairWith(code == null ? "" : code.toString());
            return START_NOT_STICKY;
        }
        ended = false;
        found = null;
        startForeground(ID, searching());
        // The whole flow, found or not, ends after five minutes: a code nobody types does not keep a service running.
        timer.removeCallbacksAndMessages(null);
        timer.postDelayed(() -> {
            if (!ended) {
                show(done(Words.of(this, "Pairing timed out. Start it again from Athena when the pairing dialog is open."), false));
                finish();
            }
        }, LIFETIME_MS);
        search();
        return START_NOT_STICKY;
    }

    private void search() {
        if (searcher != null && searcher.isAlive()) {
            return;
        }
        searcher = new Thread(() -> {
            long end = System.currentTimeMillis() + LIFETIME_MS;
            while (!ended && found == null && System.currentTimeMillis() < end) {
                found = AdbDiscovery.find(this, AdbDiscovery.PAIRING, Math.max(1, end - System.currentTimeMillis()));
                if (Thread.currentThread().isInterrupted()) {
                    return;
                }
            }
            if (ended) {
                return;
            }
            if (found == null) {
                show(done(Words.of(this, "No pairing dialog was found. Open Wireless debugging → Pair device with pairing code, then try again."), false));
                finish();
            } else {
                show(askForCode(null));
            }
        }, "athena-pairing");
        searcher.start();
    }

    private void pairWith(String code) {
        if (ended) {
            return;
        }
        AdbDiscovery.Found where = found;
        if (where == null) {
            show(searching());
            search();
            return;
        }
        show(progress(Words.of(this, "Pairing…")));
        new Thread(() -> {
            boolean first = !Starter.paired(getFilesDir().getAbsolutePath());
            String error = Starter.pair(getFilesDir().getAbsolutePath(), where.host, where.port, code);
            if (ended) {
                return;
            }
            if (error == null) {
                ManagerLink.refresh(this);
                if (first) {
                    // The first pairing goes straight on to what it is for: the service starts, and Athena comes forward to
                    // show it starting (where the system lets it; otherwise the notification opens it).
                    Starter.startWireless(this);
                    show(done(Words.of(this, "Paired. Athena is starting its service: tap to watch."), true));
                    openAthena();
                } else {
                    show(done(Words.of(this, "Paired. Athena can now start its service from this phone: tap Start in Athena."), true));
                }
                finish();
            } else {
                // The dialog shows a new code after a failure; its port stays while it is open.
                show(askForCode(error));
            }
        }, "athena-pairing").start();
    }

    /** Ends the service, keeping its last notification on show. */
    private void finish() {
        ended = true;
        timer.removeCallbacksAndMessages(null);
        stopForeground(STOP_FOREGROUND_DETACH);
        stopSelf();
    }

    private PendingIntent athenaIntent() {
        return PendingIntent.getActivity(this, 3, new Intent(this, MainActivity.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
                PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
    }

    /** Athena's window in front, from this service: allowed by the system when Athena may draw over other apps. */
    private void openAthena() {
        if (!android.provider.Settings.canDrawOverlays(this)) {
            return;
        }
        try {
            startActivity(new Intent(this, MainActivity.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
        } catch (RuntimeException e) {
            // The notification still opens it.
        }
    }

    @Override
    public void onDestroy() {
        ended = true;
        timer.removeCallbacksAndMessages(null);
        Thread running = searcher;
        if (running != null) {
            running.interrupt();
        }
        super.onDestroy();
    }

    /** A loud channel for the moment a code is wanted, a quiet one for waiting and results. */
    private void channel() {
        NotificationManager manager = getSystemService(NotificationManager.class);
        manager.createNotificationChannel(
                new NotificationChannel(CHANNEL, Words.of(this, "Pairing code wanted"), NotificationManager.IMPORTANCE_HIGH));
        manager.createNotificationChannel(
                new NotificationChannel(QUIET_CHANNEL, Words.of(this, "Pairing progress"), NotificationManager.IMPORTANCE_LOW));
    }

    private void show(Notification notification) {
        if (!ended || (notification.flags & Notification.FLAG_ONGOING_EVENT) == 0) {
            getSystemService(NotificationManager.class).notify(ID, notification);
        }
    }

    /** What every notification of this service has; the quiet channel unless `channel` says otherwise. */
    private Notification.Builder base(String text) {
        return base(text, QUIET_CHANNEL);
    }

    private Notification.Builder base(String text, String channel) {
        return new Notification.Builder(this, channel)
                .setSmallIcon(R.drawable.ic_notification)
                .setContentTitle(Words.of(this, "Wireless debugging pairing"))
                .setContentText(text)
                .setStyle(new Notification.BigTextStyle().bigText(text))
                .setCategory(Notification.CATEGORY_STATUS)
                .setOnlyAlertOnce(true);
    }

    private PendingIntent stopIntent() {
        return PendingIntent.getService(this, 1, new Intent(this, PairingService.class).setAction(STOP),
                PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
    }

    private Notification searching() {
        return base(Words.of(this, "Open Settings → Developer options → Wireless debugging → Pair device with pairing code. Athena is looking for it."))
                .setOngoing(true)
                .addAction(new Notification.Action.Builder(null, Words.of(this, "Cancel"), stopIntent()).build())
                .build();
    }

    private Notification progress(String text) {
        return base(text).setOngoing(true).build();
    }

    private Notification askForCode(String problem) {
        RemoteInput input = new RemoteInput.Builder(KEY_CODE).setLabel(Words.of(this, "Six-digit pairing code")).build();
        // Mutable: the system writes the typed code into it.
        PendingIntent reply = PendingIntent.getService(this, 2, new Intent(this, PairingService.class).setAction(CODE),
                PendingIntent.FLAG_MUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
        String text = problem == null ? Words.of(this, "Found the pairing dialog. Tap Enter code and type the six digits it shows.")
                : problem;
        // On the loud channel and allowed to alert again: it must drop down over Settings, where the person is looking at the code.
        return base(text, CHANNEL)
                .setOnlyAlertOnce(false)
                .setOngoing(true)
                .addAction(new Notification.Action.Builder(null, Words.of(this, "Enter code"), reply).addRemoteInput(input).build())
                .addAction(new Notification.Action.Builder(null, Words.of(this, "Cancel"), stopIntent()).build())
                .build();
    }

    private Notification done(String text, boolean good) {
        return base(text, good ? CHANNEL : QUIET_CHANNEL).setOngoing(false).setAutoCancel(true)
                .setContentTitle(good ? Words.of(this, "Paired with this phone") : Words.of(this, "Wireless debugging pairing"))
                .setContentIntent(athenaIntent())
                .build();
    }

    @Override
    public IBinder onBind(Intent intent) {
        return null;
    }
}
