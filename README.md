<h3 align="center">
  <img src="assets/rmusic.png" width="60" align="absmiddle" alt="">
  <img src="docs/design/wordmark.svg" width="156" align="absmiddle" alt="RMusic">
</h3>

<p align="center">
  <strong>A lightweight Windows taskbar music player built with Rust</strong><br>
  Play local files, fnOS Music and Navidrome with synced lyrics, even when the library window is closed.
</p>

<p align="center">
  <a href="https://github.com/reyprism/RMusic/releases/download/v0.1.0/RMusic-v0.1.0-windows-x64-setup.exe"><strong>Download for Windows x64</strong></a> &nbsp;·&nbsp;
  <a href="https://github.com/reyprism/RMusic/releases/download/v0.1.0/RMusic-v0.1.0-windows-x64.zip">Portable ZIP</a> &nbsp;·&nbsp;
  <a href="https://github.com/reyprism/RMusic/releases/latest">Latest release &amp; checksums</a>
</p>

<p align="center">
  <a href="README.zh-CN.md">简体中文</a> ·
  <a href="#-quick-start">Start</a> ·
  <a href="docs/guide.md#performance">Stats</a> ·
  <a href="#-screenshots">Gallery</a> ·
  <a href="docs/guide.md">Guide</a> ·
  <a href="CHANGELOG.md">Changelog</a> ·
  <a href="LICENSE">GPL-3.0</a>
</p>

<p align="center">
  <a href="docs/guide.md#performance"><img src="docs/design/performance.en.svg" width="100%" height="116" alt="The mini player averaged 7.8 MiB of private memory while playing one local song. With 1,800 songs in the test queue, RMusic needed just 19 rows at a time as we scrolled. Selective updates keep the progress bar moving without refreshing the song list."></a>
</p>

<p align="center">
  <a href="docs/image/taskbar.png"><img src="docs/image/taskbar.png" width="514" alt="Mini player on the Windows taskbar with a synced lyric and playback controls"></a><br>
  <sub>Close the main window to free up memory. Lyrics and controls stay on the taskbar.</sub>
</p>

<a href="docs/image/home.en.png"><img src="docs/image/home.en.png" width="100%" alt="RMusic Home with album art, synced lyrics, library shortcuts and recently played songs"></a>

### 🚀 Quick start

Tested on **Windows 11 x64**. The main window requires the [WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/). Windows 10 22H2 x64 is untested.

Run the installer for your Windows account, or extract the entire portable ZIP to a writable folder and run `rmusic.exe`. Both editions support [one-click updates](docs/guide.md#updates). You can also [build from source](#-build-from-source).

1. **Add local music.** Drop songs or folders into the window. No account required.
2. **Connect a server (optional).** Choose fnOS Music or Navidrome under **Settings → Music servers → Add server**.
3. **Use the mini player.** Scroll to adjust volume. Click the cover to reopen your library. Drag the text to either end of the taskbar or onto the desktop.

### 📷 Screenshots

<p align="center">
  <a href="docs/image/albums.en.png" title="Albums"><img src="docs/image/albums.en.png" width="48%" alt="Albums · Album covers with artist names and track counts"></a>&ensp;<a href="docs/image/artists.en.png" title="Artists"><img src="docs/image/artists.en.png" width="48%" alt="Artists · Artist portraits with song and album counts"></a><br>
  <a href="docs/image/search.en.png" title="Search results"><img src="docs/image/search.en.png" width="48%" alt="Search results · Matching artists, albums, cached songs and server tracks"></a>&ensp;<a href="docs/image/settings.en.png" title="Servers and appearance"><img src="docs/image/settings.en.png" width="48%" alt="Servers and appearance · Music sources, connected server, language and theme"></a>
</p>

<details>
<summary>🎤 <strong>Now playing</strong> · Click a synced lyric to jump to that line.</summary>

<a href="docs/image/now-playing.png"><img src="docs/image/now-playing.png" width="100%" alt="Now Playing with large album art and the current lyric highlighted"></a>

</details>

<details>
<summary>⌨️ <strong>Keyboard shortcuts</strong></summary>

**Main window**　<kbd>Space</kbd> Play or pause　<kbd>Ctrl + ← / →</kbd> Skip tracks　<kbd>Ctrl + K</kbd> Search

**Global defaults**　<kbd>Ctrl + Alt + Space</kbd> Play or pause　<kbd>Ctrl + Alt + ← / →</kbd> Skip tracks　<kbd>Ctrl + Alt + M</kbd> Toggle window

Enable or change global shortcuts under **Settings → Playback → Global shortcuts**.

</details>

### 🛠 Build from source

Install Node.js 22+, stable Rust (MSVC), Visual Studio Build Tools with **Desktop development with C++** and the Windows SDK. Run [`dev.cmd`](dev.cmd) or use PowerShell in the project folder.

```powershell
npm.cmd ci
npm.cmd run ui
cargo run --locked -- --full
```

Use `--mini` to start in the taskbar. Quit any running instance from the tray before relaunching.

<p align="center">
  <a href="docs/guide.md#music-servers">Server setup</a> ·
  <a href="docs/guide.md#offline-cache">Offline cache</a> ·
  <a href="docs/guide.md#development">Development and tests</a>
</p>

### License

RMusic is licensed under [GPL-3.0-only](LICENSE). Releases include third-party notices. The music, artwork and lyrics shown in screenshots belong to their respective owners and are not included in the player. RMusic is an independent client.
