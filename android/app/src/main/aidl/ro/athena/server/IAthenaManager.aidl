package ro.athena.server;

// What the privileged process asks of the Athena app, which owns the permissions. The uid is the one the kernel attached to
// the caller's transaction; the app turns it into a package and a signature itself and decides.
//
// Both answers are one number: -1 refused and nobody is asked, 0 refused and waiting for the person, otherwise the moment the
// app is allowed until, in milliseconds since the epoch (Long.MAX_VALUE for ever).
interface IAthenaManager {
    // The app with this uid asks to use the service now. A refusal is left among the requests for the person.
    long decide(int uid);
    // The same question without leaving a request behind.
    long peek(int uid);
    // An app attached to the process or let go of it: an open window shows the list again.
    oneway void clientsChanged();
    // What a client did or met, for the Activity and Diagnostics pages: `what` is one word (attach, ask, run, call, service,
    // permission, refused, unsupported, error), `detail` what it was about. Told, never asked: it does not wait.
    oneway void report(int uid, String what, String detail);
    // The server identifies the interface actually used. This is display data, never a grant.
    long decideVia(int uid, String api);
}
