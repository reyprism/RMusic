<h3 align="center">
  <img src="assets/rmusic.png" width="60" align="absmiddle" alt="">
  <img src="docs/design/wordmark.svg" width="156" align="absmiddle" alt="RMusic">
</h3>

<p align="center">
  <strong>用 Rust 开发的轻量级 Windows 任务栏音乐播放器</strong><br>
  播放本地音乐、飞牛音乐和 Navidrome 曲库。收起主窗口，在任务栏看同步歌词、切歌、收藏。
</p>

<p align="center">
  <a href="https://github.com/reyprism/RMusic/releases/download/v0.1.0/RMusic-v0.1.0-windows-x64-setup.exe"><strong>下载 Windows x64 安装版</strong></a> &nbsp;·&nbsp;
  <a href="https://github.com/reyprism/RMusic/releases/download/v0.1.0/RMusic-v0.1.0-windows-x64.zip">便携版 ZIP</a> &nbsp;·&nbsp;
  <a href="https://github.com/reyprism/RMusic/releases/latest">最新版及校验文件</a>
</p>

<p align="center">
  <a href="README.md">English</a> ·
  <a href="#-快速开始">上手</a> ·
  <a href="docs/guide.zh-CN.md#性能实测">性能实测</a> ·
  <a href="#-界面预览">截图</a> ·
  <a href="docs/guide.zh-CN.md">指南</a> ·
  <a href="CHANGELOG.md">更新日志</a> ·
  <a href="LICENSE">GPL-3.0</a>
</p>

<p align="center">
  <a href="docs/guide.zh-CN.md#性能实测"><img src="docs/design/performance.zh-CN.svg" width="100%" height="116" alt="迷你模式播放一首本地歌曲，平均独占 7.8 MiB 内存。测试队列里有 1,800 首歌，滚动时只需准备屏幕上和附近的 19 行。播放时采用局部刷新，进度条实时更新，歌曲列表不用跟着刷新。"></a>
</p>

<p align="center">
  <a href="docs/image/taskbar.png"><img src="docs/image/taskbar.png" width="514" alt="Windows 任务栏上的迷你播放器，显示同步歌词、切歌和收藏按钮"></a><br>
  <sub>收起主窗口释放内存，任务栏仍可看歌词、切歌。</sub>
</p>

<a href="docs/image/home.zh-CN.png"><img src="docs/image/home.zh-CN.png" width="100%" alt="RMusic 首页，展示专辑封面、同步歌词、音乐库入口和最近播放"></a>

### 🚀 快速开始

已在 **Windows 11 x64** 上验证，主窗口需要 [WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/)。Windows 10 22H2 x64 尚未实测。

安装版仅为当前用户安装，可从开始菜单打开。便携版请完整解压到可写目录，再运行 `rmusic.exe`。两个版本都支持[一键更新](docs/guide.zh-CN.md#版本更新)，也可[从源码运行](#-从源码运行)。

1. **添加本地音乐**　把歌曲或文件夹拖进主窗口即可播放，无需登录。
2. **连接服务器（可选）**　在 **设置 → 音乐服务器 → 添加服务器** 中选择飞牛音乐或 Navidrome。
3. **使用迷你播放器**　滚轮调音量，点封面回到曲库。拖动文字可停靠在任务栏两侧或悬浮在桌面。

### 📷 界面预览

<p align="center">
  <a href="docs/image/albums.zh-CN.png" title="专辑"><img src="docs/image/albums.zh-CN.png" width="48%" alt="专辑 · 专辑封面、歌手和歌曲数量"></a>&ensp;<a href="docs/image/artists.zh-CN.png" title="歌手"><img src="docs/image/artists.zh-CN.png" width="48%" alt="歌手 · 歌手头像、歌曲数和专辑数"></a><br>
  <a href="docs/image/search.zh-CN.png" title="搜索结果"><img src="docs/image/search.zh-CN.png" width="48%" alt="搜索结果 · 搜索匹配的歌手、专辑、缓存和远程歌曲"></a>&ensp;<a href="docs/image/settings.zh-CN.png" title="服务器与外观"><img src="docs/image/settings.zh-CN.png" width="48%" alt="服务器与外观 · 歌曲来源、服务器连接、界面语言和主题"></a>
</p>

<details>
<summary>🎤 <strong>播放详情</strong> · 点击任意一行同步歌词，跳到那一句。</summary>

<a href="docs/image/now-playing.png"><img src="docs/image/now-playing.png" width="100%" alt="播放详情中的专辑大图与随进度着色的歌词"></a>

</details>

<details>
<summary>⌨️ <strong>常用快捷键</strong></summary>

**主窗口**　<kbd>空格</kbd> 播放或暂停　<kbd>Ctrl + ← / →</kbd> 切歌　<kbd>Ctrl + K</kbd> 搜索

**全局**　<kbd>Ctrl + Alt + 空格</kbd> 播放或暂停　<kbd>Ctrl + Alt + ← / →</kbd> 切歌　<kbd>Ctrl + Alt + M</kbd> 显示或隐藏主窗口

全局快捷键默认关闭，可在 **设置 → 播放设置 → 全局快捷键** 中开启或改键。

</details>

### 🛠 从源码运行

安装 Node.js 22+、Rust stable（MSVC）、Visual Studio 的 **使用 C++ 的桌面开发** 工作负载和 Windows SDK。双击 [`dev.cmd`](dev.cmd)，或在项目目录运行以下命令。

```powershell
npm.cmd ci
npm.cmd run ui
cargo run --locked -- --full
```

把 `--full` 换成 `--mini` 可直接启动迷你模式。重新运行前，请先从托盘退出旧实例。

<p align="center">
  <a href="docs/guide.zh-CN.md#音乐服务器">连接服务器</a> ·
  <a href="docs/guide.zh-CN.md#离线缓存">离线缓存</a> ·
  <a href="docs/guide.zh-CN.md#开发与测试">开发与测试</a>
</p>

### 开源许可

RMusic 是独立开发的第三方客户端，采用 [GPL-3.0-only](LICENSE) 许可。发布包内附第三方依赖声明。截图中的音乐、封面和歌词归各自权利人所有，播放器不附带这些内容。
