package ro.athena;

/** A single boot request, not a watchdog. Starting a worker does not mean Binder attached. */
final class BootRetry {
    private int remaining;
    private boolean inFlight;

    synchronized void arm() { remaining = 3; }
    synchronized void cancel() { remaining = 0; }
    synchronized boolean pending() { return remaining > 0; }

    synchronized boolean begin() {
        if (inFlight || remaining == 0) return false;
        inFlight = true;
        remaining--;
        return true;
    }

    synchronized boolean finished() {
        inFlight = false;
        return remaining > 0;
    }
}
