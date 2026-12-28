package ro.athena;

import android.app.Activity;
import android.app.KeyguardManager;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.os.Build;
import android.widget.Toast;

/** A notification tap copies the active Wi-Fi ADB listener, not a tunnel address or intent extra. */
public final class CopyAddressActivity extends Activity {
    private boolean requested;

    @Override public void onWindowFocusChanged(boolean focused) {
        super.onWindowFocusChanged(focused);
        if (!focused || requested) return;
        requested = true;
        AdbDiscovery.Found cached = HostService.currentAddress();
        new Thread(() -> {
            AdbDiscovery.Found selected = cached != null ? cached : AdbDiscovery.findQuickAddress(getApplicationContext());
            boolean live = selected != null && AdbDiscovery.current(getApplicationContext(), selected);
            runOnUiThread(() -> {
                if (isDestroyed() || isFinishing()) return;
                try {
                    if (!hasWindowFocus() || getSystemService(KeyguardManager.class).isDeviceLocked()) return;
                    AdbDiscovery.Found current = HostService.currentAddress();
                    if (!live || (cached != null && current != cached)
                            || (current != null && !current.endpoint().equals(selected.endpoint()))) {
                        Toast.makeText(this, Words.of(this, "ADB address no longer available"), Toast.LENGTH_SHORT).show();
                        return;
                    }
                    getSystemService(ClipboardManager.class).setPrimaryClip(
                            ClipData.newPlainText(Words.of(this, "ADB address"), selected.endpoint()));
                    if (Build.VERSION.SDK_INT < 33) {
                        Toast.makeText(this, Words.of(this, "ADB address copied"), Toast.LENGTH_SHORT).show();
                    }
                } catch (RuntimeException denied) {
                    Toast.makeText(this, Words.of(this, "Could not copy the ADB address"), Toast.LENGTH_SHORT).show();
                } finally {
                    finish();
                }
            });
        }, "athena-copy-address").start();
    }
}
