package ro.athena;

import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import android.service.quicksettings.Tile;
import android.service.quicksettings.TileService;

import java.lang.ref.WeakReference;

// The Quick Settings tile, as ADBBridge has one: the privileged service at a glance, started or stopped with one tap. Starting is
// the same as Start in the window (Wireless debugging is turned on when Athena may); stopping ends the process, as Stop does.
public final class ServiceTile extends TileService {
    private static volatile WeakReference<ServiceTile> current = new WeakReference<>(null);
    private boolean listening;

    @Override
    public void onStartListening() {
        super.onStartListening();
        listening = true;
        current = new WeakReference<>(this);
        update();
    }

    @Override
    public void onStopListening() {
        listening = false;
        if (current.get() == this) {
            current.clear();
        }
        super.onStopListening();
    }

    /** The service came, went or a start moved on: a tile on show says so. */
    static void refresh() {
        ServiceTile tile = current.get();
        if (tile != null) {
            new Handler(Looper.getMainLooper()).post(tile::update);
        }
    }

    private static boolean running() {
        return ManagerLink.state() != null;
    }

    private void update() {
        Tile tile = getQsTile();
        if (!listening || tile == null) {
            return;
        }
        boolean running = running();
        boolean starting = !running && Starter.starting();
        tile.setState(running ? Tile.STATE_ACTIVE : Tile.STATE_INACTIVE);
        tile.setLabel("Athena");
        if (Build.VERSION.SDK_INT >= 29) {
            tile.setSubtitle(running ? Words.of(this, "Service running")
                    : starting ? Words.of(this, "Starting…") : Words.of(this, "Service off"));
        }
        if (Build.VERSION.SDK_INT >= 30) {
            tile.setStateDescription(running ? Words.of(this, "Running")
                    : starting ? Words.of(this, "Starting…") : Words.of(this, "Off"));
        }
        tile.setContentDescription(running ? Words.of(this, "Athena service, running. Tap to stop it.")
                : Words.of(this, "Athena service, off. Tap to start it over Wireless debugging."));
        tile.updateTile();
    }

    @Override
    public void onClick() {
        super.onClick();
        // Starting or stopping a shell-powered service is not done from a locked phone.
        if (isLocked()) {
            unlockAndRun(this::toggle);
        } else {
            toggle();
        }
    }

    private void toggle() {
        if (Starter.starting()) return;
        if (running()) {
            ManagerLink.stopServer();
            Starter.stopped(this);
        } else {
            Starter.startWireless(this, ServiceTile::refresh);
        }
        update();
    }
}
