package ro.athena;

import android.content.Context;
import android.net.wifi.WifiManager;

/**
 * Multicast on Wi-Fi, which Android drops unless an app holds a lock for it: what lets this phone find other Athena devices on
 * its network and be found by them (multicast DNS, see `athena_net::discovery`). Held once the window or the host's service
 * has asked, and let go while the phone sleeps and is reached beyond its network (see `HostService.reportSleep`): held, every
 * multicast packet on the network wakes the phone. The system takes it away with the process.
 */
final class Multicast {
    private static WifiManager.MulticastLock lock;

    private Multicast() {
    }

    /** Hold the lock, if it is not held yet. */
    static synchronized void hold(Context context) {
        if (lock != null) {
            return;
        }
        WifiManager wifi = context.getApplicationContext().getSystemService(WifiManager.class);
        if (wifi == null) {
            return;
        }
        WifiManager.MulticastLock made = wifi.createMulticastLock("athena-discovery");
        made.setReferenceCounted(false);
        try {
            made.acquire();
            lock = made;
        } catch (RuntimeException e) {
            // Without it, devices are still reached by their connect code.
        }
    }

    /** Let the lock go, if it is held. */
    static synchronized void rest() {
        if (lock == null) {
            return;
        }
        try {
            lock.release();
        } catch (RuntimeException e) {
            // Already gone.
        }
        lock = null;
    }
}
