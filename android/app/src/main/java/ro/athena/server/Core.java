package ro.athena.server;

import android.os.Binder;
import android.os.Bundle;
import android.os.IBinder;
import android.os.Parcel;
import android.os.Process;
import android.os.RemoteException;
import android.os.Handler;
import android.os.Looper;

import java.io.IOException;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.Iterator;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.function.Predicate;

// The Binder adapters translate their wire formats; this core checks every operation with the manager.
// The kernel's UID identifies the caller for this transaction only. Android can reuse it after uninstall.
final class Core {
    private static final String TAG = "AthenaServer";
    static final String ATHENA_PACKAGE = "ro.athena";

    /** A client of one of the APIs, as it attached. */
    static final class Client {
        final int uid;
        final int pid;
        final String packageName;
        final Flavor flavor;
        final IBinder application;
        final IBinder.DeathRecipient death;
        // Notification state only. It must never be used to authorize an operation.
        private long lastStanding = UNREACHABLE;

        Client(int uid, int pid, String packageName, Flavor flavor, IBinder application, IBinder.DeathRecipient death) {
            this.uid = uid;
            this.pid = pid;
            this.packageName = packageName;
            this.flavor = flavor;
            this.application = application;
            this.death = death;
        }

        synchronized void notifyStanding(long until) throws RemoteException {
            if (lastStanding == until) return;
            flavor.deliverStanding(application, until);
            if (lastStanding > 0 && until <= 0) flavor.deliverEnded(application);
            lastStanding = until;
        }
    }

    /** What differs between the APIs: the words of the replies the client reads back. */
    interface Flavor {
        /** What the client is told when it attaches. */
        Bundle bound(int serverUid, String seLinuxContext, boolean granted);

        /** What the client is told when a request it made has been answered. */
        Bundle answered(boolean allowed, boolean onetime, String permission);

        /** Delivers `data` to the client's `bindApplication`. */
        void deliverBound(IBinder application, Bundle data) throws RemoteException;

        /** Delivers `data` to the client's `dispatchRequestPermissionResult`. */
        void deliverAnswer(IBinder application, int requestCode, Bundle data) throws RemoteException;

        String name();

        /** Tells the client where it stands now (see `IAthenaService.standing`); only Athena's own API says it. */
        default void deliverStanding(IBinder application, long until) throws RemoteException {}

        /** Takes back from the client the yes that its library keeps for itself, once the grant is over. */
        default void deliverEnded(IBinder application) throws RemoteException {}
    }

    static final class Pending {
        final int uid;
        final int pid;
        final int code;
        final String permission;
        final Flavor flavor;
        /** Whether the Athena app has the request for the person. One made while the app was away is kept, unanswered,
         *  and handed to it when it is back. Changed with `lock` held. */
        boolean asked;
        boolean checking;
        boolean changedDuringCheck;

        enum Result { WAIT, PROMPT, CANCEL, ALLOW, DENY }

        /** Called under lock. A policy check, an expired deadline or a missing
         * manager is never a negative answer to a permission request. */
        Result resolve(List<Pending> waiting, long result) {
            if (!waiting.contains(this)) return Result.WAIT;
            if (result > 0 || result == USER_DENIED) {
                waiting.remove(this);
                return result > 0 ? Result.ALLOW : Result.DENY;
            }
            // An acknowledged question may disappear on cancellation or queue
            // eviction. Retire the route without fabricating a client refusal.
            if (result == -1 && asked) {
                waiting.remove(this);
                return Result.CANCEL;
            }
            if (result == 0 && markAsked(waiting)) return Result.PROMPT;
            return Result.WAIT;
        }

        Pending(int uid, int pid, Flavor flavor, int code, String permission, boolean asked) {
            this.uid = uid;
            this.pid = pid;
            this.code = code;
            this.permission = permission;
            this.flavor = flavor;
            this.asked = asked;
        }

        boolean matches(Client client) {
            return uid == client.uid && pid == client.pid && flavor == client.flavor;
        }

        /** The prompt is shared by the app, but every route and request code needs its own reply. Under lock. */
        boolean markAsked(List<Pending> waiting) {
            if (asked || !waiting.contains(this)) return false;
            boolean first = waiting.stream().noneMatch(p -> p.uid == uid && p.asked);
            asked = true;
            return first;
        }
    }

    /** What `query` gives while the Athena app cannot be asked: not an answer, so nothing is refused for it. */
    static final long UNREACHABLE = Long.MIN_VALUE;
    // Internal manager result only. Never expose this as a grant deadline.
    static final long USER_DENIED = -2;

    private final Object lock = new Object();
    // Timers for cleanup only. A deadline must never authorize a call.
    private final Map<Integer, Long> deadlines = new HashMap<>();
    private final List<Client> clients = new ArrayList<>();
    private final List<Pending> pending = new ArrayList<>();
    private final List<Spawned> processes = new ArrayList<>();
    // Do not let a child start between retiring grant-bound commands and replacing this runtime.
    final Object processLaunch = new Object();
    private volatile IAthenaManager managerBinder;
    private IBinder.DeathRecipient managerDeath;
    private final int managerUid;
    private final Runnable reachManager;
    /** The Shizuku API's user services the clients started; they end with their client's permission. */
    final UserServices userServices = new UserServices(this);
    private final Handler timer;
    private final Runnable expiry = this::grantsChanged;

    Core(int managerUid, Runnable reachManager) {
        this.managerUid = managerUid;
        this.reachManager = reachManager;
        this.timer = new Handler(Looper.getMainLooper());
    }

    /**
     * Wakes `grantsChanged` at the moment the earliest "allowed until" of those remembered runs out, so that what a client started
     * under a grant that has ended is ended with it, not at the next question. Called with `lock` held. This clock counts only the
     * time the phone is awake, so a grant that runs out while it sleeps is caught late by it; `expireIfDue` is what catches it
     * when the phone is next in use.
     */
    private void scheduleExpiry() {
        long now = System.currentTimeMillis();
        long earliest = Long.MAX_VALUE;
        for (long until : deadlines.values()) {
            if (until < earliest) {
                earliest = until;
            }
        }
        timer.removeCallbacks(expiry);
        if (earliest != Long.MAX_VALUE) {
            timer.postDelayed(expiry, Math.max(0, earliest - now) + 50);
        }
    }

    /**
     * Looks at the wall clock: if a remembered grant has run out, everything is judged again. Called whenever the phone shows
     * signs of use (a process comes to the foreground), which is also when a phone that slept past a deadline wakes.
     */
    void expireIfDue() {
        long now = System.currentTimeMillis();
        boolean due = false;
        synchronized (lock) {
            for (long until : deadlines.values()) {
                due |= until <= now;
            }
        }
        if (due) {
            grantsChanged();
        }
    }

    // ---- the manager ----

    int managerUid() {
        return managerUid;
    }

    /** The Athena app says it is here. Only its own uid is believed. */
    void attachManager(IAthenaManager manager) {
        requireManager("attachManager");
        IBinder binder = manager.asBinder();
        IBinder.DeathRecipient death = () -> managerGone(binder);
        try {
            binder.linkToDeath(death, 0);
        } catch (RemoteException e) {
            throw new IllegalStateException("the manager is already gone");
        }
        synchronized (lock) {
            if (managerBinder != null && managerDeath != null) {
                managerBinder.asBinder().unlinkToDeath(managerDeath, 0);
            }
            managerBinder = manager;
            managerDeath = death;
        }
        grantsChanged();
    }

    private void managerGone(IBinder binder) {
        synchronized (lock) {
            if (managerBinder == null || managerBinder.asBinder() != binder) {
                return;
            }
            managerBinder = null;
            for (Pending request : pending) request.asked = false;
        }
        userServices.removeNative();
        // No new privileged operation can start without the manager. Keep timers for processes already running.
        Say.warn("the Athena app is gone; what it has not answered waits until it is back");
        reachManager.run();
    }

    void requireManager(String what) {
        int caller = Binder.getCallingUid();
        if (caller != managerUid && caller != Process.myUid()) {
            throw new SecurityException(what + " is for the Athena app only");
        }
    }

    // ---- asking ----

    /**
     * The server itself already holds these rights. For every other caller, look up the current package,
     * signer and permission through the manager. Never hold the core lock across a Binder call.
     */
    long query(int uid, boolean ask) {
        return query(uid, ask, null);
    }

    private long query(int uid, boolean ask, Flavor flavor) {
        if (uid == Process.myUid()) {
            return Long.MAX_VALUE;
        }
        IAthenaManager manager = managerBinder;
        if (manager == null) {
            reachManager.run();
            return UNREACHABLE;
        }
        try {
            long reply = !ask ? manager.peek(uid)
                    : flavor == null ? manager.decide(uid) : manager.decideVia(uid, flavor.name());
            // Only a pending request needs to distinguish an actual decision
            // from NOT_ALLOWED. Passive checks retain their public contract.
            long answer = normalize(reply, System.currentTimeMillis());
            synchronized (lock) {
                if (manager != managerBinder) {
                    return UNREACHABLE;
                }
                if (flavor != null && reply == USER_DENIED) return USER_DENIED;
                if (flavor == null && answer == -1) {
                    for (Pending request : pending) if (request.uid == uid) return 0;
                }
                if (answer == Long.MAX_VALUE) {
                    if (deadlines.remove(uid) != null) {
                        scheduleExpiry();
                    }
                } else if (answer > 0) {
                    Long previous = deadlines.put(uid, answer);
                    if (previous == null || previous != answer) {
                        scheduleExpiry();
                    }
                }
            }
            return answer;
        } catch (RemoteException | RuntimeException e) {
            Say.warn("the Athena app could not answer for uid " + uid + ": " + e);
            return UNREACHABLE;
        }
    }

    /** A deadline is exclusive. Only an explicit zero means a request is pending. */
    static long normalize(long answer, long now) {
        if (answer == UNREACHABLE || answer == 0 || answer > now) {
            return answer;
        }
        return -1;
    }

    boolean allowed(int uid) {
        return query(uid, false) > 0;
    }

    /** Refuses the caller of the transaction that is running unless the Athena app allowed it. */
    void enforceCalling(String what) {
        enforce(Binder.getCallingUid(), what);
    }

    private void enforce(int uid, String what) {
        if (!allowed(uid)) {
            report(uid, "blocked", what);
            throw new SecurityException("Permission Denial: " + what + " is not allowed for uid " + uid + "; allow it in Athena");
        }
    }

    String systemProperty(String name, String fallback) {
        enforceCalling("getSystemProperty");
        try {
            return Hidden.systemProperty(name, fallback);
        } catch (Hidden.Unavailable e) {
            throw new IllegalStateException(e.getMessage());
        }
    }

    void setSystemProperty(String name, String value) {
        enforceCalling("setSystemProperty");
        try {
            Hidden.setSystemProperty(name, value);
        } catch (Hidden.Unavailable e) {
            throw new IllegalStateException(e.getMessage());
        }
    }

    // ---- telling the Athena app ----

    private final Map<String, Long> lastReported = new HashMap<>();
    private static final long REPORT_EVERY_MS = 10_000;
    private static final int REPORT_DETAIL_MAX = 400;

    /** Tells the Athena app what a client did or met, for its Activity and Diagnostics pages. One way: it never waits. */
    void report(int uid, String what, String detail) {
        IAthenaManager manager = managerBinder;
        if (manager == null) {
            return;
        }
        String text = detail == null ? "" : detail;
        if (text.length() > REPORT_DETAIL_MAX) {
            text = text.substring(0, REPORT_DETAIL_MAX) + "…";
        }
        try {
            manager.report(uid, what, text);
        } catch (RemoteException | RuntimeException e) {
            // The app is gone; its death is handled on its own.
        }
    }

    /** As `report`, at most once in a while for the same client, kind and detail: a client may call a service many times a second. */
    void reportThrottled(int uid, String what, String detail) {
        String key = uid + "\n" + what + "\n" + detail;
        long now = System.currentTimeMillis();
        synchronized (lastReported) {
            Long last = lastReported.get(key);
            if (last != null && now - last < REPORT_EVERY_MS) {
                return;
            }
            if (lastReported.size() > 512) {
                lastReported.clear();
            }
            lastReported.put(key, now);
        }
        report(uid, what, detail);
    }

    /** A call of an API this process does not offer (yet): told to the Athena app, then refused with that reason. */
    UnsupportedOperationException unsupported(String api, String method, String reason) {
        report(Binder.getCallingUid(), "unsupported", api + " " + method);
        return new UnsupportedOperationException(reason);
    }

    private static String describeTarget(IBinder target) {
        try {
            String descriptor = target.getInterfaceDescriptor();
            return descriptor == null || descriptor.isEmpty() ? "a system service" : descriptor;
        } catch (RemoteException e) {
            return "a system service";
        }
    }

    // ---- clients ----

    /**
     * The package must be the sole owner of the kernel UID. Attaching is not a permission request.
     */
    void attach(int uid, int pid, String packageName, Flavor flavor, IBinder application) {
        try {
            String[] owners = Hidden.packagesForUid(uid);
            if (owners.length != 1 || !owners[0].equals(packageName)) {
                throw new SecurityException("uid " + uid + " does not own " + packageName);
            }
        } catch (Hidden.Unavailable e) {
            throw new IllegalStateException("cannot tell who " + uid + " is", e);
        }
        IBinder.DeathRecipient[] holder = new IBinder.DeathRecipient[1];
        holder[0] = () -> clientGone(application);
        try {
            application.linkToDeath(holder[0], 0);
        } catch (RemoteException e) {
            return;
        }
        Client client = new Client(uid, pid, packageName, flavor, application, holder[0]);
        synchronized (lock) {
            // A process may attach once per API; replacing one route must not remove another.
            if (!application.isBinderAlive()) return;
            for (Iterator<Client> each = clients.iterator(); each.hasNext(); ) {
                Client old = each.next();
                if (old.uid == uid && old.pid == pid && old.flavor == flavor) {
                    old.application.unlinkToDeath(old.death, 0);
                    each.remove();
                }
            }
            clients.add(client);
        }
        clientsChanged();
        report(uid, "attach", flavor.name());
        long standing = query(uid, false);
        try {
            flavor.deliverBound(application, flavor.bound(Process.myUid(), Hidden.seLinuxContext(), standing > 0));
            client.notifyStanding(standing == UNREACHABLE ? -1 : standing);
        } catch (RemoteException e) {
            clientGone(application);
        }
    }

    private void clientGone(IBinder application) {
        List<Client> gone = new ArrayList<>();
        synchronized (lock) {
            for (Iterator<Client> each = clients.iterator(); each.hasNext(); ) {
                Client client = each.next();
                if (client.application == application) {
                    pending.removeIf(p -> p.matches(client));
                    each.remove();
                    gone.add(client);
                }
            }
        }
        // Nobody is left to read what it started, or to end it.
        for (Client client : gone) endProcesses(process -> process.startedBy(client.uid, client.pid));
        clientsChanged();
    }

    /** Tells the Athena app that an app attached or let go, so that an open window shows the list again. */
    private void clientsChanged() {
        IAthenaManager manager = managerBinder;
        if (manager == null) {
            return;
        }
        try {
            manager.clientsChanged();
        } catch (RemoteException | RuntimeException e) {
            // The manager's death is handled on its own.
        }
    }

    Client clientOf(int uid, int pid, Flavor flavor) {
        synchronized (lock) {
            for (Client client : clients) {
                if (client.uid == uid && client.pid == pid && client.flavor == flavor) {
                    return client;
                }
            }
        }
        return null;
    }

    /** `clients()` of the manager's interface: one line per client. */
    String describeClients() {
        StringBuilder text = new StringBuilder();
        synchronized (lock) {
            for (Client client : clients) {
                text.append(client.uid).append(' ').append(client.pid).append(' ').append(client.packageName)
                        .append(' ').append(client.flavor.name()).append('\n');
            }
        }
        return text.toString();
    }

    // ---- permission requests ----

    /**
     * Register before crossing Binder: the user can answer before decideVia returns.
     * Repeat requests on one client/code share the outstanding answer. A different
     * API, process or request code must still get its own callback.
     */
    void requestPermission(int uid, int pid, Flavor flavor, int code, String permission) {
        Client client = clientOf(uid, pid, flavor);
        if (client == null) {
            throw new IllegalStateException("attach first");
        }
        Pending request = new Pending(uid, pid, flavor, code, permission, false);
        synchronized (lock) {
            if (!clients.contains(client)) return;
            for (Pending other : pending) {
                if (other.matches(client) && other.code == code) return;
            }
            pending.add(request);
        }
        refreshPending(request);
    }

    private void refreshPending(Pending request) {
        boolean ask;
        synchronized (lock) {
            if (!pending.contains(request)) return;
            if (request.checking) {
                request.changedDuringCheck = true;
                return;
            }
            request.checking = true;
            ask = !request.asked;
        }
        while (true) {
            long reply = query(request.uid, ask, request.flavor);
            Pending.Result result;
            boolean repeat;
            Client client = null;
            synchronized (lock) {
                result = request.resolve(pending, reply);
                if (result == Pending.Result.DENY || result == Pending.Result.ALLOW) {
                    for (Client each : clients) if (request.matches(each)) client = each;
                }
                repeat = request.changedDuringCheck && pending.contains(request);
                request.changedDuringCheck = false;
                request.checking = repeat;
                ask = !request.asked;
            }
            if (result == Pending.Result.PROMPT) report(request.uid, "ask", request.flavor.name());
            if (client != null) {
                boolean allowed = result == Pending.Result.ALLOW;
                answer(client, request.code, allowed, allowed && reply != Long.MAX_VALUE, request.permission);
            }
            if (!repeat) return;
        }
    }

    /** Tells the client, at once, that its request is refused: a permission this process does not offer. */
    void refuse(int uid, int pid, Flavor flavor, int code, String permission) {
        Client client = clientOf(uid, pid, flavor);
        if (client == null) {
            throw new IllegalStateException("attach first");
        }
        answer(client, code, false, false, permission);
    }

    private void answer(Client client, int code, boolean allowed, boolean onetime, String permission) {
        try {
            client.flavor.deliverAnswer(client.application, code, client.flavor.answered(allowed, onetime, permission));
        } catch (RemoteException e) {
            // The client is gone; its death is handled on its own.
        }
    }

    /**
     * Something changed in the permissions, a grant ran out, or the Athena app came back. Every request waiting for a person is
     * answered if the person has answered it, and one kept while the app was away is given to it now; every client that is no
     * longer allowed loses what it started. While the app is away only the time is known: what ran out ends, and nothing else
     * is answered or ended.
     */
    void grantsChanged() {
        boolean reachable;
        Set<Integer> ranOut = new LinkedHashSet<>();
        synchronized (lock) {
            reachable = managerBinder != null;
            // The manager may die during a refresh. Don't discard timers before it has answered.
            long now = System.currentTimeMillis();
            for (Iterator<Map.Entry<Integer, Long>> each = deadlines.entrySet().iterator(); each.hasNext(); ) {
                Map.Entry<Integer, Long> grant = each.next();
                if (grant.getValue() <= now) {
                    ranOut.add(grant.getKey());
                    each.remove();
                }
            }
            scheduleExpiry();
        }
        if (!reachable) {
            Map<Integer, Long> ended = new HashMap<>();
            for (int uid : ranOut) {
                endProcessesOf(uid);
                ended.put(uid, -1L);
            }
            tellStanding(ended);
            return;
        }
        List<Pending> waiting;
        synchronized (lock) {
            waiting = new ArrayList<>(pending);
        }
        for (Pending request : waiting) refreshPending(request);
        Set<Integer> uids = new LinkedHashSet<>();
        synchronized (lock) {
            for (Client client : clients) {
                uids.add(client.uid);
            }
            for (Spawned process : processes) {
                uids.add(process.clientUid());
            }
        }
        uids.addAll(userServices.uids());
        Map<Integer, Long> standings = new HashMap<>();
        for (int uid : uids) {
            long answer = query(uid, false);
            if (answer == UNREACHABLE && ranOut.contains(uid)) {
                answer = -1;
            }
            if (answer == -1 || answer == 0) {
                endProcessesOf(uid);
            }
            if (answer != UNREACHABLE) {
                standings.put(uid, answer);
            }
        }
        tellStanding(standings);
    }

    /** Tells every client of these uids that hears it where it stands now. */
    private void tellStanding(Map<Integer, Long> standings) {
        if (standings.isEmpty()) {
            return;
        }
        List<Client> told;
        synchronized (lock) {
            told = new ArrayList<>(clients);
        }
        for (Client client : told) {
            Long until = standings.get(client.uid);
            if (until == null) {
                continue;
            }
            try {
                client.notifyStanding(until);
            } catch (RemoteException e) {
                // The client is gone; its death is handled on its own.
            }
        }
    }

    // ---- doing things ----

    /** Starts a process for the caller of the transaction that is running. */
    Spawned spawn(String[] command, String[] environment, String directory) {
        enforceCalling("newProcess");
        return spawnAs(Binder.getCallingUid(), Binder.getCallingPid(), command, environment, directory);
    }

    /**
     * Starts a process for the app with `uid`, asked by the Athena app on that app's behalf (an API the Athena app answers itself,
     * such as Brevent's command intent): judged and accounted exactly as if the app had asked, so that it ends with its grant.
     */
    Spawned spawnFor(int uid, String what, String[] command) {
        requireManager("execFor");
        enforce(uid, what);
        return spawnAs(uid, 0, command, null, null);
    }

    private Spawned spawnAs(int uid, int pid, String[] command, String[] environment, String directory) {
        Spawned process;
        synchronized (processLaunch) {
            try {
                process = new Spawned(command, environment, directory, uid, pid);
            } catch (IOException e) {
                throw new IllegalStateException(e.getMessage());
            }
            synchronized (lock) {
                processes.add(process);
            }
        }
        process.watchExit(() -> {
            synchronized (lock) {
                processes.remove(process);
            }
        });
        // A revocation while exec was in progress may have missed the new entry.
        if (!allowed(uid)) {
            process.destroy();
            throw new SecurityException("The permission ended during process startup");
        }
        report(uid, "run", "");
        return process;
    }

    /** Called under processLaunch. The next runtime cannot supervise this one's commands. */
    void endCommands() {
        List<Spawned> active;
        synchronized (lock) {
            active = new ArrayList<>(processes);
        }
        for (Spawned process : active) process.destroy();
    }

    private void endProcessesOf(int uid) {
        endProcesses(process -> process.clientUid() == uid);
        userServices.removeAllOf(uid);
    }

    private void endProcesses(Predicate<Spawned> which) {
        List<Spawned> doomed = new ArrayList<>();
        synchronized (lock) {
            for (Spawned process : processes) {
                if (which.test(process)) {
                    doomed.add(process);
                }
            }
        }
        for (Spawned process : doomed) {
            process.destroy();
        }
    }

    /**
     * What a client asks through `ShizukuBinderWrapper` and its Stellar twin: make this call on that system service, as this
     * process. The parcel holds the target Binder, the code, the flags, and then the call's own data.
     */
    boolean transactRemote(Parcel data, Parcel reply, int flags) {
        enforceCalling("transactRemote");
        IBinder target = data.readStrongBinder();
        int code = data.readInt();
        int targetFlags = data.readInt();
        if (target == null) {
            throw new IllegalArgumentException("no target");
        }
        return forward(target, code, data, data.dataPosition(), reply, targetFlags);
    }

    /**
     * Make the call `code` on `target` as this process, with the data of `data` from `from` on: what a client asks through the
     * Shizuku and Stellar binder wrappers, and through every Binder of Athena's own `systemService` and `wrap`. Whoever calls this
     * has checked that the caller is allowed.
     */
    boolean forward(IBinder target, int code, Parcel data, int from, Parcel reply, int targetFlags) {
        reportThrottled(Binder.getCallingUid(), "call", describeTarget(target) + " #" + code);
        Parcel forward = Parcel.obtain();
        long identity = Binder.clearCallingIdentity();
        try {
            forward.appendFrom(data, from, data.dataSize() - from);
            try {
                return target.transact(code, forward, reply, targetFlags);
            } catch (RemoteException e) {
                throw new IllegalStateException(e.getMessage());
            }
        } finally {
            Binder.restoreCallingIdentity(identity);
            forward.recycle();
        }
    }

    String describe() {
        return "uid " + Process.myUid() + "\n"
                + "selinux " + Hidden.seLinuxContext() + "\n"
                + "athena-api " + AthenaService.VERSION + "\n"
                + "sdk " + android.os.Build.VERSION.SDK_INT + "\n";
    }

    String managerPackage() {
        return ATHENA_PACKAGE;
    }
}
