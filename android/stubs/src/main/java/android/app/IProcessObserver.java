package android.app;

import android.os.Binder;
import android.os.IBinder;
import android.os.IInterface;

/** Told by the activity manager when a process comes to the foreground, runs a foreground service or dies. */
public interface IProcessObserver extends IInterface {
    void onForegroundActivitiesChanged(int pid, int uid, boolean foregroundActivities);

    void onForegroundServicesChanged(int pid, int uid, int serviceTypes);

    void onProcessDied(int pid, int uid);

    abstract class Stub extends Binder implements IProcessObserver {
        @Override
        public IBinder asBinder() {
            throw new RuntimeException("stub");
        }
    }
}
