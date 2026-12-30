<h3 align="center">
  <img src="../assets/rmusic.png" width="36" alt="" align="absmiddle"> RMusic user guide
</h3>

<p align="center">
  <a href="../README.md">← RMusic</a> · <a href="guide.zh-CN.md">简体中文</a><br>
  <a href="#performance">Stats</a> · <a href="#music-servers">Servers</a> · <a href="#playback">Playback</a> · <a href="#offline-cache">Cache</a> · <a href="#development">Dev</a>
</p>

### Performance

**Single-track test in mini mode.** Closing or minimizing the main window [releases its WebView2 view](../src/app.rs). The native Rust mini player keeps showing lyrics. RMusic recreates the view when you reopen the library.

- **7.8 MiB** mean private working set (7.64–8.13 MiB).
- **60.3 MiB** mean total working set, including shared memory (60.02–60.94 MiB).

Tested on Windows 11 x64 (build 26300.9711) with React 19 and a Rust test build. A copy of the [hidden window test](../src/smoke.rs) extended the wait in mini mode to 8 seconds. The library held one local silent WAV with synced LRC lyrics. Each of three fresh processes was sampled once per second at seconds 1–7, giving 21 readings of `WorkingSetPrivate` and `WorkingSet`. These figures cover the main test process, including the test harness. Library size, artwork, codecs and open windows affect memory use.

**Queue and progress updates.** The production React bundle ran in headless Edge 152 at 1210 × 815 with 1,800 simulated tracks in both the library and queue.

- The [queue](../ui/QueueDrawer.jsx) renders visible rows plus a small buffer. In a 610 px high list, **19 rows** were mounted at each of five scroll positions from 0% to 100% in 25% steps.
- With the queue open on the Songs page, 120 simulated progress events advanced the clock from 0:00 to 0:12, one event per animation frame. A `MutationObserver` recorded **zero DOM changes** in the track list (100 loaded rows) and queue while the seek bar updated.

### Music servers

Open **Settings → Music servers → Add server**. Local playback works without an account.

- **Local files** · Drop songs or folders into the window. Place a matching `.lrc` or `.jpg` next to the song. RMusic also looks for `cover.jpg`, `folder.jpg` and `cover.png`.
- **fnOS Music** · Enter your FN ID and sign in through the official window. RMusic tries to restore your last session at startup. Choose **Switch account** to sign in as another user.
- **[Navidrome](https://navidrome.org/docs/developers/subsonic-api/)** · Enter the server URL, username and password. Keep any proxy path, as in `https://music.example.com/navidrome`. Leave out `/rest`. Listening history stays on this PC.

Use HTTPS for remote access. You can save multiple accounts and browse one server at a time alongside local files. **Settings → Library → Music sources** filters the library and search results without changing playback. Switching accounts removes the previous account’s songs from the queue and keeps local tracks.

### Playback

- **Keep music playing in the background** · Close or minimize the window. Click the mini player’s cover or double-click the tray icon to return. Use the tray menu to quit.
- **Move the mini player** · Drag its text to a taskbar edge or the desktop. Right-click to lock its position. Turn it off under **Settings → Mini player**.
- **Jump to a lyric** · Click a timed line on Home or in Now Playing. Scrolling pauses automatic tracking for four seconds. Synced lyrics depend on the file or server.
- **Reorder the queue** · Right-click a song to play it next or append it. Drag a queue handle or focus it and press ↑ or ↓. Shuffle shows the actual playing order.
- **Resume listening** · RMusic restores the queue and position paused. Windows lock pauses playback by default.
- **Customize the UI** · Choose the language, theme and accent under **Settings → Appearance**. Press Esc to cancel a color preview.

#### Playlists and deletion

Use **Select** to pick server tracks. Shift-click to select a range. The toolbar checkbox loads all matching pages. Click again during loading to stop. Filtering keeps earlier selections, including hidden ones.

> [!WARNING]
> **Delete permanently** removes original files from fnOS Music and affects every playlist that uses them. Check the active account and the complete selection before confirming. Only an fnOS Music administrator can delete supported originals.

Removing a song from a playlist keeps the file. RMusic clears the playback cache only after fnOS confirms the whole deletion. If the connection drops, refresh the library and check the files on the server before retrying.

### Offline cache

Open **Settings → Library → Playback cache** to see which songs are available offline. The default limit is **5 GiB** across accounts. Set it to zero to disable caching and clear eligible files.

- Only complete streams enter the cache. Seeking or skipping may interrupt a download.
- The oldest completed downloads leave first. Changing folders preserves the old cache. Clearing the cache leaves your original files intact.
- Settings, metadata and the queue live in `%LOCALAPPDATA%\RMusic`. Windows DPAPI protects each saved fnOS session or Navidrome password. Keep this folder private.
- **Disconnect** forgets the saved credential and stops automatic login. Removing a server also deletes its profile. Cached audio remains on disk.

### Updates

GitHub builds check for stable releases at startup. Disable this under **Settings → Updates** if you prefer. Click **Update and restart** to download the portable ZIP, verify its size, SHA-256 digest and executable version, save playback progress and restart. Both editions use this process. Keep the app in a writable folder and keep its name `rmusic.exe`.

The previous executable stays beside the player as `rmusic.previous.exe`. If replacement or process creation fails, RMusic attempts to restore the old files. For manual recovery, quit from the tray and reinstall or extract a [fresh ZIP](https://github.com/reyprism/RMusic/releases/latest). Settings and cache are kept separately in `%LOCALAPPDATA%\RMusic` by default. Uninstalling preserves them.

### Development

Follow [Build from source](../README.md#-build-from-source). The [React entry point](../ui/main.jsx) and [MobX store](../ui/player.mjs) communicate with [Rust](../src/panel.rs) through WebView2. After changing the UI, run `npm.cmd run ui` before recompiling. The [native mini player](../src/mini.rs) runs independently of the library window.

- `npm.cmd run test:ui` · UI bundle and JavaScript tests
- `npm.cmd test` · UI and Rust tests
- `npm.cmd run test:windows` · Also runs hidden WebView2, muted playback and taskbar tests
- `cargo clippy --locked --all-targets -- -D warnings` · Rust lint checks

The tests use temporary profiles and loopback servers. Windows Explorer must be running for taskbar tests. Verify real sign-in, playback, offline access and multi-monitor docking separately.

#### Publishing a release

The [Windows workflow](../.github/workflows/windows.yml) tests pull requests and branch pushes. Branch builds provide a portable ZIP, per-user installer and SHA-256 checksums under **Artifacts**. Local packaging requires PowerShell 7 and NSIS 3.11 or later. After `npm.cmd run ui`, run `cargo build --locked --release --target x86_64-pc-windows-msvc` and `./scripts/package.ps1`. Set `MAKENSIS` to the compiler path for a custom NSIS installation.

1. Update the Cargo and npm versions, lockfiles, both README download links and the changelog. Build the UI and run `cargo check` to refresh `Cargo.lock`.
2. Push the versioned commit and a matching `vX.Y.Z` tag. The workflow validates the tag, tests installation and removal and publishes both packages and checksums to **Releases**.

Local builds skip update checks unless you set `RMUSIC_REPOSITORY` to `owner/repository` at compile time.

**Platform plans** · A macOS menu bar player is planned. No macOS build or release date is available yet.
