package ro.athena;

import android.app.AlertDialog;
import android.app.Application;
import android.content.SharedPreferences;
import android.database.ContentObserver;
import android.net.ConnectivityManager;
import android.net.Network;
import android.net.NetworkCapabilities;
import android.net.NetworkRequest;
import android.os.Handler;
import android.os.Looper;
import android.provider.Settings;
import android.widget.Toast;

import java.util.concurrent.Executors;
import java.util.concurrent.ScheduledExecutorService;
import java.util.concurrent.ScheduledFuture;
import java.util.concurrent.TimeUnit;

import ro.athena.server.IAthenaServer;

/** Local build only. Monitor the desired ADB state while Wi-Fi, host and privileged service coexist. */
public final class WirelessRestore extends Application implements WirelessPolicy {
    private static final String ENABLED = "restore_wireless_debugging";
    private final ScheduledExecutorService worker = Executors.newSingleThreadScheduledExecutor();
    private boolean host;
    private Watch watch;

    private SharedPreferences choices() {
        return getSharedPreferences("wireless", MODE_PRIVATE);
    }

    @Override public boolean enabled() {
        return choices().getBoolean(ENABLED, false);
    }

    @Override public boolean debuggingOff() {
        try {
            return Settings.Global.getInt(getContentResolver(), "adb_wifi_enabled", -1) == 0;
        } catch (SecurityException unavailable) {
            return false; // Unknown is not authorization to write.
        }
    }

    @Override public void configure(MainActivity activity) {
        if (enabled()) {
            setEnabled(false);
            return;
        }
        new AlertDialog.Builder(activity)
                .setTitle("Automatically restore Wireless debugging?")
                .setMessage("While the background host and Athena service are running on Wi-Fi, Athena will turn Wireless debugging back on if it stops, even on the same network. Previously paired computers may reconnect. Android still controls network trust. Turn this option off before disabling debugging in Android settings.")
                .setNegativeButton(android.R.string.cancel, null)
                .setPositiveButton("Enable", (dialog, which) -> {
                    setEnabled(true);
                    if (!host || ManagerLink.currentServer() == null) {
                        if (debuggingOff()) activity.openWirelessSettings();
                        else notice("Automatic restore needs the background host and a running Athena service.");
                    }
                }).show();
    }

    private void setEnabled(boolean enabled) {
        choices().edit().putBoolean(ENABLED, enabled).apply();
        reconcile();
        ManagerLink.refresh(this);
    }

    @Override public void hostActive(boolean active) {
        host = active;
        reconcile();
    }

    @Override public void serverChanged() {
        getMainExecutor().execute(this::reconcile);
    }

    // Only the main thread owns registration. Closing first invalidates queued callbacks and worker jobs.
    private void reconcile() {
        IAthenaServer server = ManagerLink.currentServer();
        WirelessSession<IAthenaServer> next = WirelessSession.start(enabled(), host, server);
        ConnectivityManager manager = getSystemService(ConnectivityManager.class);
        if (watch != null) {
            if (next != null && watch.session.server == server) return;
            watch.close();
            manager.unregisterNetworkCallback(watch);
            watch = null;
        }
        if (next == null) return;
        NetworkRequest wifi = new NetworkRequest.Builder().addTransportType(NetworkCapabilities.TRANSPORT_WIFI).build();
        Watch candidate = new Watch(next);
        try {
            manager.registerNetworkCallback(wifi, candidate, new Handler(Looper.getMainLooper()));
            watch = candidate;
        } catch (RuntimeException refused) {
            next.close();
            notice("Cannot monitor Wi-Fi. Open Wireless debugging in Developer options.");
        }
    }

    private void notice(String text) {
        Toast.makeText(this, text, Toast.LENGTH_LONG).show();
    }

    private final class Watch extends ConnectivityManager.NetworkCallback {
        final WirelessSession<IAthenaServer> session;
        private final ContentObserver setting = new ContentObserver(new Handler(Looper.getMainLooper())) {
            @Override public void onChange(boolean selfChange) {
                if (observing) requestCheck();
            }
        };
        private volatile boolean observing;
        // Only the serial worker touches the scheduled check and port state.
        private ScheduledFuture<?> monitor;
        private int lastPort;
        private long nextPropertyCheck;

        Watch(WirelessSession<IAthenaServer> session) {
            this.session = session;
        }

        @Override public void onAvailable(Network network) {
            if (!session.available(network.getNetworkHandle())) return;
            if (!observing) {
                try {
                    getContentResolver().registerContentObserver(Settings.Global.getUriFor("adb_wifi_enabled"),
                            false, setting);
                    observing = true;
                } catch (RuntimeException unavailable) {
                    // Keep the original polling cadence where observing this setting isn't allowed.
                }
            }
            requestCheck();
        }

        @Override public void onLost(Network network) {
            if (session.lost(network.getNetworkHandle())) stopMonitor();
        }

        void close() {
            session.close();
            stopMonitor();
        }

        private void stopMonitor() {
            if (observing) {
                observing = false;
                getContentResolver().unregisterContentObserver(setting);
            }
            worker.execute(this::cancelCheck);
        }

        private void cancelCheck() {
            if (monitor != null) {
                monitor.cancel(false);
                monitor = null;
            }
        }

        private void requestCheck() {
            worker.execute(() -> {
                cancelCheck();
                runCheck();
            });
        }

        private void runCheck() {
            if (!current()) return;
            boolean ready = check();
            if (!current()) return;
            int seconds = session.checkDelaySeconds(android.os.SystemClock.elapsedRealtime(), observing, ready);
            monitor = worker.schedule(this::runCheck, seconds, TimeUnit.SECONDS);
        }

        private boolean current() {
            return enabled() && session.current(ManagerLink.currentServer());
        }

        // Serialized on the worker. A successful settings write is not evidence that adbd is ready.
        private boolean check() {
            try {
                long now = android.os.SystemClock.elapsedRealtime();
                // The system service knows the listener even if an OEM hides the global setting.
                int port = session.server.wirelessDebuggingPort();
                if (!current()) return false;
                if (port > 0) {
                    if (lastPort != port && refreshPort(getFilesDir().getAbsolutePath(), port)) {
                        lastPort = port;
                    }
                    session.observe(now, true);
                    return lastPort == port;
                }
                lastPort = 0;
                if (!debuggingOff()) {
                    if (now < nextPropertyCheck) return false;
                    // Some systems only expose the TLS property. Do not fork getprop every two seconds.
                    nextPropertyCheck = now + 30_000;
                    if (refreshPort(getFilesDir().getAbsolutePath(), 0)) {
                        session.observe(now, true);
                        return true;
                    }
                }
                if (session.observe(now, false) && current()) {
                    // The server rechecks the setting and developer options before a write.
                    if (session.server.restoreWirelessDebugging()) nextPropertyCheck = now + 2_000;
                }
            } catch (android.os.RemoteException | RuntimeException unavailable) {
                // A failed observation must not end the periodic task or authorize a write.
            }
            return false;
        }
    }

    private static native boolean refreshPort(String filesDirectory, int reportedPort);
}
