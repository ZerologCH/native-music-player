package ch.zerolog.musicplayer;

import android.Manifest;
import android.app.Dialog;
import android.app.NativeActivity;
import android.content.ContentResolver;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.database.Cursor;
import android.graphics.Color;
import android.graphics.Typeface;
import android.media.AudioAttributes;
import android.media.AudioFocusRequest;
import android.media.AudioManager;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.provider.MediaStore;
import android.util.DisplayMetrics;
import android.util.Log;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.view.Window;
import android.view.WindowInsets;
import android.view.WindowManager;
import android.webkit.CookieManager;
import android.webkit.JavascriptInterface;
import android.webkit.PermissionRequest;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceRequest;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.TextView;

import org.json.JSONArray;
import org.json.JSONObject;

import java.io.File;
import java.io.FileOutputStream;
import java.nio.charset.StandardCharsets;

/**
 * ZeroLog Native Music Player v0.2.0 Android 16 (API 36) Host Activity.
 *
 * Keeps cold start pure Vulkan/Rust (<200 ms) — zero WebViews are allocated on startup.
 * Provides:
 * - Edge-to-edge display density & system-bar insets
 * - 1-click on-device WebView sign-in modal (YouTube Music / Spotify) with cookie extraction
 * - 1-click Chrome Custom Tab launcher for OAuth 2.0 PKCE (zerologmusic://callback)
 * - Lazy official embedded YouTube IFrame Player host (Song/Video toggle + playback state bridge)
 * - Sub-60 ms MediaStore audio library scanner
 */
public class MainActivity extends NativeActivity {
    private static final String TAG = "ZeroLogMusic";
    private static final int REQ_MEDIA_PERMISSION = 4201;
    private static volatile MainActivity activeInstance = null;

    private AudioManager audioManager;
    private AudioFocusRequest focusRequest;
    private boolean focusRequested = false;

    private volatile float cachedTopInsetDp = 34.0f;
    private volatile float cachedBottomInsetDp = 20.0f;
    private volatile float cachedDensity = 3.0f;

    // Lazy YouTube embedded player state (never allocated at startup)
    private WebView ytPlayerView = null;
    private FrameLayout ytOverlayHost = null;
    private volatile String ytCurrentVideoId = "";
    private volatile boolean ytIsPlaying = false;
    private volatile long ytPositionMs = 0L;
    private volatile long ytDurationMs = 0L;

    // Active 1-click login dialog
    private Dialog authDialog = null;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        activeInstance = this;
        Thread.setDefaultUncaughtExceptionHandler((thread, throwable) -> {
            Log.e(TAG, "Uncaught Java exception on thread " + thread.getName(), throwable);
            writeCrashLog("Java uncaught (" + thread.getName() + "): " + Log.getStackTraceString(throwable));
        });

        try {
            super.onCreate(savedInstanceState);
        } catch (Throwable t) {
            Log.e(TAG, "super.onCreate failed", t);
            writeCrashLog("super.onCreate failed: " + Log.getStackTraceString(t));
            throw t;
        }

        captureOAuthIntent(getIntent());
        updateDisplayMetricsAndInsets();

        Window window = getWindow();
        if (window != null) {
            try {
                window.addFlags(WindowManager.LayoutParams.FLAG_DRAWS_SYSTEM_BAR_BACKGROUNDS);
                if (Build.VERSION.SDK_INT < 35) {
                    window.setStatusBarColor(0xFF0A0A0A);
                    window.setNavigationBarColor(0xFF0A0A0A);
                }
            } catch (Throwable t) {
                Log.w(TAG, "System bar tint skipped: " + t.getMessage());
            }
        }
    }

    private void updateDisplayMetricsAndInsets() {
        try {
            DisplayMetrics dm = getResources().getDisplayMetrics();
            if (dm != null && dm.density > 0.5f) {
                cachedDensity = dm.density;
            }
            int resId = getResources().getIdentifier("status_bar_height", "dimen", "android");
            if (resId > 0) {
                cachedTopInsetDp = getResources().getDimensionPixelSize(resId) / cachedDensity;
            }
            int navId = getResources().getIdentifier("navigation_bar_height", "dimen", "android");
            if (navId > 0) {
                cachedBottomInsetDp = getResources().getDimensionPixelSize(navId) / cachedDensity;
            }

            View decor = getWindow() != null ? getWindow().getDecorView() : null;
            if (decor != null && Build.VERSION.SDK_INT >= 30) {
                decor.setOnApplyWindowInsetsListener((v, insets) -> {
                    try {
                        android.graphics.Insets sys = insets.getInsets(
                                WindowInsets.Type.statusBars()
                                        | WindowInsets.Type.navigationBars()
                                        | WindowInsets.Type.displayCutout());
                        if (cachedDensity > 0.5f) {
                            cachedTopInsetDp = Math.max(sys.top / cachedDensity, 24.0f);
                            cachedBottomInsetDp = Math.max(sys.bottom / cachedDensity, 12.0f);
                        }
                    } catch (Throwable ignored) {
                    }
                    return v.onApplyWindowInsets(insets);
                });
            }
        } catch (Throwable t) {
            Log.w(TAG, "Insets read skipped: " + t.getMessage());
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
                writePrivateFile("oauth_callback.txt", data.toString());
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
        if (ytPlayerView != null) {
            try {
                ytPlayerView.onResume();
            } catch (Throwable ignored) {
            }
        }
    }

    @Override
    protected void onDestroy() {
        if (authDialog != null) {
            try {
                authDialog.dismiss();
            } catch (Throwable ignored) {
            }
            authDialog = null;
        }
        if (ytPlayerView != null) {
            try {
                ytPlayerView.destroy();
            } catch (Throwable ignored) {
            }
            ytPlayerView = null;
        }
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

    @Override
    public void onRequestPermissionsResult(int requestCode, String[] permissions, int[] grantResults) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults);
        if (requestCode == REQ_MEDIA_PERMISSION
                && grantResults != null
                && grantResults.length > 0
                && grantResults[0] == PackageManager.PERMISSION_GRANTED) {
            scanMediaStoreAudioInstance();
        }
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

    private void writePrivateFile(String filename, String content) {
        try {
            File dir = getFilesDir();
            if (dir != null) {
                File tmp = new File(dir, filename + ".tmp");
                File out = new File(dir, filename);
                try (FileOutputStream fos = new FileOutputStream(tmp, false)) {
                    fos.write(content.getBytes(StandardCharsets.UTF_8));
                    fos.getFD().sync();
                }
                if (!tmp.renameTo(out)) {
                    try (FileOutputStream fos = new FileOutputStream(out, false)) {
                        fos.write(content.getBytes(StandardCharsets.UTF_8));
                    }
                    //noinspection ResultOfMethodCallIgnored
                    tmp.delete();
                }
            }
        } catch (Throwable t) {
            Log.w(TAG, "writePrivateFile(" + filename + ") failed: " + t.getMessage());
        }
    }

    private void writeCrashLog(String text) {
        writePrivateFile("last_java_crash.txt", text);
    }

    private static String extractCookieValue(String cookieHeader, String name) {
        if (cookieHeader == null || name == null) return null;
        String[] parts = cookieHeader.split(";");
        for (String p : parts) {
            String trimmed = p.trim();
            int eq = trimmed.indexOf('=');
            if (eq > 0 && trimmed.substring(0, eq).trim().equals(name)) {
                return trimmed.substring(eq + 1).trim();
            }
        }
        return null;
    }

    // =========================================================================
    // JNI Instance Methods called from Rust (zero-panic, UI-thread safe)
    // =========================================================================

    public float getTopInsetDpInstance() {
        return cachedTopInsetDp;
    }

    public float getBottomInsetDpInstance() {
        return cachedBottomInsetDp;
    }

    public float getDensityInstance() {
        return cachedDensity;
    }

    public void requestAudioPermissionInstance() {
        runOnUiThread(() -> {
            try {
                String perm = (Build.VERSION.SDK_INT >= 33)
                        ? Manifest.permission.READ_MEDIA_AUDIO
                        : Manifest.permission.READ_EXTERNAL_STORAGE;
                if (checkSelfPermission(perm) != PackageManager.PERMISSION_GRANTED) {
                    requestPermissions(new String[]{perm}, REQ_MEDIA_PERMISSION);
                } else {
                    scanMediaStoreAudioInstance();
                }
            } catch (Throwable t) {
                Log.w(TAG, "Permission request skipped: " + t.getMessage());
            }
        });
    }

    public void scanMediaStoreAudioInstance() {
        new Thread(() -> {
            try {
                ContentResolver cr = getContentResolver();
                if (cr == null) return;
                String[] proj = new String[]{
                        MediaStore.Audio.Media._ID,
                        MediaStore.Audio.Media.TITLE,
                        MediaStore.Audio.Media.ARTIST,
                        MediaStore.Audio.Media.ALBUM,
                        MediaStore.Audio.Media.DURATION,
                        MediaStore.Audio.Media.DATA,
                        MediaStore.Audio.Media.MIME_TYPE,
                        MediaStore.Audio.Media.ALBUM_ID
                };
                String sel = MediaStore.Audio.Media.IS_MUSIC + "!= 0";
                String sort = MediaStore.Audio.Media.DATE_ADDED + " DESC";
                JSONArray arr = new JSONArray();
                try (Cursor c = cr.query(MediaStore.Audio.Media.EXTERNAL_CONTENT_URI, proj, sel, null, sort)) {
                    if (c != null) {
                        int iId = c.getColumnIndex(MediaStore.Audio.Media._ID);
                        int iTitle = c.getColumnIndex(MediaStore.Audio.Media.TITLE);
                        int iArtist = c.getColumnIndex(MediaStore.Audio.Media.ARTIST);
                        int iAlbum = c.getColumnIndex(MediaStore.Audio.Media.ALBUM);
                        int iDur = c.getColumnIndex(MediaStore.Audio.Media.DURATION);
                        int iData = c.getColumnIndex(MediaStore.Audio.Media.DATA);
                        int iMime = c.getColumnIndex(MediaStore.Audio.Media.MIME_TYPE);
                        int count = 0;
                        while (c.moveToNext() && count < 4000) {
                            String path = iData >= 0 ? c.getString(iData) : "";
                            if (path == null || path.isEmpty()) continue;
                            JSONObject o = new JSONObject();
                            o.put("id", iId >= 0 ? String.valueOf(c.getLong(iId)) : String.valueOf(count));
                            o.put("title", iTitle >= 0 && c.getString(iTitle) != null ? c.getString(iTitle) : "Unknown");
                            o.put("artist", iArtist >= 0 && c.getString(iArtist) != null ? c.getString(iArtist) : "Unknown Artist");
                            o.put("album", iAlbum >= 0 && c.getString(iAlbum) != null ? c.getString(iAlbum) : "");
                            o.put("duration_ms", iDur >= 0 ? Math.max(0L, c.getLong(iDur)) : 0L);
                            o.put("path", path);
                            o.put("mime", iMime >= 0 && c.getString(iMime) != null ? c.getString(iMime) : "");
                            arr.put(o);
                            count++;
                        }
                    }
                }
                writePrivateFile("mediastore_tracks.json", arr.toString());
            } catch (Throwable t) {
                Log.w(TAG, "MediaStore scan failed: " + t.getMessage());
            }
        }, "nmp-mediastore-scan").start();
    }

    public void openExternalUrlInstance(String url) {
        if (url == null || !url.startsWith("https://")) {
            return;
        }
        runOnUiThread(() -> {
            try {
                Intent intent = new Intent(Intent.ACTION_VIEW, Uri.parse(url));
                // Hint Chrome Custom Tabs without needing androidx.browser dependency
                Bundle extras = new Bundle();
                extras.putBinder("android.support.customtabs.extra.SESSION", null);
                intent.putExtras(extras);
                intent.putExtra("android.support.customtabs.extra.TOOLBAR_COLOR", 0xFF121212);
                intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
                startActivity(intent);
            } catch (Throwable t) {
                Log.w(TAG, "openExternalUrl failed: " + t.getMessage());
            }
        });
    }

    /**
     * 1-Click on-device WebView Sign-In Modal for YouTube Music / Spotify.
     * Strips `; wv` from User-Agent so Google Sign-In works cleanly, extracts session cookies
     * on landing on the target host, flushes CookieManager, writes private JSON, and closes automatically.
     */
    public void openAuthWebViewInstance(String provider, String loginUrl, String targetHost) {
        if (loginUrl == null || !loginUrl.startsWith("https://")) {
            return;
        }
        runOnUiThread(() -> {
            try {
                if (authDialog != null) {
                    try {
                        authDialog.dismiss();
                    } catch (Throwable ignored) {
                    }
                }

                Dialog dialog = new Dialog(this, android.R.style.Theme_Black_NoTitleBar_Fullscreen);
                authDialog = dialog;

                LinearLayout root = new LinearLayout(this);
                root.setOrientation(LinearLayout.VERTICAL);
                root.setBackgroundColor(Color.parseColor("#121212"));

                // Minimalist dark top bar with provider label + Close button
                LinearLayout topBar = new LinearLayout(this);
                topBar.setOrientation(LinearLayout.HORIZONTAL);
                topBar.setGravity(Gravity.CENTER_VERTICAL);
                int padH = (int) (16 * cachedDensity);
                int padV = (int) (12 * cachedDensity);
                int topPad = (int) (Math.max(cachedTopInsetDp, 28.0f) * cachedDensity);
                topBar.setPadding(padH, topPad, padH, padV);
                topBar.setBackgroundColor(Color.parseColor("#181818"));

                TextView title = new TextView(this);
                title.setText("youtube_music".equals(provider)
                        ? "Mit YouTube Music anmelden"
                        : "Mit Spotify anmelden");
                title.setTextColor(Color.WHITE);
                title.setTextSize(16.0f);
                title.setTypeface(Typeface.DEFAULT_BOLD);
                LinearLayout.LayoutParams titleLp = new LinearLayout.LayoutParams(
                        0, ViewGroup.LayoutParams.WRAP_CONTENT, 1.0f);
                topBar.addView(title, titleLp);

                TextView closeBtn = new TextView(this);
                closeBtn.setText("Schliessen");
                closeBtn.setTextColor(Color.parseColor("#B3B3B3"));
                closeBtn.setTextSize(14.0f);
                closeBtn.setPadding((int) (12 * cachedDensity), (int) (6 * cachedDensity), 0, (int) (6 * cachedDensity));
                closeBtn.setOnClickListener(v -> {
                    try {
                        dialog.dismiss();
                    } catch (Throwable ignored) {
                    }
                });
                topBar.addView(closeBtn);
                root.addView(topBar, new LinearLayout.LayoutParams(
                        ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));

                WebView wv = new WebView(this);
                WebSettings ws = wv.getSettings();
                ws.setJavaScriptEnabled(true);
                ws.setDomStorageEnabled(true);
                ws.setDatabaseEnabled(true);
                String ua = ws.getUserAgentString();
                if (ua != null) {
                    ua = ua.replace("; wv", "").replace("Version/4.0 ", "");
                    ws.setUserAgentString(ua);
                }

                CookieManager cm = CookieManager.getInstance();
                cm.setAcceptCookie(true);
                cm.setAcceptThirdPartyCookies(wv, true);

                final boolean[] completed = new boolean[]{false};

                Runnable checkSession = () -> {
                    if (completed[0]) return;
                    try {
                        if ("youtube_music".equals(provider)) {
                            String cookies = cm.getCookie("https://music.youtube.com");
                            if (cookies != null) {
                                String sapisid = extractCookieValue(cookies, "SAPISID");
                                if (sapisid == null || sapisid.isEmpty()) {
                                    sapisid = extractCookieValue(cookies, "__Secure-3PAPISID");
                                }
                                if (sapisid != null && !sapisid.isEmpty()) {
                                    completed[0] = true;
                                    cm.flush();
                                    JSONObject payload = new JSONObject();
                                    payload.put("cookie", cookies);
                                    payload.put("sapisid", sapisid);
                                    payload.put("auth_user", "0");
                                    payload.put("ts", System.currentTimeMillis());
                                    writePrivateFile("ytm_session.json", payload.toString());
                                    wv.post(() -> {
                                        try {
                                            dialog.dismiss();
                                        } catch (Throwable ignored) {
                                        }
                                    });
                                }
                            }
                        } else if ("spotify".equals(provider)) {
                            String cookies = cm.getCookie("https://open.spotify.com");
                            if (cookies != null) {
                                String spDc = extractCookieValue(cookies, "sp_dc");
                                if (spDc != null && !spDc.isEmpty()) {
                                    completed[0] = true;
                                    cm.flush();
                                    JSONObject payload = new JSONObject();
                                    payload.put("cookie", cookies);
                                    payload.put("sp_dc", spDc);
                                    payload.put("ts", System.currentTimeMillis());
                                    writePrivateFile("spotify_web_session.json", payload.toString());
                                    wv.post(() -> {
                                        try {
                                            dialog.dismiss();
                                        } catch (Throwable ignored) {
                                        }
                                    });
                                }
                            }
                        }
                    } catch (Throwable t) {
                        Log.w(TAG, "Auth cookie check skipped: " + t.getMessage());
                    }
                };

                wv.setWebViewClient(new WebViewClient() {
                    @Override
                    public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
                        Uri u = request != null ? request.getUrl() : null;
                        if (u != null && "zerologmusic".equalsIgnoreCase(u.getScheme())) {
                            writePrivateFile("oauth_callback.txt", u.toString());
                            completed[0] = true;
                            try {
                                dialog.dismiss();
                            } catch (Throwable ignored) {
                            }
                            return true;
                        }
                        return false;
                    }

                    @Override
                    public void onPageFinished(WebView view, String url) {
                        super.onPageFinished(view, url);
                        if (url != null && (targetHost == null || targetHost.isEmpty() || url.contains(targetHost))) {
                            checkSession.run();
                        }
                    }
                });

                root.addView(wv, new LinearLayout.LayoutParams(
                        ViewGroup.LayoutParams.MATCH_PARENT, 0, 1.0f));
                dialog.setContentView(root);
                dialog.setOnDismissListener(d -> {
                    try {
                        wv.stopLoading();
                        wv.destroy();
                    } catch (Throwable ignored) {
                    }
                    if (authDialog == dialog) {
                        authDialog = null;
                    }
                });
                dialog.show();
                wv.loadUrl(loginUrl);
            } catch (Throwable t) {
                Log.e(TAG, "openAuthWebView failed", t);
            }
        });
    }

    public void clearProviderCookiesInstance() {
        runOnUiThread(() -> {
            try {
                CookieManager cm = CookieManager.getInstance();
                cm.removeAllCookies(null);
                cm.flush();
            } catch (Throwable ignored) {
            }
        });
    }

    // =========================================================================
    // Lazy Official Embedded YouTube IFrame Player Host (0 ms startup impact)
    // =========================================================================

    private void ensureYtPlayerHost() {
        if (ytPlayerView != null) return;
        try {
            ViewGroup content = findViewById(android.R.id.content);
            if (content == null) return;

            ytOverlayHost = new FrameLayout(this);
            ytOverlayHost.setBackgroundColor(Color.BLACK);
            ytOverlayHost.setVisibility(View.INVISIBLE);

            WebView wv = new WebView(this);
            WebSettings ws = wv.getSettings();
            ws.setJavaScriptEnabled(true);
            ws.setDomStorageEnabled(true);
            ws.setMediaPlaybackRequiresUserGesture(false);
            String ua = ws.getUserAgentString();
            if (ua != null) {
                ws.setUserAgentString(ua.replace("; wv", ""));
            }

            CookieManager cm = CookieManager.getInstance();
            cm.setAcceptCookie(true);
            cm.setAcceptThirdPartyCookies(wv, true);

            wv.addJavascriptInterface(new Object() {
                @JavascriptInterface
                public void onState(boolean playing, long posMs, long durMs) {
                    ytIsPlaying = playing;
                    ytPositionMs = Math.max(0L, posMs);
                    ytDurationMs = Math.max(0L, durMs);
                    try {
                        JSONObject o = new JSONObject();
                        o.put("video_id", ytCurrentVideoId);
                        o.put("playing", ytIsPlaying);
                        o.put("position_ms", ytPositionMs);
                        o.put("duration_ms", ytDurationMs);
                        writePrivateFile("yt_player_state.json", o.toString());
                    } catch (Throwable ignored) {
                    }
                }
            }, "NmpBridge");

            wv.setWebChromeClient(new WebChromeClient() {
                @Override
                public void onPermissionRequest(PermissionRequest request) {
                    try {
                        request.grant(request.getResources());
                    } catch (Throwable ignored) {
                    }
                }
            });
            wv.setWebViewClient(new WebViewClient());

            ytOverlayHost.addView(wv, new FrameLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));

            int initSize = (int) (240 * cachedDensity);
            FrameLayout.LayoutParams lp = new FrameLayout.LayoutParams(initSize, initSize);
            lp.gravity = Gravity.TOP | Gravity.CENTER_HORIZONTAL;
            lp.topMargin = (int) (120 * cachedDensity);
            content.addView(ytOverlayHost, lp);
            ytPlayerView = wv;
        } catch (Throwable t) {
            Log.e(TAG, "ensureYtPlayerHost failed", t);
        }
    }

    public void ytPlayVideoInstance(String videoId) {
        if (videoId == null || videoId.isEmpty()) return;
        // Strict videoId sanitization (alphanumeric, -, _)
        for (int i = 0; i < videoId.length(); i++) {
            char c = videoId.charAt(i);
            if (!Character.isLetterOrDigit(c) && c != '-' && c != '_') {
                return;
            }
        }
        runOnUiThread(() -> {
            try {
                requestMediaAudioFocus();
                ensureYtPlayerHost();
                if (ytPlayerView == null) return;
                ytCurrentVideoId = videoId;
                ytIsPlaying = true;
                ytPositionMs = 0L;
                ytDurationMs = 0L;
                String html = "<!doctype html><html><head><meta name='viewport' content='width=device-width,initial-scale=1'>"
                        + "<style>html,body,#p{margin:0;padding:0;width:100%;height:100%;background:#030303;overflow:hidden;}</style>"
                        + "</head><body><div id='p'></div><script>"
                        + "var tag=document.createElement('script');tag.src='https://www.youtube.com/iframe_api';document.head.appendChild(tag);"
                        + "var player=null;"
                        + "function onYouTubeIframeAPIReady(){"
                        + "player=new YT.Player('p',{width:'100%',height:'100%',videoId:'" + videoId + "',"
                        + "playerVars:{autoplay:1,playsinline:1,controls:0,rel:0,modestbranding:1,origin:'https://music.youtube.com'},"
                        + "events:{onReady:function(e){try{e.target.playVideo();}catch(_){}},"
                        + "onStateChange:function(e){report();}}});"
                        + "setInterval(report, 400);"
                        + "}"
                        + "function report(){if(!player||!player.getPlayerState)return;"
                        + "var st=player.getPlayerState();"
                        + "var playing=(st===1||st===3);"
                        + "var pos=Math.floor((player.getCurrentTime?player.getCurrentTime():0)*1000);"
                        + "var dur=Math.floor((player.getDuration?player.getDuration():0)*1000);"
                        + "try{NmpBridge.onState(playing,pos,dur);}catch(_){}}"
                        + "function nmpSetPlay(p){if(!player)return;try{if(p)player.playVideo();else player.pauseVideo();report();}catch(_){}}"
                        + "function nmpSeekMs(ms){if(!player)return;try{player.seekTo(ms/1000.0,true);report();}catch(_){}}"
                        + "function nmpStop(){if(!player)return;try{player.stopVideo();report();}catch(_){}}"
                        + "</script></body></html>";
                ytPlayerView.loadDataWithBaseURL("https://music.youtube.com/", html, "text/html", "utf-8", null);
            } catch (Throwable t) {
                Log.e(TAG, "ytPlayVideo failed", t);
            }
        });
    }

    public void ytSetPlayingInstance(boolean playing) {
        runOnUiThread(() -> {
            if (ytPlayerView != null) {
                try {
                    ytPlayerView.evaluateJavascript("nmpSetPlay(" + (playing ? "true" : "false") + ");", null);
                } catch (Throwable ignored) {
                }
            }
        });
    }

    public void ytSeekMsInstance(long posMs) {
        runOnUiThread(() -> {
            if (ytPlayerView != null) {
                try {
                    ytPlayerView.evaluateJavascript("nmpSeekMs(" + Math.max(0L, posMs) + ");", null);
                } catch (Throwable ignored) {
                }
            }
        });
    }

    public void ytStopInstance() {
        runOnUiThread(() -> {
            ytIsPlaying = false;
            ytCurrentVideoId = "";
            if (ytOverlayHost != null) {
                ytOverlayHost.setVisibility(View.INVISIBLE);
            }
            if (ytPlayerView != null) {
                try {
                    ytPlayerView.evaluateJavascript("nmpStop();", null);
                    ytPlayerView.loadUrl("about:blank");
                } catch (Throwable ignored) {
                }
            }
        });
    }

    /**
     * Positions or hides the official YouTube embedded video surface (used for YT Music Song/Video toggle).
     */
    public void ytSetVideoBoxInstance(boolean visible, int leftPx, int topPx, int widthPx, int heightPx) {
        runOnUiThread(() -> {
            if (ytOverlayHost == null) return;
            try {
                if (visible && widthPx >= 200 && heightPx >= 200) {
                    FrameLayout.LayoutParams lp = new FrameLayout.LayoutParams(widthPx, heightPx);
                    lp.gravity = Gravity.TOP | Gravity.START;
                    lp.leftMargin = Math.max(0, leftPx);
                    lp.topMargin = Math.max(0, topPx);
                    ytOverlayHost.setLayoutParams(lp);
                    ytOverlayHost.setAlpha(1.0f);
                    ytOverlayHost.setVisibility(View.VISIBLE);
                    ytOverlayHost.bringToFront();
                } else {
                    // Keep attached with minimal footprint while playing audio in Song mode
                    ytOverlayHost.setAlpha(0.01f);
                    ytOverlayHost.setVisibility(View.INVISIBLE);
                }
            } catch (Throwable ignored) {
            }
        });
    }

    public static void requestAudioPermission() {
        MainActivity act = activeInstance;
        if (act != null) act.requestAudioPermissionInstance();
    }

    public static void openExternalUrl(String url) {
        MainActivity act = activeInstance;
        if (act != null) act.openExternalUrlInstance(url);
    }
}
