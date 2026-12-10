package app.carplayer;

import android.content.Intent;
import android.media.session.PlaybackState;
import android.service.quicksettings.Tile;
import android.service.quicksettings.TileService;
import android.view.KeyEvent;

/** Quick Settings tile: lit while playing; a tap plays or pauses through the same path as a headset button. */
public class PlayerTile extends TileService {
    @Override
    public void onStartListening() {
        Tile t = getQsTile();
        if (t == null) return;
        boolean playing = PlaybackService.lastState == PlaybackState.STATE_PLAYING;
        t.setState(playing ? Tile.STATE_ACTIVE : Tile.STATE_INACTIVE);
        t.setSubtitle(playing ? "Playing" : "Paused");
        t.updateTile();
    }

    @Override
    public void onClick() {
        boolean playing = PlaybackService.lastState == PlaybackState.STATE_PLAYING;
        int code = playing ? KeyEvent.KEYCODE_MEDIA_PAUSE : KeyEvent.KEYCODE_MEDIA_PLAY;
        Intent i = new Intent(this, PlaybackService.class)
            .setAction(PlaybackService.MEDIA_BUTTON)
            .putExtra(Intent.EXTRA_KEY_EVENT, new KeyEvent(KeyEvent.ACTION_DOWN, code));
        startForegroundService(i);
    }
}
