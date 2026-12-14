package com.stellar.server;

import android.os.ParcelFileDescriptor;

interface IRemotePtyProcess {
    ParcelFileDescriptor getPtyFd();
    void resize(long size);
    int waitFor();
    void destroy();
}
