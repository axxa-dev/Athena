package ro.athena.server;

import android.content.pm.PackageInfo;
import android.os.Bundle;

/** Shared by service delivery and the UI. A declaration indicates compatibility, not authorization. */
public final class ClientApis {
    private ClientApis() {}

    private static Bundle metadata(PackageInfo info) {
        return info.applicationInfo == null ? null : info.applicationInfo.metaData;
    }

    public static boolean nativeOnly(PackageInfo info) {
        Bundle metadata = metadata(info);
        return metadata != null && metadata.getBoolean("ro.athena.api.NATIVE_ONLY", false);
    }

    private static String marker(Bundle metadata) {
        return metadata == null ? null : metadata.getString("ro.athena.compat");
    }

    static boolean marked(String value, String api) {
        if (value != null) {
            for (String item : value.split(",")) {
                if (api.equals(item.trim())) return true;
            }
        }
        return false;
    }

    public static boolean shizuku(PackageInfo info) {
        if (nativeOnly(info)) return false;
        if (marked(marker(metadata(info)), "shizuku")) return true;
        if (info.requestedPermissions != null) {
            for (String permission : info.requestedPermissions) {
                if (ShizukuService.CLIENT_PERMISSION.equals(permission)) return true;
            }
        }
        return false;
    }

    public static boolean stellar(PackageInfo info) {
        if (nativeOnly(info)) return false;
        Bundle metadata = metadata(info);
        return metadata != null && (metadata.containsKey(StellarService.CLIENT_METADATA)
                || marked(marker(metadata), "stellar"));
    }
}
