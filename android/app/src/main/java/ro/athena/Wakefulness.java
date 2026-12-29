package ro.athena;

/**
 * Whether the phone is awake, for the host's service. Main thread only.
 *
 * The system announces each change of the screen once. What it answers when it is asked can be older than that: an answer from
 * before the announcement would leave the phone asleep for the other devices until the screen goes off and on again. So it is
 * asked only while nothing was announced yet.
 */
final class Wakefulness {
    private Boolean awake;

    /** The screen went on or off. */
    void announced(boolean on) { awake = on; }

    /** The service starts: `asked` is what the system answers now, and counts only when nothing is known. */
    boolean started(boolean asked) {
        if (awake == null) awake = asked;
        return awake;
    }

    /** A person is at the window with the screen lit. True when it was not known that the phone is awake. */
    boolean seen() {
        boolean news = awake == null || !awake;
        awake = true;
        return news;
    }

    boolean awake() { return awake == null || awake; }
}
