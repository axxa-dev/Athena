package ro.athena.server;

// What the privileged process asks of the Athena app, which owns the permissions. The uid is the one the kernel attached to
// the caller's transaction; the app turns it into a package and a signature itself and decides.
//
// -2 is a deliberate Deny, -1 means no grant or no active question, 0 is waiting (no result yet),
// otherwise the absolute grant deadline in milliseconds (Long.MAX_VALUE for ever).
interface IAthenaManager {
    // Queue an unanswered application request unless a current grant already exists.
    long decide(int uid);
    // The same question without leaving a request behind.
    long peek(int uid);
    // An app attached to the process or let go of it: an open window shows the list again.
    oneway void clientsChanged();
    // What a client did or met, for the Activity and Diagnostics pages: `what` is one word (attach, ask, run, call, service,
    // permission, blocked, unsupported, error), detail what it was about. Told, never asked: it does not wait.
    oneway void report(int uid, String what, String detail);
    // The server identifies the interface actually used. This is display data, never a grant.
    long decideVia(int uid, String api);
}
