package com.stellar.api;

import android.os.IBinder;
import android.os.Parcel;
import android.os.Parcelable;

/**
 * A Binder in a Bundle, under the class name a Stellar client reads it as: the client's provider asks the Bundle for a
 * `com.stellar.api.BinderContainer` by that name, so the name is part of the contract. Written here from that contract.
 */
public class BinderContainer implements Parcelable {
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
