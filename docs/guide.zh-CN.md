<h3 align="center">
  <img src="../assets/rmusic.png" width="36" alt="" align="absmiddle"> RMusic 使用指南
</h3>

<p align="center">
  <a href="../README.zh-CN.md">← 返回首页</a> · <a href="guide.md">English</a><br>
  <a href="#性能实测">性能</a> · <a href="#音乐服务器">服务器</a> · <a href="#播放与歌词">播放</a> · <a href="#离线缓存">缓存</a> · <a href="#开发与测试">开发</a>
</p>

### 性能实测

**迷你模式下的单曲测试**　关闭或最小化主窗口时，RMusic [释放主窗口的 WebView2 视图](../src/app.rs)，由 Rust 原生迷你播放器继续显示歌词。重新打开曲库时才重建视图。

- 专用工作集平均 **7.8 MiB**，范围为 7.64–8.13 MiB。
- 总工作集（含共享内存）平均 **60.3 MiB**，范围为 60.02–60.94 MiB。

Windows 11 x64（内部版本 26300.9711），React 19，Rust 测试构建。在[隐藏窗口测试](../src/smoke.rs)的副本中，将切换到迷你模式后的等待时间延长至 8 秒。曲库只有一首本地静音 WAV 和对应的 LRC 歌词。每轮启动新进程，在第 1 至 7 秒各读取一次 Windows 的 `WorkingSetPrivate` 和 `WorkingSet`，共 3 轮、21 次采样。统计仅覆盖测试主进程，含测试框架。实际占用随曲库、封面、音频格式和窗口状态变化。

**长队列与进度更新**　在无头 Edge 152 中加载 React 生产构建，视口为 1210 × 815，曲库和队列使用同一组 1,800 首模拟歌曲。

- [播放队列](../ui/QueueDrawer.jsx)只渲染可见区域和附近几行。列表高 610 像素，从顶部到底部每隔 25% 采样一次，5 个位置均为 **19 行**。
- 在歌曲页展开队列，每帧发送一次模拟进度，共 120 次。进度从 0:00 走到 0:12，`MutationObserver` 在歌曲列表（已加载 100 行）和队列中均记录到 **0 次 DOM 变更**。进度条正常更新。

### 音乐服务器

在 **设置 → 音乐服务器 → 添加服务器** 中选择服务。本地播放无需登录。

- **本地音乐**　把歌曲或文件夹拖进主窗口。歌曲旁可放同名 `.lrc` 歌词和 `.jpg` 封面，也会查找目录中的 `cover.jpg`、`folder.jpg` 和 `cover.png`。
- **飞牛音乐**　输入 FN ID，在官方窗口登录。启动时尝试恢复上次的会话。需要更换账号时，选择 **切换账号**。
- **[Navidrome](https://navidrome.org/docs/developers/subsonic-api/)**　输入服务器地址、用户名和密码。保留反向代理的子路径，例如 `https://music.example.com/navidrome`，无需添加 `/rest`。最近播放记录保存在本机。

远程连接建议使用 HTTPS。可以保存多个账号，每次浏览一个远程账号，同时显示本地音乐。

- **更改歌曲来源**　在 **设置 → 音乐库 → 歌曲来源** 中选择服务器、本地或全部，只影响浏览与搜索，当前队列保持不变。
- **切换账号**　队列会移除上一个账号的歌曲，保留本地歌曲。不同账号的缓存分别保留。
- **连接失败**　请检查 fnOS 和飞牛音乐版本、远程访问线路及扩展的代理播放设置。若使用 fnmusic-ext，在线结果和推荐歌单由 NAS 端提供。

### 播放与歌词

- **保持后台播放**　关闭或最小化主窗口。点迷你播放器封面或双击托盘图标，回到上次的页面。要完全退出，请使用托盘菜单。
- **移动迷你播放器**　拖动文字或左侧空白到任务栏两侧或桌面，右键可锁定位置。在 **设置 → 迷你播放器** 中可以关闭它。
- **定位到某一句**　点击首页或播放详情中的同步歌词。手动翻看后暂停跟随 4 秒，点击 **回到当前歌词** 可立即恢复。歌词取决于本地文件或服务器。
- **调整播放顺序**　右键歌曲可选下一首播放或加入队尾。拖动队列手柄排序，也可聚焦手柄后按 ↑ 或 ↓。随机模式显示实际播放顺序。
- **继续上次播放**　重启后保留队列和进度，点击播放继续。Windows 锁屏时默认暂停，解锁后手动恢复。
- **调整外观**　在 **设置 → 外观** 切换语言、深浅主题和主题色。按 Esc 取消颜色预览。

#### 曲库和歌单

点击专辑封面或歌手名查看作品。点击表头可依次切换升序、降序和默认顺序。滚动到列表底部会自动加载下一页，失败时点击 **重新加载** 即可保留已有结果并重试。

点击 **多选** 后，按住 Shift 再点另一行可以连续选择。工具栏复选框会跨页选中所有匹配项，加载时再点一次可停止。筛选不会取消已勾选的歌曲。选好后可批量加入歌单。

> [!WARNING]
> 飞牛音乐管理员执行 **永久删除** 会删除服务器上的原始文件，影响所有引用这些文件的歌单。确认前请核对账号与全部已选歌曲，包括被筛选隐藏的歌曲。

**移出歌单** 会保留原文件。本地导入、Navidrome、在线虚拟曲目和标明的 CUE 分轨不支持永久删除。仅当飞牛确认整批删除成功后，RMusic 才会清除对应缓存。若连接中断，请先刷新曲库并在飞牛核对原文件。

### 离线缓存

在 **设置 → 音乐库 → 播放缓存** 查看可离线播放的歌曲、更改目录或调整上限。默认容量为 **5 GiB**，由当前目录下的所有账号共用。设为 0 可关闭缓存并清理可释放的文件。

- 完整接收的音频才会加入缓存。快进、切歌或传输中断可能导致本次播放无法缓存。
- 空间不足时优先清理最早写入的文件，正在播放的文件会暂时保留。更改目录会保留旧缓存，重新选回即可读取。清理缓存不会删除本地或 NAS 原曲。
- `%LOCALAPPDATA%\RMusic` 保存设置、曲库索引、队列和账号数据。飞牛会话与 Navidrome 密码由 Windows DPAPI 按账号加密。请勿分享整个数据目录。
- **断开连接** 会删除对应账号的本机凭据并停止自动登录。**移除服务器** 还会移除配置。两者都会保留已缓存的音频。

### 版本更新

GitHub 构建的版本默认在启动时检查正式版，可在 **设置 → 版本更新** 关闭自动检查。点击 **更新并重启**，程序会下载便携包，校验大小、SHA-256 和程序版本，保存进度后停止播放并重启。安装版和便携版共用这套流程。请保留 `rmusic.exe` 文件名，并确保所在目录可写。

上一个版本会保留在同目录的 `rmusic.previous.exe`。文件替换或创建新进程失败时会尝试恢复旧文件。需要手动恢复时，请从托盘退出，重新安装或完整解压[最新版](https://github.com/reyprism/RMusic/releases/latest)。设置与缓存默认另存于 `%LOCALAPPDATA%\RMusic`，卸载会保留这些数据。

### 开发与测试

按[从源码运行](../README.zh-CN.md#-从源码运行)准备环境。[React 入口](../ui/main.jsx)和 [MobX 状态管理](../ui/player.mjs)通过 [WebView2](../src/panel.rs) 与 Rust 通信。修改界面后，先运行 `npm.cmd run ui` 生成 `dist/app.js`，再编译播放器。[原生迷你播放器](../src/mini.rs)可独立运行。

- `npm.cmd run test:ui`　前端构建和 JavaScript 测试
- `npm.cmd test`　前端和 Rust 测试
- `npm.cmd run test:windows`　额外运行隐藏式 WebView2、静音播放和任务栏测试
- `cargo clippy --locked --all-targets -- -D warnings`　Rust 静态检查

集成测试使用临时配置和本机回环服务。任务栏测试需要 Windows 资源管理器运行。真实账号、外网播放和多显示器停靠需要单独验证。

#### 发布版本

[Windows 工作流](../.github/workflows/windows.yml)会测试推送的分支和拉取请求。分支构建的便携包、安装包和 SHA-256 校验文件位于 **Artifacts**。本地打包需要 PowerShell 7 和 NSIS 3.11 或更高版本。运行 `npm.cmd run ui` 后，依次运行 `cargo build --locked --release --target x86_64-pc-windows-msvc` 和 `./scripts/package.ps1`。自定义安装 NSIS 时，可将 `MAKENSIS` 设为编译器路径。

1. 同步更新 Cargo 和 npm 版本号、锁文件、双语 README 下载链接及更新日志。构建前端后运行 `cargo check` 更新 `Cargo.lock`。
2. 推送版本提交和匹配的 `vX.Y.Z` 标签。工作流验证标签并测试安装和卸载，随后将两个包及校验文件发布到 **Releases**。

本地开发版默认不检查更新。编译时可以将 `RMUSIC_REPOSITORY` 设为 `owner/repository` 指定更新源。

<details>
<summary>发布前的手动验收</summary>

1. 用真实 FN ID 从外网打开飞牛登录页面。验证登录跳转、曲库、扩展歌单、搜索和收藏同步。收藏可能触发 NAS 端的自动保存，请使用可测试的歌曲。
2. 选择有访问权的音乐，确认播放、跳转、切歌。完整缓存后断开连接，在「播放缓存」里重播。确认切换到本地音乐时不要求重新联网。
3. 选择空目录测试小容量限额，确认最早写入的歌曲先被清理，当前播放文件和本地原曲完好。
4. 分别从托盘点击音量和按 Win+A 打开快速设置，再测试 Win+N、开始菜单和任务栏空白处。检查迷你播放器能否保持显示，关闭面板后点击、拖动和滚轮是否正常。同时打开其他任务栏播放器，检查两者不会重叠。
5. 在不同缩放的屏幕间拖动，测试停靠、桌面悬浮、全屏游戏、任务栏自动隐藏和资源管理器重启恢复。观察长时间播放及暂停后的 CPU、内存和进程数量。

</details>

<details>
<summary>代码索引与参考资料</summary>

- **常驻隐藏顶层窗口、单实例、托盘、快捷键、锁屏、事件分发、队列与洗牌**<br>
  `src/main.rs`、`src/shell.rs`、`src/shortcuts.rs`、`src/app.rs`、`src/queue.rs`
- **迷你播放器独立 UI 线程、窗口 Owner、原生绘制、封面解码、拖动、多屏和任务栏避让**<br>
  `src/mini.rs`、`src/mini/worker.rs`、`src/layout.rs`、`src/artwork.rs`
- **Windows MediaPlayer、本地曲库、封面、LRC**<br>
  `src/audio.rs`、`src/model.rs`
- **FN Connect 登录、加密会话、音乐业务接口、音频流转发**<br>
  `src/login.rs`、`src/session_store.rs`、`src/fn_api.rs`、`src/relay.rs`
- **统一远程曲库接口、服务器配置与 OpenSubsonic 适配**<br>
  `src/provider.rs`、`src/navidrome.rs`
- **Windows 显示语言、原生控件与界面翻译**<br>
  `src/i18n.rs`、`ui/i18n.mjs`
- **更新检查与 GitHub 自动打包**<br>
  `src/update.rs`、`.github/workflows/windows.yml`
- **限额、先进先出、缓存持久化和保护**<br>
  `src/cache.rs`
- **WebView2、隔离登录页、隐藏窗口测试**<br>
  `src/panel.rs`、`src/smoke.rs`
- **React 界面、MobX 状态管理、单元测试、前端和图标生成、视觉资源**<br>
  `ui/`、`scripts/`、`assets/`
- **构建配置与依赖锁定**<br>
  `Cargo.toml`、`Cargo.lock`、`build.rs`、`package.json`、`package-lock.json`

参考资料包括[飞牛远程访问说明](https://help.fnnas.com/articles/v1/access/how-access)、[飞牛音乐非官方 Web 接口记录](https://github.com/seasonyuu/FnMusic/blob/main/api.md)和 [fnmusic-ext 3.4.2 项目说明](https://github.com/javycoder/fnos_music_ext/blob/v3.4.2/README.md)。图标按用户提供的[玻璃 R 参考](https://reyskies.dpdns.org/assets/rey-glass.webp)重新设计。

</details>

**平台计划** · 后续计划适配 macOS 菜单栏。目前尚无 macOS 安装包或发布日期。
