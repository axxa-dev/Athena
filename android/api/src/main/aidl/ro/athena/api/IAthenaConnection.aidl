package ro.athena.api;

import android.os.ParcelFileDescriptor;

// The answer to one `IAthenaConnections.open`: exactly one of the two.
oneway interface IAthenaConnection {
    // One end of a stream socket: what is written to it reaches the program on the other device, unchanged.
    void opened(in ParcelFileDescriptor stream);

    // `why` is one of `IAthenaConnections.REFUSED_*`; `words` say it to a person.
    void refused(int why, String words);
}
