package ro.athena;

import android.app.ActivityManager;
import android.app.ApplicationExitInfo;
import android.content.Context;

/**
 * How Android says Athena ended. It remembers that itself, also of the times nothing of Athena was left to write it down: it
 * needed the memory, the maker's care for the battery ended it, somebody stopped it.
 */
final class Endings {
    private static final int MOST = 8;

    private Endings() {
    }

    /** Newest first, one per line: the second it was, the reason and the status as Android numbers them, and its own words. */
    static String of(Context context) {
        StringBuilder said = new StringBuilder();
        ActivityManager manager = context.getSystemService(ActivityManager.class);
        if (manager == null) return "";
        for (ApplicationExitInfo ended : manager.getHistoricalProcessExitReasons(null, 0, MOST)) {
            String words = ended.getDescription();
            said.append(ended.getTimestamp() / 1000).append('\t')
                    .append(ended.getReason()).append('\t')
                    .append(ended.getStatus()).append('\t')
                    .append(words == null ? "" : words.replaceAll("\\s+", " ").trim()).append('\n');
        }
        return said.toString();
    }
}
