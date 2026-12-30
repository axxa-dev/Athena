package ro.athena.api;

import android.app.PendingIntent;
import android.os.Bundle;
import ro.athena.api.IAthenaConnection;

// Programs on the devices paired with this phone, for its apps. From the Athena app itself: the privileged service need not run.
// The caller is always the uid the kernel attached to the transaction. An app is told of no device the person did not choose
// for it.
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
}
