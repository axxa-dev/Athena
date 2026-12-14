package ro.athena;

import java.util.HashSet;
import java.util.Set;

/** A callback is valid for one server attachment and only while its network is still available. */
final class WirelessSession<S> {
    final S server;
    private final Set<Long> networks = new HashSet<>();
    private boolean closed;
    private long nextAttempt;
    private long confirmingUntil;

    private WirelessSession(S server) {
        this.server = server;
    }

    static <S> WirelessSession<S> start(boolean enabled, boolean host, S server) {
        return enabled && host && server != null ? new WirelessSession<>(server) : null;
    }

    synchronized boolean available(long network) {
        return !closed && networks.add(network);
    }

    synchronized boolean lost(long network) {
        return networks.remove(network) && networks.isEmpty();
    }

    synchronized boolean current(S live) {
        return !closed && server == live && !networks.isEmpty();
    }

    /** A short-lived enable can be Android asking for trust. Do not keep triggering that dialog. */
    synchronized boolean observe(long now, boolean ready) {
        if (closed || networks.isEmpty()) return false;
        if (ready) {
            if (now >= confirmingUntil) nextAttempt = 0;
            return false;
        }
        if (now < nextAttempt) return false;
        nextAttempt = now + (nextAttempt == 0 ? 120_000 : 300_000);
        confirmingUntil = now + 3_000;
        return true;
    }

    /** Changes wake the observer immediately. A quiet fallback still catches silent listener/port changes. */
    synchronized int checkDelaySeconds(long now, boolean observing, boolean ready) {
        return observing && ready && now >= confirmingUntil ? 30 : 2;
    }

    synchronized void close() {
        closed = true;
        networks.clear();
    }
}
