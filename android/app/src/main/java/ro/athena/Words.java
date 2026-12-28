package ro.athena;

import android.content.Context;

import java.util.Locale;

/**
 * What Java writes, in the language the person chose. English stands in the code as whole sentences, as in Rust, which has the
 * other languages: the tool that gathers the sentences (`cargo xtask languages`) reads the calls of `Words.of`, so the sentence
 * is written there, in one piece.
 */
final class Words {
    static {
        System.loadLibrary("athena_android");
    }

    /** Implemented in Rust (java.rs). `with` has a place's name and what stands there, one after the other. */
    private static native String say(String filesDirectory, String device, String sentence, String[] with);

    private Words() {
    }

    /** `sentence` with its {places} filled: `Words.of(this, "Port {port}", "port", "5555")`. */
    static String of(Context context, String sentence, String... with) {
        return say(context.getFilesDir().getAbsolutePath(), Locale.getDefault().toLanguageTag(), sentence, with);
    }
}
