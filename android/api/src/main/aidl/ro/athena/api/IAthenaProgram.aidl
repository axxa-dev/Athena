package ro.athena.api;

import android.os.ParcelFileDescriptor;

// What an app offers under one name; Athena calls it for each stream a device opens.
oneway interface IAthenaProgram {
    // One end of a connected socket, to be read and closed by the app. The app writes one byte, 0, at once: it has the stream.
    // Without it Athena tells the device after ten seconds that the program does not run. First comes one line of JSON, who
    // calls: `version`, `key`, and `name`, which the device says of itself. Then the bytes of the device, as they come.
    void reached(in ParcelFileDescriptor stream);
}
