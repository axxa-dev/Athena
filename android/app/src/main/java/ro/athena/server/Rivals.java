package ro.athena.server;

import java.io.BufferedReader;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileReader;
import java.io.IOException;
import java.io.ByteArrayOutputStream;
import java.nio.charset.StandardCharsets;
import java.util.Map;
import java.util.TreeMap;

// Other apps' code running privileged beside Athena's: Shizuku and its forks, Stellar, or any app that starts a daemon the same
// way. They are found by whose code a process runs, never by a process name. A privileged daemon is `app_process` started as the
// shell or as root with an installed app's package file as its class path, and whatever it starts for apps (their user
// services, its terminals) keeps that class path in its environment, while mapping the client's file instead. So the owner of a
// shell or root process is the app in its CLASSPATH; for a daemon started with `-Djava.class.path=` instead, the app whose file
// its `app_process` has mapped. Every process of an owner other than Athena is listed, so stopping it leaves nothing of it
// handing out Binders. A client takes whichever Binder reaches it first, so with one running some apps never see Athena.
// This process sees every process (it is the shell or root), which the Athena app cannot; a root process is seen only when this
// process is root, since the shell may not read a root process's environment or memory map.
final class Rivals {
    /** The shell's uid; root is 0. */
    private static final int SHELL = 2000;
    private static final String SELF_PACKAGE = "ro.athena";

    private Rivals() {
    }

    /** "pid package" per line for every process of another app running privileged now; empty when there is none. */
    static String running() {
        StringBuilder found = new StringBuilder();
        for (Map.Entry<Integer, String> rival : rivals().entrySet()) {
            found.append(rival.getKey()).append(' ').append(rival.getValue()).append('\n');
        }
        return found.toString();
    }

    /** Ends the process `pid`, if it still is another app's privileged process. Whether it was told to end. */
    static boolean stop(int pid) {
        String owner = pid == android.os.Process.myPid() ? null : ownerOf(pid);
        if (owner == null || SELF_PACKAGE.equals(owner)) {
            return false;
        }
        android.os.Process.killProcess(pid);
        return true;
    }

    /** The app whose code the shell or root process `pid` runs, or null for any other process. */
    private static String ownerOf(int pid) {
        if (!privileged(pid)) {
            return null;
        }
        String owner = classPathOwner(pid);
        return owner != null ? owner : mappedOwner(pid);
    }

    /** Every shell or root process whose owner is an app other than Athena: its package, by pid. */
    private static Map<Integer, String> rivals() {
        Map<Integer, String> rivals = new TreeMap<>();
        File[] entries = new File("/proc").listFiles();
        if (entries == null) {
            return rivals;
        }
        int self = android.os.Process.myPid();
        for (File entry : entries) {
            String name = entry.getName();
            if (name.isEmpty() || !Character.isDigit(name.charAt(0))) {
                continue;
            }
            int pid;
            try {
                pid = Integer.parseInt(name);
            } catch (NumberFormatException e) {
                continue;
            }
            if (pid == self) {
                continue;
            }
            String owner = ownerOf(pid);
            if (owner != null && !SELF_PACKAGE.equals(owner)) {
                rivals.put(pid, owner);
            }
        }
        return rivals;
    }

    /** Whether the process runs as the shell or as root; false when it cannot be read (it has ended). */
    private static boolean privileged(int pid) {
        try (BufferedReader in = new BufferedReader(new FileReader("/proc/" + pid + "/status"))) {
            String line;
            while ((line = in.readLine()) != null) {
                if (line.startsWith("Uid:")) {
                    int uid = Integer.parseInt(line.substring(4).trim().split("\\s+")[0]);
                    return uid == 0 || uid == SHELL;
                }
            }
        } catch (IOException | SecurityException | NumberFormatException e) {
            return false;
        }
        return false;
    }

    /** The app whose package file is on the process's CLASSPATH, or null when there is none or it cannot be read. */
    private static String classPathOwner(int pid) {
        byte[] environment = read("/proc/" + pid + "/environ");
        if (environment == null) {
            return null;
        }
        for (String variable : new String(environment, StandardCharsets.UTF_8).split("\0")) {
            if (variable.startsWith("CLASSPATH=")) {
                for (String path : variable.substring("CLASSPATH=".length()).split(":")) {
                    String owner = packageOf(path);
                    if (owner != null) {
                        return owner;
                    }
                }
            }
        }
        return null;
    }

    /** The app whose package file the process has mapped, when it runs `app_process`; null for anything else. */
    private static String mappedOwner(int pid) {
        boolean java = false;
        String owner = null;
        try (BufferedReader in = new BufferedReader(new FileReader("/proc/" + pid + "/maps"))) {
            String line;
            while ((line = in.readLine()) != null) {
                int path = line.indexOf('/');
                if (path < 0) {
                    continue;
                }
                String file = line.substring(path);
                if (file.startsWith("/system/bin/app_process")) {
                    java = true;
                } else if (owner == null) {
                    owner = packageOf(file);
                }
                if (java && owner != null) {
                    return owner;
                }
            }
        } catch (IOException | SecurityException e) {
            return null;
        }
        return null;
    }

    /**
     * The package of an installed app's file, or null for any other path. Its file lives in a directory named after the package
     * and a suffix, `/data/app/[~~x==/]<package>-<suffix>/base.apk` (or under `/mnt/expand/` on adopted storage); a package name
     * has no '-'.
     */
    private static String packageOf(String path) {
        if (!path.endsWith(".apk") || !(path.startsWith("/data/app/") || path.startsWith("/mnt/expand/"))) {
            return null;
        }
        File directory = new File(path).getParentFile();
        if (directory == null) {
            return null;
        }
        String name = directory.getName();
        int dash = name.indexOf('-');
        return dash > 0 ? name.substring(0, dash) : null;
    }

    /** The whole file, or null when it cannot be read. */
    private static byte[] read(String path) {
        try (FileInputStream in = new FileInputStream(path)) {
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            byte[] buffer = new byte[4096];
            int count;
            while ((count = in.read(buffer)) > 0) {
                out.write(buffer, 0, count);
            }
            return out.toByteArray();
        } catch (IOException | SecurityException e) {
            return null;
        }
    }
}
