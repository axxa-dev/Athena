package ro.athena.server;

import android.os.IBinder;
import android.os.Parcel;
import android.os.Parcelable;

/** A Binder in a Bundle, between the privileged process and this app. */
public class BinderContainer implements Parcelable {
    /** The key a container is kept under between the privileged process, its user services and this app. */
    public static final String EXTRA = "ro.athena.server.extra.BINDER";
    public IBinder binder;

    public BinderContainer(IBinder binder) {
        this.binder = binder;
    }

    protected BinderContainer(Parcel in) {
        this.binder = in.readStrongBinder();
    }

    @Override
    public int describeContents() {
        return 0;
    }

    @Override
    public void writeToParcel(Parcel dest, int flags) {
        dest.writeStrongBinder(binder);
    }

    public static final Creator<BinderContainer> CREATOR = new Creator<>() {
        @Override
        public BinderContainer createFromParcel(Parcel in) {
            return new BinderContainer(in);
        }

        @Override
        public BinderContainer[] newArray(int size) {
            return new BinderContainer[size];
        }
    };
}
