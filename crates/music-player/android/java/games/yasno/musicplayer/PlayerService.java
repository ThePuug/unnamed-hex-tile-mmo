package games.yasno.musicplayer;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.pm.ServiceInfo;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.drawable.Drawable;
import android.graphics.drawable.Icon;
import android.media.AudioAttributes;
import android.media.AudioFocusRequest;
import android.media.AudioManager;
import android.media.MediaMetadata;
import android.media.session.MediaSession;
import android.media.session.PlaybackState;
import android.os.Build;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;
import android.os.PowerManager;
import android.os.SystemClock;
import android.util.Log;

/**
 * Keeps the program running while it plays with its window away, which the
 * system would otherwise stop within a minute, and shows what plays on the
 * lock screen and in the shade, whose controls and a pair of headphones' it
 * passes to the library. It lives from the first play until a while after a
 * pause. All of it is on the main thread.
 */
public final class PlayerService extends Service {
    /** What a play is doing, as `session.rs` counts it. */
    private static final int PAUSED = 0, PLAYING = 1, COMPOSING = 2;

    /** How long paused before the program may be stopped, milliseconds. */
    private static final long IDLE = 10 * 60 * 1000;

    private static final String CHANNEL = "playing", ASK = "ask";
    private static final int NOTE = 1;

    private static PlayerService running;

    /** What was last said of the play, and when. */
    private static String name = "", band = "";
    private static long length, at, since;
    private static int state = PAUSED;

    static void told(Context program, String name, String band, long length, long at, int state) {
        PlayerService.name = name;
        PlayerService.band = band;
        PlayerService.length = length;
        PlayerService.at = at;
        PlayerService.state = state;
        since = SystemClock.elapsedRealtime();
        if (running != null) {
            running.show();
        } else if (state != PAUSED) {
            try {
                program.startForegroundService(new Intent(program, PlayerService.class));
            } catch (IllegalStateException e) {
                // The system lets one start only from the screen.
                Log.w("music-player", "cannot play on in the background", e);
            }
        }
    }

    private final Handler main = new Handler(Looper.getMainLooper());
    private final Runnable idle = this::stopSelf;
    private MediaSession session;
    private AudioManager audio;
    private AudioFocusRequest focus;
    /** Whether the sound is the player's to make. */
    private boolean focused;
    /** Whether it was paused for something that will pass, as a call. */
    private boolean interrupted;
    private PowerManager.WakeLock awake;
    private Bitmap art;

    /** The headphones were pulled out: nobody means the room to hear it. */
    private final BroadcastReceiver noisy = new BroadcastReceiver() {
        @Override
        public void onReceive(Context c, Intent i) {
            PlayerActivity.ask(PlayerActivity.PAUSE, 0);
        }
    };

    @Override
    public void onCreate() {
        running = this;
        audio = getSystemService(AudioManager.class);
        AudioAttributes music = new AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).setContentType(AudioAttributes.CONTENT_TYPE_MUSIC).build();
        focus = new AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN).setAudioAttributes(music).setOnAudioFocusChangeListener(this::heard, main).build();
        // A play is composed with the screen out, when nothing else keeps
        // the processor running.
        awake = getSystemService(PowerManager.class).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "music-player:playing");
        awake.setReferenceCounted(false);
        registerReceiver(noisy, new IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY));
        getSystemService(NotificationManager.class).createNotificationChannel(new NotificationChannel(CHANNEL, "What plays", NotificationManager.IMPORTANCE_LOW));

        Drawable d = getDrawable(R.drawable.art);
        art = Bitmap.createBitmap(512, 512, Bitmap.Config.ARGB_8888);
        d.setBounds(0, 0, 512, 512);
        d.draw(new Canvas(art));

        session = new MediaSession(this, "Music Player");
        session.setCallback(new MediaSession.Callback() {
            @Override
            public void onPlay() {
                asked(PlayerActivity.PLAY, 0);
            }

            @Override
            public void onPause() {
                asked(PlayerActivity.PAUSE, 0);
            }

            @Override
            public void onStop() {
                asked(PlayerActivity.PAUSE, 0);
            }

            @Override
            public void onSkipToNext() {
                asked(PlayerActivity.NEXT, 0);
            }

            @Override
            public void onSkipToPrevious() {
                asked(PlayerActivity.PREVIOUS, 0);
            }

            @Override
            public void onSeekTo(long to) {
                asked(PlayerActivity.SEEK, to);
            }
        }, main);
        session.setSessionActivity(window());
        session.setActive(true);
    }

    @Override
    public int onStartCommand(Intent i, int flags, int id) {
        show();
        if (i != null && i.hasExtra(ASK)) {
            asked(i.getIntExtra(ASK, 0), 0);
        }
        return START_NOT_STICKY;
    }

    @Override
    public void onDestroy() {
        running = null;
        main.removeCallbacks(idle);
        unregisterReceiver(noisy);
        audio.abandonAudioFocusRequest(focus);
        awake.release();
        session.release();
    }

    @Override
    public IBinder onBind(Intent i) {
        return null;
    }

    /** The listener asked: what was interrupted is theirs to say now. */
    private void asked(int what, long to) {
        interrupted = false;
        PlayerActivity.ask(what, to);
    }

    /** Another program took the sound, or gave it back. */
    private void heard(int change) {
        switch (change) {
            case AudioManager.AUDIOFOCUS_GAIN:
                focused = true;
                if (interrupted) {
                    asked(PlayerActivity.PLAY, 0);
                }
                break;
            case AudioManager.AUDIOFOCUS_LOSS_TRANSIENT:
                interrupted = state != PAUSED;
                PlayerActivity.ask(PlayerActivity.PAUSE, 0);
                break;
            case AudioManager.AUDIOFOCUS_LOSS:
                focused = false;
                PlayerActivity.ask(PlayerActivity.PAUSE, 0);
                break;
            default:
                // The system turns the music down under a word or two.
        }
    }

    /** Shows the play as last told. */
    private void show() {
        boolean on = state != PAUSED;
        main.removeCallbacks(idle);
        if (on) {
            interrupted = false;
            awake.acquire();
            if (!focused) {
                focused = audio.requestAudioFocus(focus) == AudioManager.AUDIOFOCUS_REQUEST_GRANTED;
                if (!focused) {
                    // In a call.
                    PlayerActivity.ask(PlayerActivity.PAUSE, 0);
                }
            }
        } else {
            awake.release();
            if (focused && !interrupted) {
                audio.abandonAudioFocusRequest(focus);
                focused = false;
            }
            main.postDelayed(idle, IDLE);
        }

        session.setMetadata(new MediaMetadata.Builder()
                .putString(MediaMetadata.METADATA_KEY_TITLE, name)
                .putString(MediaMetadata.METADATA_KEY_ARTIST, band)
                .putLong(MediaMetadata.METADATA_KEY_DURATION, length > 0 ? length : -1)
                .putBitmap(MediaMetadata.METADATA_KEY_ART, art)
                .build());
        int now = state == PLAYING ? PlaybackState.STATE_PLAYING : on ? PlaybackState.STATE_BUFFERING : PlaybackState.STATE_PAUSED;
        session.setPlaybackState(new PlaybackState.Builder()
                .setActions(PlaybackState.ACTION_PLAY | PlaybackState.ACTION_PAUSE | PlaybackState.ACTION_PLAY_PAUSE | PlaybackState.ACTION_STOP
                        | PlaybackState.ACTION_SKIP_TO_NEXT | PlaybackState.ACTION_SKIP_TO_PREVIOUS | PlaybackState.ACTION_SEEK_TO)
                .setState(now, at, state == PLAYING ? 1 : 0, since)
                .build());

        Notification note = new Notification.Builder(this, CHANNEL)
                .setSmallIcon(R.drawable.note)
                .setContentTitle(name)
                .setContentText(band)
                .setLargeIcon(art)
                .setContentIntent(window())
                .setVisibility(Notification.VISIBILITY_PUBLIC)
                .setOngoing(on)
                .setShowWhen(false)
                .addAction(action(android.R.drawable.ic_media_previous, "Previous", PlayerActivity.PREVIOUS))
                .addAction(on ? action(android.R.drawable.ic_media_pause, "Pause", PlayerActivity.PAUSE) : action(android.R.drawable.ic_media_play, "Play", PlayerActivity.PLAY))
                .addAction(action(android.R.drawable.ic_media_next, "Next", PlayerActivity.NEXT))
                .setStyle(new Notification.MediaStyle().setMediaSession(session.getSessionToken()).setShowActionsInCompactView(0, 1, 2))
                .build();
        // Paused, it stays in the foreground until it ends: once out of it,
        // it could be put back only from the screen, and not from the lock
        // screen's own button.
        if (Build.VERSION.SDK_INT >= 29) {
            startForeground(NOTE, note, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK);
        } else {
            startForeground(NOTE, note);
        }
    }

    private PendingIntent window() {
        return PendingIntent.getActivity(this, 0, new Intent(this, PlayerActivity.class), PendingIntent.FLAG_IMMUTABLE);
    }

    private Notification.Action action(int icon, String title, int what) {
        Intent i = new Intent(this, PlayerService.class).putExtra(ASK, what);
        PendingIntent p = PendingIntent.getService(this, 1 + what, i, PendingIntent.FLAG_IMMUTABLE);
        return new Notification.Action.Builder(Icon.createWithResource(this, icon), title, p).build();
    }
}
