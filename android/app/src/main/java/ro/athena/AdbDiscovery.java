package ro.athena;

import android.content.Context;
import android.net.ConnectivityManager;
import android.net.LinkAddress;
import android.net.LinkProperties;
import android.net.Network;
import android.net.NetworkCapabilities;
import android.net.nsd.NsdManager;
import android.net.nsd.NsdServiceInfo;

import java.net.Inet4Address;
import java.net.InetAddress;
import java.net.NetworkInterface;
import java.util.ArrayDeque;
import java.util.Collections;
import java.util.HashSet;
import java.util.List;
import java.util.Set;
import java.util.function.Consumer;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicReference;

// Finds the phone's own ADB services the way the system announces them on the local network: the pairing dialog
// ("_adb-tls-pairing._tcp", only while it is open) and the wireless-debugging port ("_adb-tls-connect._tcp"). Only an
// announcement from an address of this phone is taken: other phones on the same Wi-Fi announce the same services.
//
// The system resolves one service at a time on some versions and refuses a second resolve while one is out, so the services
// found are queued and resolved one after another until one of this phone's is found or the time is up.
final class AdbDiscovery {
    static final String PAIRING = "_adb-tls-pairing._tcp";
    static final String CONNECT = "_adb-tls-connect._tcp";

    /** Where a service was found. */
    static final class Found {
        final String host;
        final int port;

        Found(String host, int port) {
            this.host = host;
            this.port = port;
        }

        String endpoint() {
            return (host.contains(":") ? "[" + host + "]" : host) + ":" + port;
        }
    }

    private AdbDiscovery() {
    }

    /** One search: the services waiting to be resolved, and whether one is being resolved now. */
    static final class Search implements NsdManager.DiscoveryListener {
        final NsdManager manager;
        final ArrayDeque<NsdServiceInfo> waiting = new ArrayDeque<>();
        final AtomicReference<Found> found = new AtomicReference<>();
        final CountDownLatch done = new CountDownLatch(1);
        private final Context context;
        private final Consumer<Found> changes;
        private final boolean wifiOnly;
        // A lost offer invalidates its result, but the platform is still busy until its callback.
        private boolean resolving;
        private NsdServiceInfo resolvingInfo;
        private String active;
        private boolean closed;
        private final android.os.Handler retryHandler;
        private final Runnable retry = this::startWatching;
        private int failures;

        Search(Context context, boolean wifiOnly, Consumer<Found> changes) {
            this.context = context.getApplicationContext();
            manager = context.getSystemService(NsdManager.class);
            this.wifiOnly = wifiOnly;
            this.changes = changes;
            retryHandler = changes == null ? null : new android.os.Handler(android.os.Looper.getMainLooper());
        }

        private synchronized void startWatching() {
            if (closed) return;
            try {
                manager.discoverServices(CONNECT, NsdManager.PROTOCOL_DNS_SD, this);
            } catch (RuntimeException unavailable) {
                onStartDiscoveryFailed(CONNECT, NsdManager.FAILURE_INTERNAL_ERROR);
            }
        }

        @Override public synchronized void onStartDiscoveryFailed(String type, int code) {
            done.countDown();
            // Only the notification has a long-lived search. Pairing and one-shot lookups keep their deadline.
            if (!closed && retryHandler != null && failures < 2) {
                retryHandler.postDelayed(retry, ++failures == 1 ? 1_000 : 4_000);
            }
        }
        @Override public void onStopDiscoveryFailed(String type, int code) {}
        @Override public void onDiscoveryStarted(String type) {}
        @Override public void onDiscoveryStopped(String type) {}

        @Override public synchronized void onServiceFound(NsdServiceInfo info) {
            if (closed || (changes == null && found.get() != null)) return;
            waiting.add(info);
            next();
        }

        @Override public synchronized void onServiceLost(NsdServiceInfo info) {
            if (closed || changes == null) return;
            String name = info.getServiceName();
            waiting.removeIf(item -> name.equals(item.getServiceName()));
            if (resolvingInfo != null && name.equals(resolvingInfo.getServiceName())) resolvingInfo = null;
            if (name.equals(active)) {
                active = null;
                found.set(null);
                changes.accept(null);
            }
        }

        void close() {
            synchronized (this) {
                closed = true;
                if (retryHandler != null) retryHandler.removeCallbacks(retry);
                waiting.clear();
            }
            try {
                manager.stopServiceDiscovery(this);
            } catch (RuntimeException ignored) {
                // Discovery failed or has already stopped.
            }
        }

        @SuppressWarnings("deprecation")
        private synchronized void resolved(NsdServiceInfo offer, NsdServiceInfo resolved) {
            if (closed || resolvingInfo != offer) return;
            InetAddress host = wifiOnly ? preferred(addresses(resolved), wifi(context)) : resolved.getHost();
            int port = resolved.getPort();
            if (host == null || port < 1 || port > 65535 || (!wifiOnly && !ours(host)) || !listening(host, port)) return;
            Found next = new Found(host.getHostAddress(), port);
            active = offer.getServiceName();
            found.set(next);
            if (changes == null) done.countDown();
            else changes.accept(next);
        }

        synchronized void finished() {
            resolving = false;
            resolvingInfo = null;
            next();
        }

        /** Called with this object's lock held. */
        @SuppressWarnings("deprecation")
        private void next() {
            while (!closed && !resolving && (changes != null || found.get() == null) && !waiting.isEmpty()) {
                NsdServiceInfo info = waiting.poll();
                resolving = true;
                resolvingInfo = info;
                try {
                    manager.resolveService(info, new NsdManager.ResolveListener() {
                        @Override
                        public void onResolveFailed(NsdServiceInfo serviceInfo, int errorCode) {
                            finished();
                        }

                        @Override
                        public void onServiceResolved(NsdServiceInfo resolved) {
                            try {
                                resolved(info, resolved);
                            } finally {
                                finished();
                            }
                        }
                    });
                } catch (RuntimeException e) {
                    // Refused: the next one is tried.
                    resolving = false;
                    resolvingInfo = null;
                }
            }
        }
    }

    /** Waits up to `timeoutMs` for `type` to be announced by this phone; null when it was not. Blocks the calling thread. */
    static Found find(Context context, String type, long timeoutMs) {
        return find(context, type, timeoutMs, false);
    }

    /** A notification tap can start a fresh process before the host's discovery callbacks arrive. */
    static Found findQuickAddress(Context context) {
        return find(context, CONNECT, 2_500, true);
    }

    /**
     * This phone's wireless-debugging listener asked of the phone itself (Starter.localPort), on its Wi-Fi address: some systems
     * never announce it on the network. Blocks for about a second; null when wireless debugging is off or there is no Wi-Fi, and
     * then nothing is asked at all.
     */
    static Found local(Context context) {
        int setting;
        try {
            setting = android.provider.Settings.Global.getInt(context.getContentResolver(), "adb_wifi_enabled", -1);
        } catch (SecurityException unavailable) {
            setting = -1;
        }
        return local(wifi(context), setting, Starter::localPort);
    }

    /** As {@link #local(Context)}: `own` is the phone's Wi-Fi addresses, `setting` Android's switch (-1 unknown). */
    static Found local(Set<InetAddress> own, int setting, java.util.function.IntSupplier probe) {
        // Only a switch the system reports off skips the probe: an unknown one may still hide a listener.
        if (setting == 0) return null;
        InetAddress ip = preferred(new java.util.ArrayList<>(own), own);
        if (ip == null) return null;
        int port = probe.getAsInt();
        return port > 0 ? new Found(ip.getHostAddress(), port) : null;
    }

    private static Found find(Context context, String type, long timeoutMs, boolean wifiOnly) {
        Search search = new Search(context, wifiOnly, null);
        try {
            search.manager.discoverServices(type, NsdManager.PROTOCOL_DNS_SD, search);
        } catch (RuntimeException e) {
            return null;
        }
        try {
            search.done.await(timeoutMs, TimeUnit.MILLISECONDS);
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
        } finally {
            search.close();
        }
        return search.found.get();
    }

    /** Observe the phone's advertised ADB listener. It is never a tunnel target or a pairing port. */
    static Search watch(Context context, Consumer<Found> changes) {
        Search search = new Search(context, true, changes);
        search.startWatching();
        return search;
    }

    @SuppressWarnings("deprecation")
    private static List<InetAddress> addresses(NsdServiceInfo service) {
        return android.os.Build.VERSION.SDK_INT >= 34 ? service.getHostAddresses()
                : Collections.singletonList(service.getHost());
    }

    /** Include Wi-Fi behind a VPN, not the VPN's virtual addresses or those of the cellular modem. */
    @SuppressWarnings("deprecation")
    private static Set<InetAddress> wifi(Context context) {
        Set<InetAddress> addresses = new HashSet<>();
        ConnectivityManager manager = context.getSystemService(ConnectivityManager.class);
        try {
            for (Network network : manager.getAllNetworks()) {
                NetworkCapabilities caps = manager.getNetworkCapabilities(network);
                if (caps == null || !caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI)
                        || caps.hasTransport(NetworkCapabilities.TRANSPORT_VPN)) continue;
                LinkProperties link = manager.getLinkProperties(network);
                if (link != null) {
                    for (LinkAddress local : link.getLinkAddresses()) addresses.add(local.getAddress());
                }
            }
        } catch (RuntimeException unavailable) {
            return Collections.emptySet();
        }
        return addresses;
    }

    static InetAddress preferred(List<InetAddress> advertised, Set<InetAddress> local) {
        InetAddress fallback = null;
        for (InetAddress ip : advertised) {
            if (ip == null || ip.isLoopbackAddress() || ip.isLinkLocalAddress() || ip.isAnyLocalAddress()
                    || ip.isMulticastAddress() || !local.contains(ip)) continue;
            if (ip instanceof Inet4Address) return ip;
            if (fallback == null) fallback = ip;
        }
        return fallback;
    }

    static boolean current(Context context, Found address) {
        for (InetAddress ip : wifi(context)) {
            if (address.host.equals(ip.getHostAddress())) return listening(ip, address.port);
        }
        return false;
    }

    /**
     * Whether something listens on `host:port`. The system keeps announcing a wireless-debugging port for a while after adbd moved
     * to another one, so a stale announcement is told apart by trying to take the port: a port this app can bind is not adbd's.
     */
    private static boolean listening(InetAddress host, int port) {
        try (java.net.ServerSocket probe = new java.net.ServerSocket()) {
            probe.bind(new java.net.InetSocketAddress(host, port), 1);
            return false;
        } catch (java.io.IOException taken) {
            return true;
        }
    }


    /** Whether `address` is one of this phone's own. */
    private static boolean ours(InetAddress address) {
        try {
            for (NetworkInterface face : Collections.list(NetworkInterface.getNetworkInterfaces())) {
                for (InetAddress own : Collections.list(face.getInetAddresses())) {
                    if (own.equals(address)) {
                        return true;
                    }
                }
            }
        } catch (Exception e) {
            return false;
        }
        return false;
    }
}
