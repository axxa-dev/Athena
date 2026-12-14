package ro.athena;

import android.app.ActivityManager;
import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.SharedPreferences;
import android.os.IBinder;
import android.os.PowerManager;
import android.provider.Settings;

// Holds the process while the host is on and the person asked to keep it running, with the notification the system requires
// of a foreground service. The host is on whenever Athena runs: Rust starts it with the window, and when the system brings this
// service back with no window (it is sticky), the service asks Rust to start the host again, unless the person turned it off.
// Its Turn off button is the emergency switch: Rust stops the host and keeps it off, and the service goes. While it runs it
// also tells Rust when the screen goes off or on, which the paired devices see as sleeping or awake.
public class HostService extends Service {
    public static final String ACTION_STOP = "ro.athena.STOP_HOST";
    /** Bring the host back in a process that has no window: handled as a start the system makes by itself (see bringBack). */
    private static final String ACTION_RESUME = "ro.athena.RESUME_HOST";
    /** How the system treats Athena without its window, as Android's three choices under App info, Battery (see batteryUse). */
    static final int UNRESTRICTED = 0, OPTIMISED = 1, RESTRICTED = 2;
    /** Where this service notes that it holds a running host, with the count of the phone's starts at that moment. */
    private static final String HELD = "host";
    private static final String HELD_IN_START = "held_in_start";
    private static final String CHANNEL = "host";
    private static final int NOTIFICATION = 1;
    private int latestStart;
    private AdbDiscovery.Search discovery;
    // Main thread only. Nothing is stored in the notification intent or survives stopping the host.
    private static AdbDiscovery.Found address;

    static AdbDiscovery.Found currentAddress() {
        return address;
    }

    static {
        System.loadLibrary("athena_android");
    }

    /** Implemented in Rust (java.rs): switch the host off and keep it off, in the process this service holds. */
    static native void stopHost(String filesDirectory);

    /**
     * Implemented in Rust (java.rs): switch the host on again with no window, unless the person turned it off or chose not to
     * keep it running. True when the host is on.
     */
    static native boolean resume(String filesDirectory);

    /**
     * Implemented in Rust (java.rs): stop a host that nothing holds. It is not turned off: the window, or the next start, brings
     * it back.
     */
    static native void releaseHost(String filesDirectory);

    /**
     * Implemented in Rust (java.rs): the phone sleeps (its screen is off) or woke. True when discovery on this network may
     * rest until it wakes.
     */
    static native boolean asleepChanged(String filesDirectory, boolean asleep);

    /**
     * The phone sleeps while its screen is off. Doze is not read on purpose, as in Peersus: it comes only after the screen has
     * been off for a while, and by then the system may have cut the network, so nothing could be said. The word leaves when the
     * screen goes dark, while the connection still works.
     */
    private final BroadcastReceiver sleepWatch = new BroadcastReceiver() {
        @Override
        public void onReceive(Context context, Intent intent) {
            reportSleep();
        }
    };

    /** Start or update the service for a host that is on. */
    public static void start(Context context) {
        context.startForegroundService(new Intent(context, HostService.class));
    }

    /** Take the service and its notification away: the host is off, or its person no longer keeps it running. */
    public static void stop(Context context) {
        noteHeld(context, false);
        context.stopService(new Intent(context, HostService.class));
    }

    /**
     * Give a host that Rust has just switched on, in a process without a window, the service that holds it. When the system
     * refuses the service (a start from the background it does not allow), the host is stopped rather than left running with
     * nothing to hold it, which the system would freeze or end at its pleasure. It is not turned off: that is the person's
     * word alone, and a host turned off here would stay off when they open Athena.
     */
    static void hold(Context context) {
        try {
            start(context);
        } catch (RuntimeException refused) {
            releaseHost(context.getFilesDir().getAbsolutePath());
        }
    }

    /**
     * How the system treats Athena when its window is not there: unrestricted, optimised or restricted, the three choices of
     * App info, Battery. A restricted app gets no foreground service at all. An optimised one keeps its service, but the phone
     * maker's battery manager may end it while the phone is idle (seen on ASUS: "disallowed in Doze"). Only an unrestricted one
     * is left alone, and may start its service again from the background.
     */
    static int batteryUse(Context context) {
        ActivityManager activity = context.getSystemService(ActivityManager.class);
        if (activity != null && activity.isBackgroundRestricted()) return RESTRICTED;
        PowerManager power = context.getSystemService(PowerManager.class);
        return power != null && power.isIgnoringBatteryOptimizations(context.getPackageName()) ? UNRESTRICTED : OPTIMISED;
    }

    /** How many times the phone has started; -1 when the system does not say. */
    private static int starts(Context context) {
        return Settings.Global.getInt(context.getContentResolver(), Settings.Global.BOOT_COUNT, -1);
    }

    private static void noteHeld(Context context, boolean held) {
        SharedPreferences.Editor note = context.getSharedPreferences(HELD, MODE_PRIVATE).edit();
        if (held) note.putInt(HELD_IN_START, starts(context));
        else note.remove(HELD_IN_START);
        note.apply();
    }

    /**
     * The process has started without the window (for a provider, usually the privileged process finding this app) after
     * something ended it while this service held a running host: the system, or the phone maker's battery manager, which ends a
     * foreground service too. The system brings a service back by itself only sometimes. This asks for it wherever the system
     * allows a start from the background, which is for an app whose battery use is unrestricted; refused, the host comes back
     * with the window. Rust still decides whether the host is to run (resume).
     *
     * A phone that has started again since is not this case: whether the host starts with the phone is the person's choice
     * (BootReceiver).
     */
    static void bringBack(Context context) {
        Context app = context.getApplicationContext();
        int starts = starts(app);
        if (starts < 0 || app.getSharedPreferences(HELD, MODE_PRIVATE).getInt(HELD_IN_START, -1) != starts) return;
        try {
            app.startForegroundService(new Intent(app, HostService.class).setAction(ACTION_RESUME));
        } catch (RuntimeException refused) {
            // Not allowed from the background.
        }
    }

    private void reportSleep() {
        PowerManager power = getSystemService(PowerManager.class);
        if (power != null) {
            // Asleep and reached beyond this network: multicast is let go, so that the network's chatter does not wake the
            // phone. Awake, or found by nothing but this network: held.
            if (asleepChanged(getFilesDir().getAbsolutePath(), !power.isInteractive())) {
                Multicast.rest();
            } else {
                Multicast.hold(this);
            }
        }
    }

    @Override
    public void onCreate() {
        super.onCreate();
        // Registered here and not in the manifest: the system delivers the screen broadcasts only to a receiver made at run
        // time.
        IntentFilter filter = new IntentFilter(Intent.ACTION_SCREEN_OFF);
        filter.addAction(Intent.ACTION_SCREEN_ON);
        registerReceiver(sleepWatch, filter);
        // A service that starts with the screen already off is asleep from the first moment.
        reportSleep();
    }

    @Override
    public void onDestroy() {
        latestStart = 0;
        stopDiscovery();
        if (getApplication() instanceof WirelessPolicy policy) policy.hostActive(false);
        unregisterReceiver(sleepWatch);
        // Without the service nothing follows the screen: the host, if it still runs with the window, reads as awake.
        asleepChanged(getFilesDir().getAbsolutePath(), false);
        super.onDestroy();
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int startId) {
        latestStart = startId;
        // The host announces itself on the network while it runs (see Multicast).
        Multicast.hold(this);
        if (intent != null && ACTION_STOP.equals(intent.getAction())) {
            latestStart = 0;
            noteHeld(this, false);
            stopDiscovery();
            if (getApplication() instanceof WirelessPolicy policy) policy.hostActive(false);
            try {
                stopHost(getFilesDir().getAbsolutePath());
            } finally {
                stopForeground(STOP_FOREGROUND_REMOVE);
                stopSelf();
            }
            return START_NOT_STICKY;
        }
        // The deadline to become a foreground service is met first, before anything else is done. A sticky service the system
        // brings back while the person is in another app may be refused that: an exception here would end the whole process,
        // so the service goes instead, and opening Athena starts the host again.
        try {
            // Use the type declared in the manifest, not an API 34 constant on older devices.
            startForeground(NOTIFICATION, notification());
        } catch (RuntimeException refused) {
            stopSelf();
            return START_NOT_STICKY;
        }
        // A restricted app is refused in silence: the service is not in the foreground, the system stops it within a minute and
        // freezes the process. Nothing holds the host then, so none is brought back here; it runs with the window.
        if (batteryUse(this) == RESTRICTED) {
            stopSelf();
            return START_NOT_STICKY;
        }
        if (intent == null || ACTION_RESUME.equals(intent.getAction())) {
            // Brought back by the system after it killed the process: the host is started again here, off the main thread,
            // and the service goes when it is not to run.
            new Thread(() -> {
                boolean running = resume(getFilesDir().getAbsolutePath());
                getMainExecutor().execute(() -> {
                    if (latestStart != startId) return;
                    if (running) hostReady();
                    else {
                        stopForeground(STOP_FOREGROUND_REMOVE);
                        stopSelf();
                    }
                });
            }, "athena-host-resume").start();
        } else {
            hostReady();
        }
        return START_STICKY;
    }

    private void hostReady() {
        noteHeld(this, true);
        if (getApplication() instanceof WirelessPolicy policy) policy.hostActive(true);
        if (discovery == null) {
            discovery = AdbDiscovery.watch(this, found -> getMainExecutor().execute(() -> {
                if (discovery == null || discovery.found.get() != found) return;
                address = found;
                getSystemService(NotificationManager.class).notify(NOTIFICATION, notification());
            }));
        }
    }

    private void stopDiscovery() {
        if (discovery != null) discovery.close();
        discovery = null;
        address = null;
    }

    private Notification notification() {
        NotificationManager manager = getSystemService(NotificationManager.class);
        manager.createNotificationChannel(new NotificationChannel(CHANNEL, "Host", NotificationManager.IMPORTANCE_LOW));
        PendingIntent open = PendingIntent.getActivity(this, 0,
                new Intent(this, MainActivity.class).setFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
                PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
        PendingIntent stop = PendingIntent.getService(this, 1,
                new Intent(this, HostService.class).setAction(ACTION_STOP),
                PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
        Notification.Builder builder = new Notification.Builder(this, CHANNEL)
                .setSmallIcon(R.drawable.ic_notification)
                .setOnlyAlertOnce(true)
                .setContentTitle("Athena host is on")
                .setContentText(address == null ? "Waiting for Wireless debugging" : "ADB · " + address.endpoint())
                .setContentIntent(open)
                .setOngoing(true);
        if (address != null) {
            PendingIntent copy = PendingIntent.getActivity(this, 2,
                    new Intent(this, CopyAddressActivity.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
                    PendingIntent.FLAG_IMMUTABLE);
            Notification.Action.Builder action = new Notification.Action.Builder(null, "Copy IP:port", copy);
            if (android.os.Build.VERSION.SDK_INT >= 31) action.setAuthenticationRequired(true);
            builder.addAction(action.build());
        }
        return builder
                .addAction(new Notification.Action.Builder(null, "Turn off", stop).build())
                .build();
    }

    @Override
    public IBinder onBind(Intent intent) {
        return null;
    }
}
