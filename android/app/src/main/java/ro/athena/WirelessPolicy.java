package ro.athena;

// Implemented by the local build's Application only. A background callback must never open Settings.
interface WirelessPolicy {
    boolean enabled();
    boolean debuggingOff();
    void configure(MainActivity activity);
    void hostActive(boolean active);
    void serverChanged();
}
