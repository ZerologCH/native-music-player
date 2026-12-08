package ch.zerolog.musicplayer;

import android.Manifest;
import android.app.NativeActivity;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.media.AudioAttributes;
import android.media.AudioFocusRequest;
import android.media.AudioManager;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.util.Log;
import android.view.Window;
import android.view.WindowManager;

import java.io.File;
import java.io.FileOutputStream;
import java.nio.charset.StandardCharsets;

public class MainActivity extends NativeActivity {
    private static final String TAG = "ZeroLogMusic";
    private static final int REQ_MEDIA_PERMISSION = 4201;
    private static volatile MainActivity activeInstance = null;
    private AudioManager audioManager;
    private AudioFocusRequest focusRequest;
    private boolean focusRequested = false;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        final Thread.UncaughtExceptionHandler previous = Thread.getDefaultUncaughtExceptionHandler();
        Thread.setDefaultUncaughtExceptionHandler((thread, throwable) -> {
            Log.e(TAG, "Uncaught Java exception on thread " + thread.getName(), throwable);
            writeCrashLog("Java uncaught on " + thread.getName() + ": " + Log.getStackTraceString(throwable));
            if (previous != null) {
                previous.uncaughtException(thread, throwable);
            }
        });

        super.onCreate(savedInstanceState);
        activeInstance = this;
        captureOAuthIntent(getIntent());

        if (Build.VERSION.SDK_INT < 35) {
            try {
                Window window = getWindow();
                if (window != null) {
                    window.addFlags(WindowManager.LayoutParams.FLAG_DRAWS_SYSTEM_BAR_BACKGROUNDS);
                    window.setStatusBarColor(0xFF0B0D11);
                    window.setNavigationBarColor(0xFF0B0D11);
                }
            } catch (Throwable t) {
                Log.w(TAG, "System bar tint skipped: " + t.getMessage());
            }
        }
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        setIntent(intent);
        captureOAuthIntent(intent);
    }

    private void captureOAuthIntent(Intent intent) {
        try {
            if (intent == null) return;
            Uri data = intent.getData();
            if (data != null && "zerologmusic".equalsIgnoreCase(data.getScheme())) {
                File dir = getFilesDir();
                if (dir != null) {
                    File out = new File(dir, "oauth_callback.txt");
                    try (FileOutputStream fos = new FileOutputStream(out, false)) {
                        fos.write(data.toString().getBytes(StandardCharsets.UTF_8));
                    }
                }
            }
        } catch (Throwable t) {
            Log.w(TAG, "OAuth intent capture skipped: " + t.getMessage());
        }
    }

    @Override
    protected void onResume() {
        super.onResume();
        activeInstance = this;
        if (!focusRequested) {
            focusRequested = true;
            requestMediaAudioFocus();
        }
    }

    @Override
    protected void onDestroy() {
        if (audioManager != null && focusRequest != null && Build.VERSION.SDK_INT >= 26) {
            try {
                audioManager.abandonAudioFocusRequest(focusRequest);
            } catch (Throwable ignored) {
            }
        }
        focusRequested = false;
        if (activeInstance == this) {
            activeInstance = null;
        }
        super.onDestroy();
    }

    private void requestMediaAudioFocus() {
        try {
            audioManager = (AudioManager) getSystemService(Context.AUDIO_SERVICE);
            if (audioManager != null && Build.VERSION.SDK_INT >= 26) {
                AudioAttributes attrs = new AudioAttributes.Builder()
                        .setUsage(AudioAttributes.USAGE_MEDIA)
                        .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
                        .build();
                focusRequest = new AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
                        .setAudioAttributes(attrs)
                        .setAcceptsDelayedFocusGain(true)
                        .setOnAudioFocusChangeListener(change -> {})
                        .build();
                audioManager.requestAudioFocus(focusRequest);
            }
        } catch (Throwable t) {
            Log.w(TAG, "Audio focus request skipped: " + t.getMessage());
        }
    }

    private void writeCrashLog(String text) {
        try {
            File dir = getFilesDir();
            if (dir != null) {
                File out = new File(dir, "last_java_crash.txt");
                try (FileOutputStream fos = new FileOutputStream(out, false)) {
                    fos.write(text.getBytes(StandardCharsets.UTF_8));
                }
            }
        } catch (Throwable ignored) {
        }
    }

    // Instance methods called safely via JNI on the NativeActivity object reference.
    public void requestAudioPermissionInstance() {
        runOnUiThread(() -> {
            try {
                String perm = (Build.VERSION.SDK_INT >= 33)
                        ? Manifest.permission.READ_MEDIA_AUDIO
                        : Manifest.permission.READ_EXTERNAL_STORAGE;
                if (checkSelfPermission(perm) != PackageManager.PERMISSION_GRANTED) {
                    requestPermissions(new String[]{perm}, REQ_MEDIA_PERMISSION);
                }
            } catch (Throwable t) {
                Log.w(TAG, "Permission request skipped: " + t.getMessage());
            }
        });
    }

    public void openExternalUrlInstance(String url) {
        if (url == null || !url.startsWith("https://")) {
            return;
        }
        runOnUiThread(() -> {
            try {
                Intent intent = new Intent(Intent.ACTION_VIEW, Uri.parse(url));
                intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
                startActivity(intent);
            } catch (Throwable t) {
                Log.w(TAG, "openExternalUrl failed: " + t.getMessage());
            }
        });
    }

    public static void requestAudioPermission() {
        MainActivity act = activeInstance;
        if (act != null) {
            act.requestAudioPermissionInstance();
        }
    }

    public static void openExternalUrl(String url) {
        MainActivity act = activeInstance;
        if (act != null) {
            act.openExternalUrlInstance(url);
        }
    }
}
