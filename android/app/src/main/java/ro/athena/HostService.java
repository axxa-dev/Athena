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
    /** On the notification of who asks to pair: the window it opens goes to them (see MainActivity). */
    static final String ACTION_ASKED = "ro.athena.WHO_ASKS";
    /** How the system treats Athena without its window, as Android's three choices under App info, Battery (see batteryUse). */
    static final int UNRESTRICTED = 0, OPTIMISED = 1, RESTRICTED = 2;
    /** Where this service notes that it holds a running host, with the count of the phone's starts at that moment. */
    private static final String HELD = "host";
    private static final String HELD_IN_START = "held_in_start";
    private static final String CHANNEL = "host", ASKING = "devices";
    private static final int NOTIFICATION = 1, REQUEST = 3;
    private static final HostLifecycle lifecycle = new HostLifecycle();
    private static HostService current;
    private int latestStart;
    private AdbDiscovery.Search discovery;
    // Main thread only. Nothing is stored in the notification intent or survives stopping the host.
    private static AdbDiscovery.Found address;
    // Some systems (an ASUS ROG phone) never announce wireless debugging on the network: the phone itself is asked when no
    // announcement came, and again each time wireless debugging is switched. Main thread only.
    private boolean addressLocal;
    private boolean lookingLocally;
    private android.database.ContentObserver adbSwitch;
    /** The host is up and its address is wanted; `discovery` is held only while the phone is awake (see restDiscovery). */
    private boolean ready;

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

    /** Implemented in Rust (java.rs): from now on it says, through tell, who asks to pair with this phone. */
    private static native void follow(String filesDirectory);

    /** Implemented in Rust (java.rs): the window came before the person, or went. What it shows is not said again. */
    private static native void inFront(boolean front);

    /** Implemented in Rust (java.rs): the person came by the notification of who asks to pair. */
    static native void pressed(String filesDirectory);

    /**
     * The phone sleeps while its screen is off. Doze is not read on purpose, as in Peersus: it comes only after the screen has
     * been off for a while, and by then the system may have cut the network, so nothing could be said. The word leaves when the
     * screen goes dark, while the connection still works.
     */
    private final BroadcastReceiver sleepWatch = new BroadcastReceiver() {
        @Override
        public void onReceive(Context context, Intent intent) {
            wakefulness.announced(Intent.ACTION_SCREEN_ON.equals(intent.getAction()));
            reportSleep();
        }
    };
    private final Wakefulness wakefulness = new Wakefulness();

    /** The window has the person's attention: the phone is awake, whatever was missed before. */
    static void windowFocused(Context context) {
        if (!screenLit(context)) return;
        if (current == null) Multicast.hold(context);
        else if (current.wakefulness.seen()) current.reportSleep();
    }

    /** The phone's own screen: a window can also be in front on a virtual one, while the phone sleeps. */
    private static boolean screenLit(Context context) {
        android.hardware.display.DisplayManager displays =
                context.getSystemService(android.hardware.display.DisplayManager.class);
        android.view.Display screen = displays == null ? null : displays.getDisplay(android.view.Display.DEFAULT_DISPLAY);
        return screen != null && screen.getState() == android.view.Display.STATE_ON;
    }

    static void resumed(Context context) {
        // A service object can survive the system withdrawing foreground status.
        // specialUse has a defined type on API 34+; older releases can report NONE.
        boolean demoted = current != null && android.os.Build.VERSION.SDK_INT >= 34
                && current.getForegroundServiceType() == android.content.pm.ServiceInfo.FOREGROUND_SERVICE_TYPE_NONE;
        apply(context, lifecycle.resumed(demoted));
        inFront(true);
    }

    static void paused() {
        lifecycle.paused();
        inFront(false);
    }

    static void request(Context context, boolean on) {
        if (!on) noteHeld(context, false);
        apply(context, lifecycle.request(on));
    }

    private static void apply(Context context, HostLifecycle.Action action) {
        if (action == HostLifecycle.Action.START) {
            launch(context, new Intent(context, HostService.class));
        } else if (action == HostLifecycle.Action.STOP) {
            context.stopService(new Intent(context, HostService.class));
        }
    }

    private static boolean launch(Context context, Intent intent) {
        try {
            context.startForegroundService(intent);
            return true;
        } catch (RuntimeException refused) {
            // Android can withdraw eligibility between onResume and the posted JNI call.
            lifecycle.startRefused();
            android.util.Log.w("athena", "Host service start refused: " + refused.getClass().getSimpleName());
            return false;
        }
    }

    /**
     * Give a host that Rust has just switched on, in a process without a window, the service that holds it. When the system
     * refuses the service (a start from the background it does not allow), the host is stopped rather than left running with
     * nothing to hold it, which the system would freeze or end at its pleasure. It is not turned off: that is the person's
     * word alone, and a host turned off here would stay off when they open Athena.
     */
    static void hold(Context context) {
        if (lifecycle.beginRestore() && !launch(context, new Intent(context, HostService.class))) {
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
        if (lifecycle.beginRestore()) {
            launch(app, new Intent(app, HostService.class).setAction(ACTION_RESUME));
        }
    }

    private void reportSleep() {
        // Asleep and reached beyond this network: multicast is let go, so that the network's chatter does not wake the phone.
        // Awake, or found by nothing but this network: held.
        boolean awake = wakefulness.awake();
        if (asleepChanged(getFilesDir().getAbsolutePath(), !awake)) {
            Multicast.rest();
        } else {
            Multicast.hold(this);
        }
        if (!ready) return;
        if (awake) watchListener();
        else restDiscovery();
    }

    @Override
    public void onCreate() {
        super.onCreate();
        current = this;
        // Registered here and not in the manifest: the system delivers the screen broadcasts only to a receiver made at run
        // time.
        IntentFilter filter = new IntentFilter(Intent.ACTION_SCREEN_OFF);
        filter.addAction(Intent.ACTION_SCREEN_ON);
        registerReceiver(sleepWatch, filter);
    }

    @Override
    public void onDestroy() {
        latestStart = 0;
        current = null;
        stopDiscovery();
        say(null, null);
        if (getApplication() instanceof WirelessPolicy policy) policy.hostActive(false);
        unregisterReceiver(sleepWatch);
        // Without the service nothing follows the screen: the host, if it still runs with the window, reads as awake.
        asleepChanged(getFilesDir().getAbsolutePath(), false);
        super.onDestroy();
        apply(getApplicationContext(), lifecycle.destroyed());
    }

    @Override
    public void onTimeout(int startId, int foregroundServiceType) {
        // Honour the system deadline. Never restart in a loop from onDestroy.
        finishService(true);
    }

    private void finishService(boolean waitForResume) {
        latestStart = 0;
        lifecycle.stopping(waitForResume);
        stopForeground(STOP_FOREGROUND_REMOVE);
        stopSelf();
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int startId) {
        latestStart = startId;
        if (intent != null && ACTION_STOP.equals(intent.getAction())) {
            lifecycle.request(false);
            noteHeld(this, false);
            stopDiscovery();
            if (getApplication() instanceof WirelessPolicy policy) policy.hostActive(false);
            try {
                stopHost(getFilesDir().getAbsolutePath());
            } finally {
                finishService(false);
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
            android.util.Log.w("athena", "Host foreground promotion refused: " + refused.getClass().getSimpleName());
            finishService(true);
            return START_NOT_STICKY;
        }
        // A restricted app is refused in silence: the service is not in the foreground, the system stops it within a minute and
        // freezes the process. Nothing holds the host then, so none is brought back here; it runs with the window.
        if (batteryUse(this) == RESTRICTED) {
            finishService(true);
            return START_NOT_STICKY;
        }
        if (!lifecycle.promoted()) {
            finishService(false);
            return START_NOT_STICKY;
        }
        // Do native and multicast work only after promotion. Do not reacquire
        // multicast unconditionally after reportSleep released it in Doze.
        PowerManager power = getSystemService(PowerManager.class);
        wakefulness.started(power == null || power.isInteractive() || lifecycle.visible() && screenLit(this));
        reportSleep();
        if (intent == null || ACTION_RESUME.equals(intent.getAction())) {
            // Brought back by the system after it killed the process: the host is started again here, off the main thread,
            // and the service goes when it is not to run.
            new Thread(() -> {
                boolean running = resume(getFilesDir().getAbsolutePath());
                getMainExecutor().execute(() -> {
                    if (latestStart != startId || !lifecycle.active()) return;
                    if (running) hostReady();
                    else finishService(false);
                });
            }, "athena-host-resume").start();
        } else {
            hostReady();
        }
        return START_STICKY;
    }

    private void hostReady() {
        noteHeld(this, true);
        follow(getFilesDir().getAbsolutePath());
        if (getApplication() instanceof WirelessPolicy policy) policy.hostActive(true);
        if (ready) return;
        ready = true;
        adbSwitch = new android.database.ContentObserver(new android.os.Handler(android.os.Looper.getMainLooper())) {
            @Override public void onChange(boolean selfChange) {
                // An announced listener that goes is told by the search itself, while there is one.
                if (addressLocal || discovery == null) show(null, false);
                lookLocally(2_000, 2);
            }
        };
        try {
            getContentResolver().registerContentObserver(Settings.Global.getUriFor("adb_wifi_enabled"), false, adbSwitch);
        } catch (RuntimeException unavailable) {
            adbSwitch = null;
        }
        if (wakefulness.awake() || BootReceiver.waiting()) watchListener();
    }

    private void watchListener() {
        if (discovery != null) return;
        discovery = AdbDiscovery.watch(this, found -> getMainExecutor().execute(() -> {
            if (discovery == null || discovery.found.get() != found) return;
            show(found, false);
            if (found != null) BootReceiver.listenerReady(this);
            else lookLocally(0, 2);
        }));
        lookLocally(3_000, 2);
    }

    /**
     * Nobody reads the address while the screen is off, and the system's search for it goes on waking the phone: it is let go,
     * and the last address kept, until the screen comes on. Not while the start with the phone still waits for the listener.
     */
    private void restDiscovery() {
        if (discovery == null || BootReceiver.waiting()) return;
        discovery.close();
        discovery = null;
    }

    /** Takes `found` as the address. The notification is posted only when it reads otherwise: each post wakes the phone. */
    private void show(AdbDiscovery.Found found, boolean local) {
        boolean same = found == null ? address == null : address != null && found.endpoint().equals(address.endpoint());
        address = found;
        addressLocal = local;
        if (!same) getSystemService(NotificationManager.class).notify(NOTIFICATION, notification());
    }

    /** After `delayMs`, ask the phone itself for its listener unless one is known; adbd may need a moment after the switch. */
    private void lookLocally(long delayMs, int retries) {
        new android.os.Handler(android.os.Looper.getMainLooper()).postDelayed(() -> {
            if (discovery == null || address != null || lookingLocally) return;
            lookingLocally = true;
            AdbDiscovery.Search watching = discovery;
            new Thread(() -> {
                AdbDiscovery.Found found = AdbDiscovery.local(this);
                getMainExecutor().execute(() -> {
                    lookingLocally = false;
                    if (discovery != watching || address != null) return;
                    if (found == null) {
                        if (retries > 0) lookLocally(3_000, retries - 1);
                        return;
                    }
                    show(found, true);
                    BootReceiver.listenerReady(this);
                });
            }, "athena-adb-local").start();
        }, delayMs);
    }

    private void stopDiscovery() {
        BootReceiver.serviceReady();
        ready = false;
        if (discovery != null) discovery.close();
        discovery = null;
        address = null;
        addressLocal = false;
        if (adbSwitch != null) getContentResolver().unregisterContentObserver(adbSwitch);
        adbSwitch = null;
    }

    /** Called from Rust, on any thread: somebody waits for the person, or (null) does not any more. */
    private static void tell(String title, String text) {
        new android.os.Handler(android.os.Looper.getMainLooper()).post(() -> {
            if (current != null) current.say(title, text);
        });
    }

    private void say(String title, String text) {
        NotificationManager manager = getSystemService(NotificationManager.class);
        if (title == null) {
            manager.cancel(REQUEST);
            return;
        }
        manager.createNotificationChannel(new NotificationChannel(ASKING, Words.of(this, "Devices that ask to pair"),
                NotificationManager.IMPORTANCE_HIGH));
        manager.notify(REQUEST, new Notification.Builder(this, ASKING)
                .setSmallIcon(R.drawable.ic_notification)
                .setContentTitle(title)
                .setContentText(text)
                .setContentIntent(open(ACTION_ASKED))
                .setAutoCancel(true)
                .build());
    }

    /** The window, for `action` or for nothing in particular. */
    private PendingIntent open(String action) {
        return PendingIntent.getActivity(this, 0,
                new Intent(this, MainActivity.class).setAction(action).setFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
                PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
    }

    private Notification notification() {
        NotificationManager manager = getSystemService(NotificationManager.class);
        manager.createNotificationChannel(new NotificationChannel(CHANNEL, Words.of(this, "Host"), NotificationManager.IMPORTANCE_LOW));
        PendingIntent stop = PendingIntent.getService(this, 1,
                new Intent(this, HostService.class).setAction(ACTION_STOP),
                PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
        Notification.Builder builder = new Notification.Builder(this, CHANNEL)
                .setSmallIcon(R.drawable.ic_notification)
                .setOnlyAlertOnce(true)
                .setContentTitle(Words.of(this, "Athena host is on"))
                .setContentText(address == null ? Words.of(this, "Looking for the local ADB listener…")
                        : "ADB · " + address.endpoint())
                .setContentIntent(open(null))
                .setOngoing(true);
        if (address != null) {
            PendingIntent copy = PendingIntent.getActivity(this, 2,
                    new Intent(this, CopyAddressActivity.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
                    PendingIntent.FLAG_IMMUTABLE);
            Notification.Action.Builder action = new Notification.Action.Builder(null, Words.of(this, "Copy IP:port"), copy);
            if (android.os.Build.VERSION.SDK_INT >= 31) action.setAuthenticationRequired(true);
            builder.addAction(action.build());
        }
        return builder
                .addAction(new Notification.Action.Builder(null, Words.of(this, "Stop host"), stop).build())
                .build();
    }

    @Override
    public IBinder onBind(Intent intent) {
        return null;
    }
}
