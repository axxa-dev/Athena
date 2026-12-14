package ro.athena.server;

import java.io.BufferedReader;
import java.io.IOException;
import java.io.InputStreamReader;
import java.nio.charset.StandardCharsets;
import java.util.concurrent.TimeUnit;

/** Runs only in the existing privileged process. Ordinary apps cannot read the developer switch reliably. */
final class WirelessSettings {
    /** A shell server can ask Android directly even when service.adb.tls.port is invisible to apps. */
    static int port() {
        try {
            Object adb = Hidden.proxy("android.debug.IAdbManager$Stub", "adb");
            Object result = Hidden.call(adb, "getAdbWirelessPort");
            if (result instanceof Integer port && port > 0 && port <= 65535) return port;
        } catch (Hidden.Unavailable | RuntimeException unavailable) {
            // Older or restricted devices can still expose the TLS property to the host.
        }
        return 0;
    }

    enum Operation {
        WIFI("get", "global", "adb_wifi_enabled"),
        DEVELOPMENT("get", "global", "development_settings_enabled"),
        RESTORE("put", "global", "adb_wifi_enabled", "1");

        private final String[] args;

        Operation(String... args) {
            this.args = args;
        }

        String execute() throws IOException, InterruptedException {
            ProcessBuilder command = new ProcessBuilder("/system/bin/settings");
            java.util.Collections.addAll(command.command(), args);
            Process process = command.start();
            try (BufferedReader output = new BufferedReader(new InputStreamReader(
                    process.getInputStream(), StandardCharsets.UTF_8))) {
                if (!process.waitFor(3, TimeUnit.SECONDS) || process.exitValue() != 0) return null;
                String line = output.readLine();
                return line == null ? "" : line.trim();
            } finally {
                if (process.isAlive()) process.destroy();
            }
        }
    }

    interface Runner {
        String run(Operation operation) throws IOException, InterruptedException;
    }

    static boolean restore() {
        return restore(Operation::execute);
    }

    static boolean restore(Runner runner) {
        try {
            String state = runner.run(Operation.WIFI);
            if ("1".equals(state)) return true;
            return "0".equals(state) && "1".equals(runner.run(Operation.DEVELOPMENT))
                    && "".equals(runner.run(Operation.RESTORE)) && "1".equals(runner.run(Operation.WIFI));
        } catch (InterruptedException stopped) {
            Thread.currentThread().interrupt();
        } catch (IOException unavailable) {
            Say.warn("Wireless debugging could not be restored");
        }
        return false;
    }
}
