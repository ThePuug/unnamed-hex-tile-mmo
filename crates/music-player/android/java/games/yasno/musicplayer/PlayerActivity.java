package games.yasno.musicplayer;

import android.app.NativeActivity;
import android.content.Context;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.view.WindowManager;
import android.window.OnBackInvokedDispatcher;

/**
 * The player's window, all of it drawn by the library, and where the library
 * and the system call each other. What the library calls it calls from a
 * thread of its own, and is done on the main one.
 */
public final class PlayerActivity extends NativeActivity {
    static {
        // NativeActivity opens the library too, but only this binds `ask`
        // and `back` to it.
        System.loadLibrary("music_player");
    }

    /** What `ask` asks for, as `session.rs` counts it. */
    static final int PLAY = 0, PAUSE = 1, NEXT = 2, PREVIOUS = 3, SEEK = 4;

    static native void ask(int what, long at);

    /** Whether the window goes back; where not, it is left. */
    static native boolean back();

    private static final Handler MAIN = new Handler(Looper.getMainLooper());
    private static Context program;
    private static PlayerActivity shown;

    @Override
    protected void onCreate(Bundle state) {
        program = getApplicationContext();
        shown = this;
        super.onCreate(state);
        // Older than this, the button goes to the library alone, which has
        // no name for it.
        if (Build.VERSION.SDK_INT >= 33) {
            Back.heed(this);
        }
    }

    @Override
    protected void onDestroy() {
        if (shown == this) {
            shown = null;
        }
        super.onDestroy();
    }

    /** The library says what plays, and where in it. */
    static void playing(String name, String band, long length, long at, int state) {
        MAIN.post(() -> PlayerService.told(program, name, band, length, at, state));
    }

    /** The library asks that the screen stay on, or no more. */
    static void awake(boolean on) {
        MAIN.post(() -> {
            if (shown == null) {
                return;
            }
            if (on) {
                shown.getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
            } else {
                shown.getWindow().clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
            }
        });
    }

    /** Apart, since an older system has not the classes it names. */
    private static final class Back {
        static void heed(PlayerActivity a) {
            a.getOnBackInvokedDispatcher().registerOnBackInvokedCallback(OnBackInvokedDispatcher.PRIORITY_DEFAULT, () -> {
                // Left and not ended: what plays goes on.
                if (!back()) {
                    a.moveTaskToBack(true);
                }
            });
        }
    }
}
