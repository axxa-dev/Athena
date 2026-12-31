package ro.athena.api;

import android.app.PendingIntent;
import android.os.Bundle;
import ro.athena.api.IAthenaConnection;
import ro.athena.api.IAthenaProgram;

// Programs on the devices paired with this phone, for its apps. From the Athena app itself: the privileged service need not run.
// The caller is always the uid the kernel attached to the transaction. An app is told of no device the person did not choose
// for it, by itself or with all the others.
interface IAthenaConnections {
    const int REFUSED_OTHER = 0;
    // The person has not chosen this device for this app and service, or took it back: ask with `choose`.
    const int REFUSED_NOT_CHOSEN = 1;
    // The device was not reached.
    const int REFUSED_AWAY = 2;
    // The device offers no such service to this phone.
    const int REFUSED_NOT_OFFERED = 3;
    // The program behind the service does not run there.
    const int REFUSED_NOT_RUNNING = 4;

    int version();

    // What this app may open: `device` (its key), `name` (for a person) and `service` in each.
    List<Bundle> devices();

    // Has the person choose one of their devices for `service`. The app starts it for a result from a screen of its own; the
    // result has the extras `device`, `name` and `service`. Works once. Null when `service` is not a name a service can have.
    PendingIntent choose(String service);

    // Opens a stream to `service` on `device`. Reaching a device can take half a minute.
    oneway void open(String device, String service, IAthenaConnection answer);

    // Since version 2. This app answers for `service` until it withdraws it, or its process ends. That lets no device in.
    // False when `service` is not a name a service can have, or the app offers 16 already.
    boolean offer(String service, IAthenaProgram program);
    void withdraw(String service);

    // Has the person let one of their devices to what this app offers, as `choose` does. Null also when another program of
    // this phone has the name.
    PendingIntent chooseCaller(String service);

    // The devices that may reach what this app offers, as `devices`.
    List<Bundle> callers();

    // Whether paired devices can reach this phone now: the person has Athena on.
    boolean reachable();

    // Since version 3. Whether the person gave this app all their paired devices for `service`, in both directions, also those
    // paired later. It is the first choice in the windows of `choose` and `chooseCaller`; the result then has an empty `device`.
    boolean everywhere(String service);

    // Whether any device is paired so that it could be let to what an app offers: if not, `chooseCaller` has nothing to choose.
    boolean anyCaller();
}
