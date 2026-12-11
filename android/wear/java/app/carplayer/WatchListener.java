package app.carplayer;

import androidx.wear.tiles.TileService;

import com.google.android.gms.wearable.MessageEvent;
import com.google.android.gms.wearable.WearableListenerService;

import java.nio.charset.StandardCharsets;

/** The phone sent what's playing ("1\ntitle\nartist"): keep it for the tile and redraw it. */
public class WatchListener extends WearableListenerService {
    @Override
    public void onMessageReceived(MessageEvent e) {
        if (!"/snowbeat/now".equals(e.getPath())) return;
        getSharedPreferences("now", MODE_PRIVATE).edit().putString("now", new String(e.getData(), StandardCharsets.UTF_8)).apply();
        TileService.getUpdater(this).requestUpdate(SnowTile.class);
    }
}
