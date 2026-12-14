package ro.athena.server;

import ro.athena.server.IAthenaManager;

// What the Athena app asks of the privileged process. Only the Athena app's own uid is answered.
interface IAthenaServer {
    // Uid the process runs as, its SELinux context and the API versions it speaks, one per line.
    String describe();
    // The app that owns the permissions is here; it is asked whenever a client needs an answer.
    void attachManager(IAthenaManager manager);
    // Something changed in the permissions: every client waiting for an answer and every live one is judged again.
    void grantsChanged();
    // Clients attached now: "uid pid package" per line.
    String clients();
    void exit();
    // A user service process this process started gives the service's Binder back, with the token it was started with. Only
    // this process's own uid is answered.
    void attachUserService(IBinder binder, String token);
    // Other services that hand apps the Shizuku or Stellar Binder, running now: "name pid" per line.
    String rivals();
    // Ends the rival with this pid, if it still is one; whether it was told to end. Asked by the person.
    boolean stopRival(int pid);
    // Athena's own API for apps (`ro.athena.api.IAthenaService`), which the Athena app hands to an app that asks for it.
    IBinder service();
    // Run `command` for the app with `uid`, judged and accounted as that app's own: for an API the Athena app itself answers on
    // the app's behalf (Brevent's command intent). Refused unless the person allows that app. The process, as a
    // `ro.athena.api.IAthenaProcess`.
    IBinder execFor(int uid, in String[] command);
    // Local build only, fixed operation. Appended for compatibility with running older servers.
    boolean restoreWirelessDebugging();
    // Read-only, from Android's ADB service. Zero when no trusted TLS listener is available.
    int wirelessDebuggingPort();
    // Private to the running service process. Never accepts a UID supplied by the worker.
    boolean userServiceAllowed(String token);
    // Manager only. Replace this process image with the installed APK. Success disconnects this Binder.
    void restart();
}
