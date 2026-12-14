package ro.athena;

import android.content.Context;
import android.content.pm.PackageInfo;
import android.content.pm.PackageManager;
import android.content.pm.Signature;
import android.content.pm.SigningInfo;

import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;

// Who a uid is, as the system knows it: the one package that owns it and the one certificate that package is signed with.
// What a caller says about itself is never read; the uid is the one the kernel attached to its transaction.
final class Callers {
    /** The first uid of the second Android user: users are 100000 uids apart. */
    static final int PER_USER_RANGE = 100000;

    /** An app, in the terms the permissions use. */
    static final class Caller {
        final int user;
        final String packageName;
        final String certificate;
        final String api;

        Caller(int user, String packageName, String certificate) {
            this(user, packageName, certificate, null);
        }

        private Caller(int user, String packageName, String certificate, String api) {
            this.user = user;
            this.packageName = packageName;
            this.certificate = certificate;
            this.api = api;
        }

        Caller via(String route) {
            String label = switch (route == null ? "" : route) {
                case "athena" -> "Athena";
                case "stellar" -> "Stellar";
                case "shizuku" -> "Shizuku";
                default -> null;
            };
            return new Caller(user, packageName, certificate, label);
        }
    }

    private Callers() {
    }

    /** The caller behind `uid`, or null when it cannot be told from others: no package, several packages sharing the uid, or
     *  a package with several signers. Such a caller is refused rather than guessed at. */
    static Caller of(Context context, int uid) {
        if (uid < 0 || uid / PER_USER_RANGE != android.os.Process.myUid() / PER_USER_RANGE) {
            return null;
        }
        PackageManager packages = context.getPackageManager();
        try {
            String[] names = packages.getPackagesForUid(uid);
            if (names == null || names.length != 1) {
                return null;
            }
            PackageInfo info = packages.getPackageInfo(names[0], PackageManager.GET_SIGNING_CERTIFICATES);
            // A filtered package list cannot prove that a shared UID has only one owner. Also reject
            // a reinstall between the two lookups, or a package resolved in another Android profile.
            if (info.applicationInfo == null || info.applicationInfo.uid != uid || info.sharedUserId != null) {
                return null;
            }
            String certificate = certificateOf(info);
            return certificate == null ? null : new Caller(uid / PER_USER_RANGE, names[0], certificate);
        } catch (PackageManager.NameNotFoundException | NoSuchAlgorithmException | RuntimeException e) {
            return null;
        }
    }

    /** The SHA-256 of the one certificate the package is signed with, in lower-case hexadecimal; null when it has several or none. */
    private static String certificateOf(PackageInfo info) throws NoSuchAlgorithmException {
        SigningInfo signing = info.signingInfo;
        if (signing == null || signing.hasMultipleSigners()) {
            return null;
        }
        Signature[] signers = signing.getApkContentsSigners();
        if (signers == null || signers.length != 1) {
            return null;
        }
        byte[] digest = MessageDigest.getInstance("SHA-256").digest(signers[0].toByteArray());
        StringBuilder hex = new StringBuilder(64);
        for (byte b : digest) {
            hex.append(Character.forDigit((b >> 4) & 0xf, 16)).append(Character.forDigit(b & 0xf, 16));
        }
        return hex.toString();
    }
}
