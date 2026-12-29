package ro.athena;

/** Main thread only. The window's request outlives a service instance, not the process.
 * After process death only the native owner can restore the host from its saved settings. */
final class HostLifecycle {
    enum Action { NONE, START, STOP }
    private enum State { IDLE, STARTING, ACTIVE, STOPPING }

    private State state = State.IDLE;
    private boolean visible;
    private boolean wanted;
    private boolean deferred;

    Action resumed(boolean demoted) {
        visible = true;
        deferred = false;
        if (demoted && state == State.ACTIVE) state = State.IDLE;
        return reconcile();
    }

    void paused() { visible = false; }

    boolean visible() { return visible; }

    Action request(boolean on) {
        if (wanted != on) deferred = false;
        wanted = on;
        if (!on) {
            // A queued foreground start must discharge its Android deadline first.
            boolean stop = state == State.ACTIVE;
            if (stop || state == State.STARTING) state = State.STOPPING;
            return stop ? Action.STOP : Action.NONE;
        }
        return reconcile();
    }

    private Action reconcile() {
        if (!visible || !wanted || deferred || state != State.IDLE) return Action.NONE;
        state = State.STARTING;
        return Action.START;
    }

    // Boot, package replacement and provider recovery may run before any window exists.
    boolean beginRestore() {
        if (state != State.IDLE) return false;
        state = State.STARTING;
        return true;
    }

    void startRefused() {
        state = State.IDLE;
        deferred = true;
    }

    boolean promoted() {
        if (state == State.STOPPING) return false;
        state = State.ACTIVE;
        return true;
    }

    boolean active() { return state == State.ACTIVE; }

    void stopping(boolean waitForResume) {
        state = State.STOPPING;
        deferred = waitForResume;
    }

    Action destroyed() {
        state = State.IDLE;
        return reconcile();
    }
}
