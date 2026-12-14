package ro.athena.server;

/** The private Binder transaction stays compatible, but release builds cannot change Android debugging. */
final class WirelessSettings {
    static boolean restore() {
        return false;
    }

    static int port() {
        return 0;
    }
}
