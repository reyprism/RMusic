use crate::{
    artwork::{Picture, SharedPictures},
    audio::Player,
    cache::{Cache, SharedCache},
    fn_api::{self, Session},
    i18n::tr,
    login::{Login, LoginMode},
    mini,
    model::*,
    navidrome::Navidrome,
    panel::Panel,
    post,
    provider::{DeleteAccess, Kind, Library, Page, Server},
    queue::Queue,
    relay::Relay,
    session_store, shell, update, Event,
};
use anyhow::{anyhow, bail, ensure, Result};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::PathBuf,
    sync::{mpsc, Arc, Mutex, OnceLock},
    thread,
    time::{Duration, Instant},
};
use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};
use windows_sys::Win32::{Foundation::*, UI::WindowsAndMessaging::*};

const VOLUME_TIMER: usize = 6;
const VOLUME_PREVIEW: Duration = Duration::from_secs(3);

pub struct App {
    root: PathBuf,
    host: HWND,
    pub(crate) mini: mini::Mini,
    pub cfg: Settings,
    player: Player,
    cache: SharedCache,
    session: Option<Library>,
    nav_login: Option<(uuid::Uuid, bool)>,
    release: Option<update::Release>,
    pub(crate) upgrade: Option<update::Prepared>,
    update_state: &'static str,
    relay: Option<Relay>,
    pub panel: Option<Panel>,
    login: Option<Login>,
    resume_key: Option<uuid::Uuid>,
    hidden: bool,
    recording_shortcut: bool,
    deleting: Option<Vec<String>>,
    deleted: HashSet<String>,
    pub testing: bool,
    local: Vec<String>,
    rows: HashMap<String, Track>,
    queue: Queue,
    current: String,
    scan_id: u64,
    scanning: bool,
    lyrics: Vec<(u64, String)>,
    lyrics_visible: bool,
    picture: String,
    revision: u64,
    notice: String,
    volume_until: Option<Instant>,
    light: bool,
    taskbar_light: Option<bool>,
    requests: HashSet<String>,
    pictures: SharedPictures,
    cover_epoch: u64,
    cache_fallback: bool,
}
type Job = Box<dyn FnOnce() + Send>;
fn background(f: impl FnOnce() + Send + 'static) {
    static POOL: OnceLock<mpsc::Sender<Job>> = OnceLock::new();
    let jobs = POOL.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<Job>();
        let rx = Arc::new(Mutex::new(rx));
        for _ in 0..5 {
            let rx = rx.clone();
            thread::spawn(move || unsafe {
                let ok = RoInitialize(RO_INIT_MULTITHREADED).is_ok();
                loop {
                    // Drop the receiver lock before doing any work.
                    let job = rx.lock().unwrap().recv();
                    let Ok(job) = job else { break };
                    job();
                }
                if ok {
                    RoUninitialize()
                }
            });
        }
        tx
    });
    let _ = jobs.send(Box::new(f));
}
fn uri(p: &std::path::Path) -> Result<String> {
    ensure!(
        p.is_file(),
        tr(
            "文件不存在，可能已移动或磁盘已断开",
            "File not found. Check the drive or file location."
        )
    );
    url::Url::from_file_path(p)
        .map(|u| u.into())
        .map_err(|_| anyhow!(tr("无法读取文件路径", "Cannot read file path")))
}
fn reveal(path: &std::path::Path) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::{ILCreateFromPathW, ILFree, SHOpenFolderAndSelectItems};
    let path: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    unsafe {
        let item = ILCreateFromPathW(path.as_ptr());
        ensure!(
            !item.is_null(),
            tr("无法定位本地文件", "Cannot locate the local file")
        );
        let result = SHOpenFolderAndSelectItems(item, 0, std::ptr::null(), 0);
        ILFree(item);
        ensure!(
            result >= 0,
            tr(
                "无法在资源管理器中显示文件",
                "Cannot show the file in Explorer"
            )
        );
    }
    Ok(())
}
fn choice(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or("").trim().to_string()
}
fn theme_light() -> bool {
    windows::UI::ViewManagement::UISettings::new()
        .and_then(|s| s.GetColorValue(windows::UI::ViewManagement::UIColorType::Background))
        .is_ok_and(|c| c.R > 125)
}
// Windows lets users choose different colors for the shell and apps.
fn taskbar_light() -> Option<bool> {
    use windows_sys::Win32::System::Registry::*;
    let mut value = 0u32;
    let mut size = std::mem::size_of_val(&value) as u32;
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize").as_ptr(),
            wide("SystemUsesLightTheme").as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&mut value as *mut u32).cast(),
            &mut size,
        )
    };
    (result == ERROR_SUCCESS).then_some(value != 0)
}
impl App {
    #[cfg(test)]
    pub fn sample_clock(&self) -> (u64, u64) {
        self.player.time()
    }
    #[cfg(test)]
    pub fn test_cover(&mut self, data: Vec<u8>) -> Result<()> {
        self.handle(Event::Cover(self.cover_epoch, self.current.clone(), data))
    }
    #[cfg(test)]
    pub fn test_thumbnail(&self) -> Result<()> {
        use windows::{core::Interface, Media::Playback::MediaPlaybackItem};
        let item: MediaPlaybackItem = self.player.inner.Source()?.cast()?;
        item.GetDisplayProperties()?.Thumbnail()?;
        Ok(())
    }
    #[cfg(test)]
    pub fn check_login_result(&mut self, login: Login, result: Result<Session>) -> Result<()> {
        ensure!(self.testing && login.checking());
        let key = login.key;
        self.login = Some(login);
        self.sync();
        // A late error for the previous attempt with the same FN ID must be ignored.
        self.handle(Event::Login(
            uuid::Uuid::new_v4(),
            Err(anyhow!("stale login")),
        ))?;
        ensure!(self.login.is_some());
        let success = result.is_ok();
        self.handle(Event::Login(key, result))?;
        ensure!(self.login.is_none() && self.session.is_some() == success);
        Ok(())
    }
    pub fn new(root: PathBuf, h: HWND, mut cfg: Settings, testing: bool) -> Result<Self> {
        session_store::migrate(&root, &mut cfg)?;
        cfg.language.apply();
        let (cache, fallback) = match Cache::open(&cfg.cache_root, cfg.max_mib * MIB) {
            Ok(c) => (c, false),
            Err(_) => (Cache::open(&root.join("fallback-disabled"), 0)?, true),
        };
        let records = local_records(&root);
        let mut rows = HashMap::new();
        let mut local = vec![];
        for t in records.into_iter().filter(|t| t.local()) {
            local.push(t.id.clone());
            rows.insert(t.id.clone(), t);
        }
        for t in cache.tracks(&cfg.scope) {
            rows.insert(t.id.clone(), t);
        }
        let saved = Queue::load(&root, &cfg.scope, &mut rows);
        let current = if rows.contains_key(&cfg.last) {
            cfg.last.clone()
        } else {
            cfg.position_ms = 0;
            String::new()
        };
        let mut queue = saved.unwrap_or_else(|| {
            let automatic = current.is_empty() || local.contains(&current);
            let ids = if automatic {
                local.clone()
            } else {
                vec![current.clone()]
            };
            Queue::new(ids, automatic, false, &current)
        });
        queue.shuffle(cfg.mode == "shuffle", &current);
        let player = Player::new(cfg.volume)?;
        let mut app = Self {
            root,
            host: h,
            mini: mini::Mini::start(testing)?,
            cfg,
            cache: Arc::new(Mutex::new(cache)),
            player,
            session: None,
            nav_login: None,
            release: None,
            upgrade: None,
            update_state: "idle",
            relay: None,
            panel: None,
            login: None,
            resume_key: None,
            hidden: false,
            recording_shortcut: false,
            deleting: None,
            deleted: HashSet::new(),
            testing,
            local,
            rows,
            queue,
            current,
            scan_id: 0,
            scanning: false,
            lyrics: vec![],
            lyrics_visible: false,
            picture: String::new(),
            revision: 0,
            volume_until: None,
            notice: if fallback {
                tr(
                    "原缓存目录不可用，已暂停写入，请更改目录",
                    "Cache unavailable. Select another folder.",
                )
                .into()
            } else {
                String::new()
            },
            light: theme_light(),
            taskbar_light: taskbar_light(),
            requests: HashSet::new(),
            pictures: SharedPictures::default(),
            cover_epoch: 0,
            cache_fallback: fallback,
        };
        if !testing {
            app.load_media_info();
        }
        Ok(app)
    }
    pub fn show_full(&mut self) -> Result<()> {
        if let Some(p) = &self.panel {
            if !self.testing {
                p.show()
            }
        } else {
            self.panel = Some(Panel::app(
                &self.root,
                self.testing,
                self.cfg.window,
                self.pictures.clone(),
                self.light(),
            )?);
            self.remember_window();
        }
        self.hidden = false;
        self.place();
        self.render();
        Ok(())
    }
    fn remember_window(&mut self) {
        if let Some(state) = self.panel.as_ref().and_then(Panel::placement) {
            if self.cfg.window != Some(state) {
                self.cfg.window = Some(state);
                unsafe {
                    SetTimer(self.host, 5, 600, None);
                }
            }
        }
    }
    fn close_panel(&mut self, hidden: bool) {
        if !self.login.as_ref().is_some_and(Login::restoring) {
            self.login.take();
        }
        self.remember_window();
        self.lyrics_visible = false;
        self.recording_shortcut = false;
        if let Some(p) = self.panel.take() {
            p.sent_to_back();
            drop(p);
            if self.checkpoint().is_err() {
                self.tell(tr("未能保存窗口位置", "Could not save the window position").into())
            }
        }
        self.hidden = hidden;
        self.pictures.lock().unwrap().clear_list();
        self.place();
        self.render();
    }
    fn mini_enabled(&self) -> bool {
        self.cfg.mini_enabled && !self.hidden
    }
    fn place(&mut self) {
        if !self.mini_enabled() {
            self.clear_volume_preview();
        }
        self.mini.place(&self.cfg, self.mini_enabled(), false);
    }
    fn emit(&self, key: &str, v: &impl serde::Serialize) {
        if let Some(p) = &self.panel {
            p.emit(key, v)
        }
    }
    fn save(&self) -> Result<()> {
        atomic(&self.root.join("settings.json"), &self.cfg)
    }
    fn current(&self) -> Option<&Track> {
        self.rows.get(&self.current)
    }
    fn is_liked(&self, t: &Track) -> bool {
        if t.local() {
            self.cfg.favorites.contains(&t.id)
        } else {
            t.favorite
        }
    }
    fn session(&self) -> Result<Library> {
        self.session.clone().ok_or_else(|| {
            anyhow!(tr(
                "请先连接音乐服务器。离线时可播放本地和已缓存歌曲",
                "Connect a music server. Local and cached songs work offline."
            ))
        })
    }
    fn light(&self) -> bool {
        match self.cfg.theme {
            Theme::System => self.light,
            Theme::Light => true,
            Theme::Dark => false,
        }
    }
    fn connection(&self) -> Value {
        json!({"connected":self.session.is_some(),"connecting":self.nav_login.is_some() || self.resume_key.is_some() || self.login.is_some(),
            "deleteAccess":self.session.as_ref().map(|api| api.delete_access()),
            "navConnecting":self.nav_login.is_some(),
            "checking":self.nav_login.is_some() || self.resume_key.is_some() || self.login.as_ref().is_some_and(Login::checking),
            "restoring":self.nav_login.is_some_and(|(_,restore)| restore) || self.resume_key.is_some() || self.login.as_ref().is_some_and(Login::restoring)})
    }
    fn tracks(&self, ids: &[String]) -> Vec<&Track> {
        ids.iter().filter_map(|k| self.rows.get(k)).collect()
    }
    fn playback(&self) -> Value {
        json!({"current":self.current(),"picture":self.picture,"lyrics":self.lyrics,
               "history":self.tracks(&self.cfg.history)})
    }
    fn cached(&self) -> Value {
        let c = self.cache.lock().unwrap();
        let mut tracks = c.tracks(&self.cfg.scope);
        for track in &mut tracks {
            if let Some(row) = self.rows.get(&track.id) {
                track.favorite = row.favorite;
            }
        }
        json!({"cached": tracks, "used":c.total(), "fallback":self.cache_fallback})
    }
    fn update_info(&self) -> Value {
        json!({"current":update::VERSION,"enabled":update::repository().is_some(),
               "state":self.update_state,"latest":self.release.as_ref().map(|r|&r.tag)})
    }
    fn check_update(&mut self, manual: bool) {
        let Some(repo) = update::repository() else {
            return;
        };
        if self.testing || matches!(self.update_state, "checking" | "downloading") {
            return;
        }
        self.update_state = "checking";
        self.emit("update", &self.update_info());
        background(move || post(Event::UpdateChecked(update::check(repo), manual)));
    }
    fn settings_data(&self) -> Value {
        let mut data = json!(self.cfg);
        data["resolvedLanguage"] = json!(tr("zh-CN", "en"));
        data
    }
    // Full data is sent once per WebView or account. Patches replace only the
    // affected fields, so a clock tick or a heart never serializes a library.
    fn sync(&self) {
        if self.panel.is_none() {
            return;
        }
        let mut data = self.connection();
        data["settings"] = self.settings_data();
        data["update"] = self.update_info();
        data["deleting"] = json!(self.deleting);
        data["light"] = json!(self.light());
        data["library"] = json!(self.tracks(&self.local));
        data["queue"] = json!(self.tracks(&self.queue.ids));
        data["scanning"] = json!(self.scanning);
        for part in [self.playback(), self.cached()] {
            if let Value::Object(fields) = part {
                data.as_object_mut().unwrap().extend(fields);
            }
        }
        self.emit("sync", &data)
    }
    fn sync_settings(&self) {
        if self.panel.is_some() {
            self.emit("settings", &self.settings_data())
        }
    }
    fn sync_queue(&self) -> Result<()> {
        if self.panel.is_some() {
            self.emit("queue", &self.tracks(&self.queue.ids));
        }
        self.queue.save(&self.root, &self.rows)
    }
    fn checkpoint(&mut self) -> Result<()> {
        if self.player.loaded {
            let (ms, len) = self.player.time();
            self.cfg.position_ms = if len > 0 && ms >= len { 0 } else { ms };
        }
        self.save()
    }
    fn render(&self) {
        let (ms, len) = if self.player.loaded {
            self.player.time()
        } else {
            (self.cfg.position_ms, 0)
        };
        let playing = self.player.running();
        let current = self.current();
        let duration = if len > 0 {
            len
        } else {
            current.map_or(0, |t| t.duration)
        };
        let (index, progress) = lyric_position(&self.lyrics, ms, duration);
        let highlight = self.cfg.lyric_progress && index.is_some();
        let liked = current.is_some_and(|t| self.is_liked(t));
        if self.panel.is_some() {
            self.emit(
                "time",
                &json!({"ms":ms,"duration":duration,"playing":playing,
                "lyricIndex":index,"lyricProgress":progress,
                "liked":liked,"volume":self.cfg.volume,"mode":self.cfg.mode}),
            );
        }
        if self.mini_enabled() {
            // Preview the first line during the intro. Notices may temporarily
            // replace the title, but never cover synchronized lyrics.
            let lyric = self
                .lyrics
                .get(index.unwrap_or(0))
                .and_then(|(_, line)| line.lines().next());
            let name = if lyric.is_some() && !self.notice.is_empty() {
                self.notice.clone()
            } else {
                current.map(Track::slug).unwrap_or_else(|| "RMusic".into())
            };
            let line = lyric
                .or_else(|| (!self.notice.is_empty()).then_some(self.notice.as_str()))
                .or_else(|| current.map(|t| t.album.as_str()).filter(|s| !s.is_empty()))
                .unwrap_or(tr("点击封面打开曲库", "Click cover for library"));
            self.mini.update(
                mini::Face {
                    name,
                    line: line.into(),
                    progress: (self.cfg.lyric_progress && lyric.is_some()).then_some(progress),
                    running: playing,
                    liked,
                    theme_color: self.cfg.theme_color,
                    volume: self
                        .volume_until
                        .filter(|until| *until > Instant::now())
                        .map(|_| (self.cfg.volume * 100.).round() as u8),
                    light: if self.cfg.dock == "float" {
                        self.light()
                    } else {
                        self.taskbar_light.unwrap_or(self.light)
                    },
                },
                self.cfg.locked,
                self.cfg.opacity,
            )
        }
        unsafe {
            KillTimer(self.host, 2);
            if playing {
                let full = self.panel.as_ref().is_some_and(Panel::visible);
                let mini = self.mini.visible();
                let next_line = self
                    .lyrics
                    .get(index.map_or(0, |i| i + 1))
                    .map(|v| v.0.saturating_sub(ms).clamp(16, 30000) as u32);
                // Only run the faster clock when a line is actually being colored.
                let coloring =
                    highlight && progress < 1000 && ((full && self.lyrics_visible) || mini);
                let next = if coloring {
                    Some(next_line.unwrap_or(60).min(60))
                } else if full {
                    Some(next_line.unwrap_or(450).min(450))
                } else if mini {
                    next_line
                } else {
                    None
                };
                if let Some(dt) = next {
                    SetTimer(self.host, 2, dt, None);
                }
            }
        }
    }
    pub fn tell(&mut self, msg: String) {
        self.emit("notice", &msg);
        self.notice = msg;
        unsafe {
            SetTimer(self.host, 4, 4800, None);
        }
        self.render()
    }
    fn change_image(&mut self, pic: Option<Picture>) {
        self.revision += 1;
        self.picture = pic.as_ref().map(|pic| pic.url.clone()).unwrap_or_default();
        self.pictures.lock().unwrap().current = pic.clone();
        self.mini.set_cover(None);
        if let Some(pic) = pic {
            let revision = self.revision;
            background(move || {
                let cover = crate::artwork::Cover::decode(&pic.data);
                let thumbnail = cover
                    .as_ref()
                    .and_then(|_| crate::audio::thumbnail(&pic.data).ok());
                post(Event::Artwork(revision, cover, thumbnail))
            });
        }
    }
    fn set_current(&mut self, id: String) {
        if self.current != id {
            self.lyrics.clear();
            self.current = id;
        }
        self.cfg.last.clone_from(&self.current);
    }
    fn load_media_info(&mut self) {
        self.change_image(None);
        let Some(t) = self.current().cloned() else {
            return;
        };
        self.cover(&t.id);
        if t.local() || self.lyrics.is_empty() {
            self.load_lyrics(t);
        }
    }
    fn load_lyrics(&self, t: Track) {
        let api = self.session.clone();
        background(move || {
            let lyrics = if let Some(path) = &t.path {
                let p = path.with_extension("lrc");
                if p.metadata().is_ok_and(|m| m.len() < 2 * MIB) {
                    fs::read_to_string(p).ok().map(|text| parse_lrc(&text))
                } else {
                    None
                }
            } else {
                api.filter(|a| a.scope() == t.scope)
                    .and_then(|a| a.lyrics(&t).ok())
            };
            if let Some(s) = lyrics {
                post(Event::Lyrics(t.id, s))
            }
        });
    }
    fn reset_pictures(&mut self) {
        self.cover_epoch += 1;
        self.pictures.lock().unwrap().clear_list();
        self.requests.clear();
        self.emit("resetCovers", &true);
        if !self.current.is_empty() && self.picture.is_empty() {
            self.cover(&self.current.clone());
        }
    }
    fn cover(&mut self, id: &str) {
        if id == self.current && !self.picture.is_empty() {
            self.emit("cover", &json!([id, self.picture]));
            return;
        }
        let pic = self.pictures.lock().unwrap().get(id);
        if let Some(pic) = pic {
            self.emit("cover", &json!([id, pic.url]));
            if id == self.current {
                self.change_image(Some(pic))
            }
            return;
        }
        // Album and artist covers have no playable track. Bind their keys to
        // the same account as the group, including after switching accounts.
        let art = id.strip_prefix("art:").and_then(|key| key.split_once(':'));
        let (path, scope, cover) = if let Some((scope, cover)) = art {
            (None, scope.to_owned(), cover.to_owned())
        } else if let Some(t) = self.rows.get(id) {
            (t.path.clone(), t.scope.clone(), t.cover_id.clone())
        } else {
            self.emit("cover", &json!([id, ""]));
            return;
        };
        if (path.is_none()
            && (self.session.is_none() || self.cfg.scope != scope || cover.is_empty()))
            || (self.requests.len() >= 5 && id != self.current)
        {
            self.emit("cover", &json!([id, ""]));
            return;
        }
        if !self.requests.insert(id.to_owned()) {
            return;
        }
        let session = self.session.clone();
        let id = id.to_owned();
        let epoch = self.cover_epoch;
        background(move || {
            let bytes = if let Some(file) = &path {
                thumb(file).ok()
            } else {
                session
                    .filter(|s| s.scope() == scope)
                    .and_then(|s| s.cover(&cover).ok())
            };
            post(Event::Cover(epoch, id, bytes.unwrap_or_default()));
        })
    }
    fn play(&mut self, id: String, resume: u64) -> Result<()> {
        let t = self.rows.get(&id).cloned().ok_or_else(|| {
            anyhow!(tr(
                "曲目已不可用，请刷新曲库",
                "Song unavailable. Refresh the library."
            ))
        })?;
        if !t.local() {
            ensure!(
                t.scope == self.cfg.scope && !t.scope.is_empty(),
                tr(
                    "请先切换回对应的音乐服务器",
                    "Switch to the matching music server first"
                )
            )
        }
        let cached = if t.local() {
            None
        } else {
            self.cache.lock().unwrap().find(&t.id)
        };
        let (url, relay) = if let Some(p) = t.path.as_ref().or(cached.as_ref()) {
            (uri(p)?, None)
        } else {
            let relay = Relay::open(
                t.clone(),
                self.session()?,
                self.cache.clone(),
                Arc::new(|e| {
                    if let Some(e) = e {
                        post(Event::Info(e))
                    }
                    post(Event::Cache)
                }),
            )?;
            (relay.url.clone(), Some(relay))
        };
        self.player.stop();
        self.relay = relay;
        let trimmed = {
            let mut c = self.cache.lock().unwrap();
            c.active = if cached.is_some() {
                id.clone()
            } else {
                String::new()
            };
            let before = c.total();
            let _ = c.trim(0);
            c.total() != before
        };
        if trimmed && self.panel.is_some() {
            self.emit("patch", &self.cached());
        }
        self.player.open(&url, &t, resume)?;
        self.cfg.position_ms = resume;
        self.set_current(id.clone());
        self.notice.clear();
        self.cfg.history.retain(|key| key != &id);
        self.cfg.history.insert(0, id);
        self.cfg.history.truncate(100);
        self.load_media_info();
        self.save()?;
        if self.panel.is_some() {
            self.emit("patch", &self.playback());
        }
        self.render();
        Ok(())
    }
    fn playable(&self, id: &str) -> bool {
        self.rows.get(id).is_some_and(|t| {
            if let Some(path) = &t.path {
                return path.is_file();
            }
            t.scope == self.cfg.scope
                && (self.session.is_some() || self.cache.lock().unwrap().find(id).is_some())
        })
    }
    fn step(&mut self, step: i32) -> Result<()> {
        if self.queue.ids.is_empty() {
            self.show_full()?;
            bail!(tr(
                "队列为空，请选择歌曲播放",
                "Queue is empty. Select a song."
            ))
        }
        let mut queue = std::mem::take(&mut self.queue);
        let next = queue.step(&self.current, step < 0, |id| self.playable(id));
        self.queue = queue;
        let (id, reordered) = next.ok_or_else(|| {
            anyhow!(tr(
                "队列里没有可播放的歌曲，请检查文件和服务器连接",
                "No playable songs. Check the files and server connection."
            ))
        })?;
        if reordered {
            self.sync_queue()?
        }
        self.play(id, 0)
    }
    fn edit_queue(&mut self, op: &str, id: &str, index: usize) -> Result<()> {
        ensure!(
            op == "clear" || self.rows.contains_key(id),
            tr("曲目已不可用", "Track unavailable")
        );
        let remove_current = op == "clear" || (op == "remove" && id == self.current);
        let running = self.player.running();
        let old_index = self.queue.ids.iter().position(|k| k == id).unwrap_or(0);
        self.queue.edit(op, id, index, &self.current)?;
        if remove_current {
            self.player.stop();
            self.relay = None;
            self.cache.lock().unwrap().active.clear();
            let ids = &self.queue.ids;
            let next = ids
                .iter()
                .cycle()
                .skip(old_index)
                .take(ids.len())
                .find(|key| self.playable(key))
                .or_else(|| ids.first())
                .cloned()
                .unwrap_or_default();
            self.set_current(next);
            self.cfg.position_ms = 0;
            if !running || self.current.is_empty() || !self.playable(&self.current) {
                self.load_media_info();
            } else {
                self.change_image(None);
            }
            self.save()?;
            self.emit("patch", &self.playback());
            self.render();
        }
        self.sync_queue()?;
        if remove_current && running && !self.current.is_empty() {
            self.play(self.current.clone(), 0)?
        } else if op == "next" || op == "append" {
            self.tell(
                if op == "next" {
                    tr("已设为下一首", "Playing next")
                } else {
                    tr("已加入队尾", "Added to queue")
                }
                .into(),
            )
        }
        Ok(())
    }
    fn delete_target(&self, id: &str) -> Result<&Track> {
        ensure!(
            self.deleting.is_none(),
            tr("正在删除歌曲，请稍候", "Deleting a song. Please wait.")
        );
        ensure!(
            !self.deleted.contains(id),
            tr("这首歌曲已从飞牛删除", "This song was deleted from fnOS.")
        );
        let track = self
            .rows
            .get(id)
            .ok_or_else(|| anyhow!(tr("歌曲已不可用", "Song unavailable")))?;
        let session = self
            .session
            .as_ref()
            .ok_or_else(|| anyhow!(tr("请先连接飞牛音乐", "Connect to fnOS Music first")))?;
        session.check_delete(track)?;
        Ok(track)
    }
    fn confirm_mini_delete(&mut self, id: &str) -> Result<()> {
        let song = self
            .delete_target(id)?
            .slug()
            .replace(['\0', '\r', '\n'], " ");
        let account =
            format!("{} · {}", self.cfg.fn_id, self.cfg.username).replace(['\0', '\r', '\n'], " ");
        let prompt = crate::tr_format!(
            "确定永久删除「{song}」？\n{account}\n\n将删除飞牛上的原始音乐文件和本机播放缓存，所有使用此文件的歌单都会受影响。此操作无法撤销。",
            "Permanently delete “{song}”?\n{account}\n\nThis deletes the original file on fnOS and the local playback cache. All playlists using this file will be affected. This cannot be undone."
        );
        let answer = unsafe {
            MessageBoxW(
                self.host,
                wide(&prompt).as_ptr(),
                wide(tr("RMusic · 删除歌曲", "RMusic · Delete song")).as_ptr(),
                MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
            )
        };
        if answer == IDYES {
            self.delete_tracks(vec![id.to_owned()])?;
        }
        Ok(())
    }
    fn delete_tracks(&mut self, mut ids: Vec<String>) -> Result<()> {
        ensure!(!ids.is_empty(), tr("请先选择歌曲", "Select songs first"));
        let mut seen = HashSet::new();
        ids.retain(|id| seen.insert(id.clone()));
        let tracks = ids
            .iter()
            .map(|id| self.delete_target(id).cloned())
            .collect::<Result<Vec<_>>>()?;
        let session = self.session()?;
        self.deleting = Some(ids.clone());
        self.emit("patch", &json!({"deleting":ids}));
        self.tell(crate::tr_format!(
            "正在从飞牛删除 {} 首歌曲…",
            "Deleting songs from fnOS ({})…",
            ids.len()
        ));
        background(move || {
            let result = session.delete_tracks(&tracks);
            post(Event::TracksDeleted(ids, result));
        });
        Ok(())
    }
    fn remove_deleted_from_queue(&mut self, removed: &HashSet<&str>) -> Result<()> {
        let current = removed.contains(self.current.as_str());
        if !current
            && !self
                .queue
                .ids
                .iter()
                .any(|id| removed.contains(id.as_str()))
        {
            return Ok(());
        }
        // Keep the playing song as a cursor until every other deleted song is gone.
        // This skips the whole batch in one playback transition, also in shuffle mode.
        self.queue
            .retain(|id| id == self.current || !removed.contains(id));
        if current {
            self.edit_queue("remove", &self.current.clone(), 0)
        } else {
            self.queue.automatic = false;
            self.sync_queue()
        }
    }
    fn finish_delete(&mut self, ids: Vec<String>, result: Result<()>) -> Result<()> {
        if self.deleting.as_ref() != Some(&ids) {
            return Ok(());
        }
        self.deleting = None;
        self.emit("patch", &json!({"deleting":null}));
        if let Err(error) = result {
            bail!(crate::tr_format!(
                "未确认删除成功，已保留本机缓存。{error}",
                "Deletion was not confirmed. The local cache was kept. {error}"
            ));
        }
        // The verified IDs remain scoped even if the user switched accounts in flight.
        let removed: HashSet<_> = ids.iter().map(String::as_str).collect();
        self.cfg
            .history
            .retain(|key| !removed.contains(key.as_str()));
        let queue_result = self.remove_deleted_from_queue(&removed);
        for id in &ids {
            self.deleted.insert(id.clone());
            self.cfg.favorites.remove(id);
            self.rows.remove(id);
        }
        let cache_result = self.cache.lock().unwrap().remove_tracks(&removed);
        let saved = self.save();
        if self.panel.is_some() {
            self.emit("patch", &self.playback());
            self.emit("patch", &self.cached());
            self.emit("tracksDeleted", &ids);
        }
        if self.cache_fallback {
            bail!(tr(
                "飞牛原文件已删除，原缓存目录不可用，请恢复目录后清理缓存",
                "File deleted on fnOS. Restore the cache folder to clean up the local copy."
            ));
        }
        cache_result.map_err(|e| {
            anyhow!(crate::tr_format!(
                "飞牛原文件已删除，本机缓存清理失败。{e}",
                "File deleted on fnOS. Could not clear the local cache. {e}"
            ))
        })?;
        saved.and(queue_result).map_err(|e| {
            anyhow!(crate::tr_format!(
                "歌曲已删除，更新播放状态失败。{e}",
                "Song deleted. Could not update playback state. {e}"
            ))
        })?;
        self.tell(if ids.len() == 1 {
            tr(
                "已删除飞牛原文件和本机播放缓存",
                "Deleted the fnOS file and local cache",
            )
            .into()
        } else {
            crate::tr_format!(
                "已删除 {} 首歌曲的飞牛原文件和本机播放缓存",
                "Deleted {} songs from fnOS and cleared their local cache",
                ids.len()
            )
        });
        Ok(())
    }
    fn favorite(&mut self, id: &str) -> Result<()> {
        let Some(t) = self.rows.get(id) else {
            return Ok(());
        };
        if t.local() {
            if !self.cfg.favorites.remove(id) {
                self.cfg.favorites.insert(id.into());
            }
            self.save()?;
            self.emit("favorites", &self.cfg.favorites);
            self.render()
        } else {
            self.write_remote(
                if t.favorite { "unlike" } else { "like" },
                &t.guid,
                id,
                vec![],
            )?
        }
        Ok(())
    }
    fn clear_volume_preview(&mut self) {
        if self.volume_until.take().is_some() {
            unsafe {
                KillTimer(self.host, VOLUME_TIMER);
            }
        }
    }
    fn volume(&mut self, vol: f64, preview: bool) -> Result<()> {
        let vol = vol.clamp(0., 1.);
        self.player.inner.SetVolume(vol)?;
        self.cfg.volume = vol;
        unsafe {
            SetTimer(self.host, 5, 600, None);
            if preview && self.mini_enabled() {
                self.volume_until = Some(Instant::now() + VOLUME_PREVIEW);
                SetTimer(
                    self.host,
                    VOLUME_TIMER,
                    VOLUME_PREVIEW.as_millis() as u32,
                    None,
                );
            }
        }
        self.render();
        Ok(())
    }
    fn action(&mut self, cmd: &str) -> Result<()> {
        match cmd {
            "open" => self.show_full()?,
            "window" => {
                if self.panel.is_some() {
                    self.close_panel(false);
                } else {
                    self.show_full()?;
                }
            }
            "theme" => {
                self.update_language();
                self.sync_settings();
                self.light = theme_light();
                self.taskbar_light = taskbar_light();
                if let Some(panel) = &self.panel {
                    panel.theme(self.light());
                }
                self.place();
                self.render()
            }
            "restore" => {
                if !self.cfg.mini_enabled {
                    self.show_full()?
                } else if self.hidden {
                    self.close_panel(false)
                } else if let Some(p) = &self.panel {
                    p.show()
                }
            }
            "mini" | "hide" => self.close_panel(cmd == "hide"),
            "quit" => {
                ensure!(
                    self.deleting.is_none(),
                    tr(
                        "正在删除歌曲，请稍后再退出",
                        "Wait for deletion to finish before quitting"
                    )
                );
                unsafe { PostQuitMessage(0) }
            }
            "menu" if !self.testing => {
                // Snapshot the target before the native menu enters its nested message loop.
                let id = self.current.clone();
                let can_delete = self.delete_target(&id).is_ok();
                let access = self
                    .session
                    .as_ref()
                    .filter(|api| {
                        self.current()
                            .is_some_and(|t| !t.local() && t.scope == api.scope())
                    })
                    .map(|api| api.delete_access());
                let label = match access {
                    Some(DeleteAccess::AdminOnly) => {
                        tr("删除歌曲（仅管理员）", "Delete song (admin only)")
                    }
                    Some(DeleteAccess::UnknownRole) => {
                        tr("删除歌曲（权限未知）", "Delete song (access unknown)")
                    }
                    _ => tr("删除歌曲…", "Delete song…"),
                };
                match unsafe { shell::menu(self.host, self.cfg.mini_enabled, can_delete, label) } {
                    Some("deleteTrack") => self.confirm_mini_delete(&id)?,
                    Some(action) => self.action(action)?,
                    None => {}
                }
            }
            "up" => self.volume(self.cfg.volume + 0.05, true)?,
            "down" => self.volume(self.cfg.volume - 0.05, true)?,
            "like" => self.favorite(&self.current.clone())?,
            "sessionLock" if self.cfg.pause_on_lock => {
                self.emit("sessionLock", &true);
                if self.player.loaded {
                    self.player.inner.Pause()?;
                    self.checkpoint()?;
                    self.render()
                }
            }
            "toggle" => {
                if self.player.running() {
                    self.player.inner.Pause()?;
                    self.checkpoint()?
                } else if self.player.loaded {
                    self.player.inner.Play()?
                } else if !self.current.is_empty() {
                    self.play(self.current.clone(), self.cfg.position_ms)?
                } else {
                    self.step(1)?
                }
            }
            "next" => self.step(1)?,
            "prev" => self.step(-1)?,
            "mode" => {
                self.cfg.mode = match self.cfg.mode.as_str() {
                    "list" => "one",
                    "one" => "shuffle",
                    _ => "list",
                }
                .into();
                self.queue
                    .shuffle(self.cfg.mode == "shuffle", &self.current);
                self.sync_queue()?;
                self.save()?;
                self.render()
            }
            "left" | "right" | "float" | "lock" | "pin" => {
                if cmd == "lock" {
                    self.cfg.locked = !self.cfg.locked
                } else if cmd == "pin" {
                    self.cfg.pinned = !self.cfg.pinned
                } else {
                    self.cfg.dock = cmd.into();
                    if cmd == "float" {
                        if let Some((x, y)) = self.mini.position() {
                            self.cfg.x = x;
                            self.cfg.y = y.saturating_sub(110);
                        }
                    }
                }
                self.save()?;
                self.place();
                self.sync_settings();
                self.render()
            }
            _ => {}
        }
        Ok(())
    }
    fn scan(&mut self) {
        self.scan_id += 1;
        let version = self.scan_id;
        let mut files = self.cfg.folders.clone();
        files.extend(self.cfg.files.clone());
        self.scanning = true;
        self.emit("patch", &json!({"scanning":true}));
        let root = self.root.clone();
        background(move || {
            let (tracks, skipped) = scan(files, local_records(&root));
            post(Event::Scanned(version, tracks, skipped));
        })
    }
    fn import(&mut self, paths: Vec<PathBuf>) -> Result<()> {
        let mut added = false;
        for path in paths {
            if !path.is_absolute() || !fs::symlink_metadata(&path).is_ok_and(|m| regular(&m)) {
                continue;
            }
            let list = if path.is_dir()
                && !path
                    .file_name()
                    .is_some_and(|s| s.eq_ignore_ascii_case(".rmusic-audio-v1"))
            {
                &mut self.cfg.folders
            } else if path.is_file() && audio_ext(&path).is_some() {
                &mut self.cfg.files
            } else {
                continue;
            };
            if !list.contains(&path) {
                list.push(path);
                added = true;
            }
        }
        ensure!(
            added,
            tr(
                "没有可新增的音频文件或文件夹",
                "No new audio files or folders to add"
            )
        );
        self.save()?;
        self.sync_settings();
        self.scan();
        Ok(())
    }
    fn list(&self, kind: String, arg: String, page: u64, serial: u64) -> Result<()> {
        let api = self.session()?;
        background(move || {
            let data = api.list(&kind, &arg, page);
            post(Event::Remote(
                api.scope().to_owned(),
                kind,
                arg,
                page,
                serial,
                data,
            ))
        });
        Ok(())
    }
    fn write_remote(&self, kind: &str, guid: &str, id: &str, args: Vec<String>) -> Result<()> {
        let api = self.session()?;
        ensure!(
            kind == "new" || !guid.is_empty(),
            tr("请选择有效的歌曲或歌单", "Select a valid track or playlist")
        );
        let (kind, guid, id) = (kind.to_owned(), guid.to_owned(), id.to_owned());
        background(move || {
            let result = api.write(&kind, &guid, &args);
            let change = json!({"kind":kind,"id":id,"guid":guid,"name":args.first()});
            post(Event::Write(api.scope().to_owned(), change, result));
        });
        Ok(())
    }
    fn remote(&mut self, kind: String, q: String, page: u64, serial: u64, data: Page) {
        let mut items = data.items;
        for t in data.tracks {
            if self.deleted.contains(&t.id) || t.scope != self.cfg.scope || t.local() {
                continue;
            }
            items.push(json!(t));
            self.rows.insert(t.id.clone(), t);
        }
        self.emit(
            "remote",
            &json!({"kind":kind,"q":q,"page":page,"serial":serial,"items":items,
                "total":data.total,"received":data.received}),
        );
    }
    fn change_cache(&mut self, path: PathBuf, max: u64) -> Result<()> {
        ensure!(
            max <= 1024 * 1024,
            tr("容量上限为 1 TB", "The maximum size is 1 TB")
        );
        if path != self.cfg.cache_root || self.cache_fallback {
            ensure!(
                self.deleting.is_none(),
                tr(
                    "正在删除歌曲，请稍后再更改缓存目录",
                    "Wait for deletion to finish before changing the cache folder"
                )
            );
            let mut next = Cache::open(&path, max * MIB)?;
            next.active = self.current.clone();
            *self.cache.lock().unwrap() = next;
            self.cfg.cache_root = path;
            self.cache_fallback = false;
        } else {
            self.cache.lock().unwrap().set_limit(max * MIB)?
        }
        self.cfg.max_mib = max;
        for t in self.cache.lock().unwrap().tracks(&self.cfg.scope) {
            self.rows.insert(t.id.clone(), t);
        }
        self.save()?;
        self.sync_settings();
        self.emit("patch", &self.cached());
        self.tell(tr("缓存设置已保存", "Cache settings saved").into());
        Ok(())
    }
    fn configure_hotkeys(&mut self, v: &Value) -> Result<()> {
        let enabled = v["hotkeys"].as_bool().unwrap_or(self.cfg.hotkeys);
        let keys = match v.get("shortcuts") {
            Some(value) => serde_json::from_value(value.clone())?,
            None => self.cfg.shortcuts.clone(),
        };
        if enabled == self.cfg.hotkeys && keys == self.cfg.shortcuts {
            return Ok(());
        }
        keys.validate()?;
        if !self.testing {
            if self.cfg.hotkeys {
                self.cfg.shortcuts.unregister(self.host);
            }
            if enabled {
                if let Err(error) = keys.register(self.host) {
                    if self.cfg.hotkeys && self.cfg.shortcuts.register(self.host).is_err() {
                        self.cfg.hotkeys = false;
                        self.sync_settings();
                        self.save()?;
                        bail!(crate::tr_format!("{error}。原快捷键也已被占用，已关闭全局快捷键", "{error}. The previous shortcut is also unavailable. Global shortcuts are off."));
                    }
                    return Err(error);
                }
            }
        }
        self.cfg.shortcuts = keys;
        self.cfg.hotkeys = enabled;
        Ok(())
    }
    fn ui(&mut self, mut v: Value) -> Result<()> {
        let c = choice(&v, "cmd");
        let id = choice(&v, "id");
        match c.as_str() {
            "ready" => {
                self.sync();
                self.render();
                if !self.notice.is_empty() {
                    self.emit("notice", &self.notice)
                }
            }
            "cover" => self.cover(&id),
            "deleteTrack" if v["confirmed"] == true => self.delete_tracks(vec![id])?,
            "deleteTracks" if v["confirmed"] == true => {
                ensure!(
                    v["scope"] == self.cfg.scope,
                    tr(
                        "请先切换回对应的音乐服务器",
                        "Switch to the matching music server first"
                    )
                );
                self.delete_tracks(serde_json::from_value(v["ids"].take())?)?;
            }
            "recordShortcut" => {
                self.recording_shortcut = self.panel.is_some() && v["value"] == true;
            }
            "play" => {
                let order = v["queue"].as_array().map(|list| {
                    list.iter()
                        .filter_map(|v| v.as_str())
                        .filter(|key| self.rows.contains_key(*key))
                        .map(String::from)
                        .collect::<Vec<_>>()
                });
                self.play(id.clone(), 0)?;
                if let Some(order) = order.filter(|ids| ids.contains(&id)) {
                    self.queue = Queue::new(order, false, self.cfg.mode == "shuffle", &id);
                    self.sync_queue()?
                }
            }
            "queue" => self.edit_queue(
                &choice(&v, "op"),
                &id,
                v["index"].as_u64().unwrap_or_default() as usize,
            )?,
            "reveal" if !self.testing => {
                let path = self
                    .rows
                    .get(&id)
                    .and_then(|t| t.path.as_ref())
                    .filter(|p| p.is_absolute() && p.is_file())
                    .ok_or_else(|| anyhow!(tr("本地文件不存在", "Local file not found")))?;
                reveal(path)?;
            }
            "seek" => {
                if !id.is_empty() && id != self.current {
                    return Ok(());
                }
                let ms = v["ms"].as_u64().unwrap_or_default();
                if self.player.loaded {
                    self.player.seek(ms)?;
                } else if let Some(t) = self.current() {
                    self.cfg.position_ms = ms.min(t.duration);
                    self.save()?;
                }
                self.render();
            }
            "volume" => self.volume(v["value"].as_f64().unwrap_or(0.65), false)?,
            "lyricsVisible" => {
                self.lyrics_visible = v["value"].as_bool().unwrap_or(false);
                self.render()
            }
            "like" => self.favorite(&if id.is_empty() {
                self.current.clone()
            } else {
                id
            })?,
            "checkUpdate" => self.check_update(true),
            "downloadUpdate"
                if !self.testing && !matches!(self.update_state, "checking" | "downloading") =>
            {
                if let (Some(repo), Some(release)) = (update::repository(), self.release.clone()) {
                    self.update_state = "downloading";
                    self.emit("update", &self.update_info());
                    let root = self.root.clone();
                    background(move || {
                        post(Event::UpdateDownloaded(release.download(repo, &root)))
                    });
                }
            }
            "options" => {
                if let Some(auto) = v["autoUpdate"].as_bool() {
                    self.cfg.auto_update = auto;
                    if auto {
                        self.check_update(false);
                    }
                }
                if let Some(value) = v.get("language") {
                    self.cfg.language = serde_json::from_value(value.clone())?;
                    self.update_language();
                }
                if let Some(value) = v.get("themeColor") {
                    self.cfg.theme_color =
                        value.as_str().and_then(ThemeColor::parse).ok_or_else(|| {
                            anyhow!(tr(
                                "主题色应为六位十六进制颜色，例如 #8A68ED",
                                "Enter a six-digit hex color such as #8A68ED"
                            ))
                        })?;
                }
                if let Some(value) = v.get("theme") {
                    self.cfg.theme = serde_json::from_value(value.clone())?;
                    if let Some(panel) = &self.panel {
                        panel.theme(self.light());
                    }
                }
                if v.get("hotkeys").is_some() || v.get("shortcuts").is_some() {
                    self.configure_hotkeys(&v)?;
                }
                if let Some(enabled) = v["miniEnabled"].as_bool() {
                    self.cfg.mini_enabled = enabled;
                }
                if let Some(source) = v.get("musicSource") {
                    self.cfg.music_source =
                        serde_json::from_value(source.clone()).map_err(|_| {
                            anyhow!(tr(
                                "请选择服务器、本地或全部",
                                "Choose Server, Local or All"
                            ))
                        })?;
                }
                if let Some(value) = v["pauseOnLock"].as_bool() {
                    self.cfg.pause_on_lock = value
                }
                if let Some(value) = v["pinned"].as_bool() {
                    self.cfg.pinned = value
                }
                if let Some(value) = v["locked"].as_bool() {
                    self.cfg.locked = value
                }
                if let Some(value) = v["autoHide"].as_bool() {
                    self.cfg.auto_hide = value
                }
                if let Some(value) = v["lyricProgress"].as_bool() {
                    self.cfg.lyric_progress = value
                }
                if let Some(value) = v["opacity"].as_u64() {
                    self.cfg.opacity = value.clamp(45, 100) as u8
                }
                self.save()?;
                self.sync_settings();
                self.place();
                self.render()
            }
            "addFiles" | "addFolder" | "selectCache" if !self.testing => {
                let fd = rfd::FileDialog::new();
                if c == "addFiles" {
                    let Some(files) = fd
                        .add_filter(
                            tr("音频文件", "Audio files"),
                            &[
                                "flac", "mp3", "wav", "wma", "m4a", "aac", "ogg", "opus", "aif",
                                "aiff", "alac",
                            ],
                        )
                        .pick_files()
                    else {
                        return Ok(());
                    };
                    self.import(files)?;
                } else {
                    let Some(folder) = fd.pick_folder() else {
                        return Ok(());
                    };
                    if c == "selectCache" {
                        return self.change_cache(folder, self.cfg.max_mib);
                    }
                    self.import(vec![folder])?;
                }
            }
            "removeFolder" | "removeFile" => {
                let paths = if c == "removeFolder" {
                    &mut self.cfg.folders
                } else {
                    &mut self.cfg.files
                };
                paths.retain(|p| p.to_string_lossy() != id);
                self.save()?;
                self.sync_settings();
                self.scan()
            }
            "rescan" => self.scan(),
            "cache" => self.change_cache(
                self.cfg.cache_root.clone(),
                v["maxMiB"]
                    .as_u64()
                    .ok_or_else(|| anyhow!(tr("请输入有效容量", "Enter a valid size")))?,
            )?,
            "clearCache" => {
                self.cache.lock().unwrap().clear()?;
                self.emit("patch", &self.cached());
                self.tell(tr("已清理可移除的音频缓存", "Cleared unused audio cache").into())
            }
            "connectNavidrome" => {
                let Value::String(password) = v["password"].take() else {
                    return Ok(());
                };
                let password = zeroize::Zeroizing::new(password);
                let address = choice(&v, "address");
                let username = choice(&v, "username");
                self.start_nav(false, move || {
                    Navidrome::connect(&address, &username, password)
                });
            }
            "switchServer" => {
                let server = self.profile(&id)?;
                self.cancel_login();
                let needs_login = server.kind == Kind::Navidrome
                    && !session_store::exists(&server.store(&self.root));
                self.select(Some(server), !needs_login)?;
                if needs_login {
                    self.emit("signInRequired", &self.cfg.active_server());
                } else {
                    self.resume_account();
                }
            }
            "removeServer" => {
                let server = self.profile(&id)?;
                session_store::clear(&server.store(&self.root))?;
                self.cfg.servers.retain(|s| s.scope != id);
                if self.cfg.scope == id {
                    self.cancel_login();
                    self.select(None, false)?;
                } else {
                    self.save()?;
                    self.sync_settings();
                }
            }
            "cancelLogin" => {
                self.cancel_login();
                self.emit("patch", &self.connection());
            }
            "connect" if !self.testing => {
                self.nav_login.take();
                // A deliberate sign-in supersedes any outstanding resume request.
                self.resume_key.take();
                if let Some(login) = &mut self.login {
                    if id.is_empty() || login.id.eq_ignore_ascii_case(&id) {
                        login.show();
                        self.emit("patch", &self.connection());
                        return Ok(());
                    }
                    self.login.take();
                }
                let id = if id.is_empty() {
                    self.cfg.fn_id.clone()
                } else {
                    id
                };
                let mode = if self
                    .cfg
                    .servers
                    .iter()
                    .any(|p| p.kind == Kind::Fnos && p.address.eq_ignore_ascii_case(&id))
                {
                    LoginMode::SwitchAccount
                } else {
                    LoginMode::SignIn
                };
                match Login::open(&self.root, id, mode) {
                    Ok(login) => {
                        self.login = Some(login);
                        self.emit("patch", &self.connection());
                    }
                    Err(e) => self.login_failed(e),
                }
            }
            "disconnect" => {
                self.cancel_login();
                self.session.take();
                self.cfg.auto_connect = false;
                if self.relay.take().is_some() {
                    self.checkpoint()?;
                    self.player.stop();
                }
                self.sync_settings();
                self.emit("patch", &self.connection());
                self.render();
                self.save()?;
                if let Some(profile) = self.cfg.active_server() {
                    session_store::clear(&profile.store(&self.root)).map_err(|_| {
                        anyhow!(tr(
                            "已断开，但未能删除本机保存的登录信息",
                            "Disconnected, but could not remove saved credentials"
                        ))
                    })?;
                }
            }
            "list" => self.list(
                choice(&v, "kind"),
                choice(&v, "q"),
                v["page"].as_u64().unwrap_or(1),
                v["serial"].as_u64().unwrap_or_default(),
            )?,
            "write" => {
                ensure!(
                    v.get("scope").is_none_or(|scope| scope == &self.cfg.scope),
                    tr(
                        "请先切换回对应的音乐服务器",
                        "Switch to the matching music server first"
                    )
                );
                let kind = choice(&v, "kind");
                let guid = choice(&v, "guid");
                let arg = choice(&v, "arg");
                let args = match kind.as_str() {
                    "add" | "remove" => {
                        let ids = if kind == "add" && v["ids"].is_array() {
                            serde_json::from_value::<Vec<String>>(v["ids"].clone())?
                        } else {
                            vec![id.clone()]
                        };
                        ensure!(!ids.is_empty(), tr("请先选择歌曲", "Select songs first"));
                        let mut args = Vec::with_capacity(ids.len());
                        let mut seen = HashSet::new();
                        for key in ids {
                            let t = self.rows.get(&key).ok_or_else(|| {
                                anyhow!(tr("请重新选择曲目", "Select the track again"))
                            })?;
                            ensure!(
                                !t.local() && t.scope == self.cfg.scope,
                                tr(
                                    "请选择当前 NAS 的歌曲",
                                    "Select songs from the current server"
                                )
                            );
                            if seen.insert(&t.guid) {
                                args.push(t.guid.clone());
                            }
                        }
                        args
                    }
                    "delete" => vec![],
                    "new" | "rename" => {
                        ensure!(
                            !arg.is_empty() && arg.chars().count() <= 64,
                            tr("请填写有效的歌单名", "Enter a valid playlist name")
                        );
                        vec![arg]
                    }
                    _ => bail!(tr("不支持的歌单操作", "Unsupported playlist action")),
                };
                self.write_remote(&kind, &guid, &id, args)?
            }
            _ => self.action(&c)?,
        }
        Ok(())
    }
    fn login_failed(&mut self, error: anyhow::Error) {
        let restoring = self.login.take().is_some_and(|l| l.restoring());
        self.emit("patch", &self.connection());
        if restoring {
            self.emit("notice", &error.to_string());
        } else {
            self.emit("loginFailed", &error.to_string());
        }
    }
    fn tick(&mut self, id: usize) -> Result<()> {
        match id {
            1 | 3 => {
                if id == 1
                    && self.player.loaded
                    && self.player.time().0.abs_diff(self.cfg.position_ms) >= 15000
                {
                    self.checkpoint()?;
                }
                if id == 3 {
                    unsafe {
                        KillTimer(self.host, 3);
                    }
                    crate::layout::invalidate();
                }
                let visible = self.mini.visible();
                self.place();
                if visible != self.mini.visible() {
                    self.render()
                }
                if id == 3 {
                    return Ok(());
                }
                if let Some(login) = &mut self.login {
                    if let Err(e) = login.poll() {
                        self.login_failed(e);
                    }
                }
            }
            2 => self.render(),
            4 => {
                unsafe {
                    KillTimer(self.host, 4);
                }
                self.notice.clear();
                self.render()
            }
            5 => {
                unsafe {
                    KillTimer(self.host, 5);
                }
                self.save()?;
            }
            VOLUME_TIMER => {
                // A tick queued before the last wheel step may arrive after SetTimer.
                if let Some(until) = self.volume_until {
                    if let Some(left) = until.checked_duration_since(Instant::now()) {
                        unsafe {
                            SetTimer(self.host, VOLUME_TIMER, left.as_millis() as u32 + 1, None);
                        }
                    } else {
                        self.clear_volume_preview();
                        self.render();
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }
    pub fn handle(&mut self, e: Event) -> Result<()> {
        match e {
            Event::Action(c) => self.action(c)?,
            Event::Hotkey(index) if self.cfg.hotkeys => {
                if let Some(&(action, chord)) = self.cfg.shortcuts.entries().get(index) {
                    if self.recording_shortcut {
                        // Windows consumes registered keys before WebView2 sees keydown.
                        self.emit("recordedShortcut", &chord);
                    } else {
                        self.action(action)?;
                    }
                }
            }
            Event::Timer(n) => self.tick(n)?,
            Event::TaskbarCreated => {
                crate::layout::invalidate();
                self.mini.place(&self.cfg, self.mini_enabled(), true);
                self.render();
            }
            Event::TaskbarChanged if self.mini_enabled() => unsafe {
                // The owner follows Explorer immediately. Only debounce geometry.
                SetTimer(self.host, 3, 150, None);
            },
            Event::WindowMoved => self.remember_window(),
            Event::Resize(k) => {
                if let Some(p) = if k == 2 {
                    self.panel.as_ref()
                } else {
                    self.login.as_ref().map(|l| &l.panel)
                } {
                    p.resize()
                }
                if k == 2 {
                    self.remember_window()
                }
            }
            Event::Close(3) => {
                self.login.take();
                self.emit("patch", &self.connection())
            }
            Event::Close(_) => self.close_panel(false),
            Event::Moved { cursor, left, top } => {
                let (mode, x, y) = mini::finish_move(cursor, left, top);
                self.cfg.x = x;
                self.cfg.y = y;
                self.cfg.dock = mode.into();
                self.place();
                self.render();
                self.save()?;
            }
            Event::Ui(v) => self.ui(v)?,
            Event::Import(paths) => self.import(paths)?,
            Event::Scanned(id, tracks, skipped) if id == self.scan_id => {
                self.scanning = false;
                self.emit("patch", &json!({"scanning":false}));
                if self.local.len() == tracks.len()
                    && tracks.iter().zip(&self.local).all(|(track, id)| {
                        &track.id == id && track.file_stamp == self.rows[id].file_stamp
                    })
                    && skipped == 0
                    && self.root.join("local.json").is_file()
                {
                    self.tell(crate::tr_format!(
                        "本地音乐无变化，共 {} 首",
                        "Local library unchanged · {} tracks",
                        self.local.len()
                    ));
                    return Ok(());
                }
                atomic(&self.root.join("local.json"), &tracks)?;
                self.local.clear();
                self.rows.retain(|_, t| !t.local() || t.id == self.current);
                for t in tracks {
                    self.local.push(t.id.clone());
                    self.rows.insert(t.id.clone(), t);
                }
                if self.queue.automatic {
                    self.queue = Queue::new(
                        self.local.clone(),
                        true,
                        self.cfg.mode == "shuffle",
                        &self.current,
                    );
                } else {
                    self.queue.retain(|id| self.rows.contains_key(id));
                }
                self.reset_pictures();
                if self.panel.is_some() {
                    self.emit("patch", &json!({"library":self.tracks(&self.local),"history":self.tracks(&self.cfg.history),"current":self.current()}));
                }
                self.sync_queue()?;
                self.tell(crate::tr_format!(
                    "找到 {} 首本地音乐{}",
                    "Local tracks found · {}{}",
                    self.local.len(),
                    if skipped > 0 {
                        crate::tr_format!(
                            "，跳过 {skipped} 个不可用路径",
                            ". Skipped {skipped} unavailable paths"
                        )
                    } else {
                        String::new()
                    }
                ));
            }
            Event::UpdateChecked(result, manual) => {
                self.update_state = match result {
                    Ok(latest) => {
                        self.release = latest;
                        if self.release.is_some() {
                            "available"
                        } else {
                            "current"
                        }
                    }
                    Err(e) => {
                        if manual {
                            self.tell(if e.is::<reqwest::Error>() {
                                tr(
                                    "无法检查更新，请检查 GitHub 连接",
                                    "Could not check for updates. Check your connection to GitHub.",
                                )
                                .into()
                            } else {
                                e.to_string()
                            });
                        }
                        "failed"
                    }
                };
                self.emit("update", &self.update_info());
            }
            Event::UpdateDownloaded(result) => {
                self.update_state = "retry";
                if result.is_err() || self.deleting.is_some() {
                    self.emit("update", &self.update_info());
                }
                let prepared = result.map_err(|_| {
                    anyhow!(tr(
                        "更新准备失败，请检查网络和安装目录写入权限",
                        "Could not prepare the update. Check your connection and folder permissions."
                    ))
                })?;
                if !self.testing {
                    ensure!(
                        self.deleting.is_none(),
                        tr("请等待删除完成后重试", "Retry after deletion finishes.")
                    );
                    if let Err(error) = self.checkpoint() {
                        self.emit("update", &self.update_info());
                        return Err(error);
                    }
                    self.upgrade = Some(prepared);
                }
            }
            Event::NavLogin(key, result) => {
                let Some((_, restoring)) = self.nav_login.filter(|(id, _)| *id == key) else {
                    return Ok(());
                };
                self.nav_login = None;
                match result {
                    Ok(api) => {
                        let profile = api.server.clone();
                        if restoring && profile.scope != self.cfg.scope {
                            return Ok(());
                        }
                        let saved = restoring || api.remember(&self.root).is_ok();
                        self.connected(profile, Arc::new(api), restoring, saved)?;
                    }
                    Err(error) => {
                        self.emit("patch", &self.connection());
                        self.emit(
                            if restoring { "notice" } else { "loginFailed" },
                            &error.to_string(),
                        );
                    }
                }
            }
            Event::LoginReady(key, credentials) => {
                let Some(login) = self.login.as_mut().filter(|l| l.key == key) else {
                    return Ok(());
                };
                if login.begin_check(&credentials) {
                    let id = login.id.clone();
                    self.emit("patch", &self.connection());
                    background(move || post(Event::Login(key, credentials.verify(&id))));
                }
            }
            Event::Login(key, result) => {
                let from_store = self.resume_key == Some(key);
                let (id, restoring) = if from_store {
                    self.resume_key.take();
                    let Some(id) = self.cfg.resume_id() else {
                        return Ok(());
                    };
                    (id.to_owned(), true)
                } else {
                    let Some(login) = self.login.as_ref().filter(|l| l.key == key && l.checking())
                    else {
                        return Ok(());
                    };
                    (login.id.clone(), login.restoring())
                };
                let s = match result {
                    Ok(s) if restoring && s.scope != self.cfg.scope => {
                        self.login_failed(anyhow!(tr(
                            "飞牛账号已变更，请手动确认登录",
                            "The fnOS account changed. Sign in to confirm."
                        )));
                        return Ok(());
                    }
                    Ok(s) => s,
                    Err(e) if from_store => {
                        // A different relay must obtain its own authorization via
                        // FN Connect. Never forward the saved cookie to a redirect.
                        if e.is::<fn_api::ReauthorizationRequired>() {
                            if let Some(p) = self.cfg.active_server() {
                                let _ = session_store::clear(&p.store(&self.root));
                            }
                        }
                        self.restore_with(|root, id| Login::open(root, id, LoginMode::Restore));
                        return Ok(());
                    }
                    Err(e) => {
                        self.login_failed(e);
                        return Ok(());
                    }
                };
                self.login.take();
                let profile = Server {
                    kind: Kind::Fnos,
                    address: id,
                    username: s.user.clone(),
                    scope: s.scope.clone(),
                };
                let saved = from_store
                    || s.remember(&profile.store(&self.root), &profile.address)
                        .is_ok();
                self.connected(profile, Arc::new(s), restoring, saved)?;
            }
            Event::Remote(scope, kind, q, page, serial, result)
                if scope == self.cfg.scope && self.session.is_some() =>
            {
                match result {
                    Ok(v) => self.remote(kind, q, page, serial, v),
                    Err(_) if matches!(kind.as_str(), "albumInfo" | "artistInfo") => {
                        // Keep the working track list if this version lacks detail metadata.
                        self.emit(
                            "remote",
                            &json!({"kind":kind,"q":q,"serial":serial,"items":[]}),
                        );
                    }
                    Err(e) => {
                        self.emit(
                            "remoteError",
                            &json!({"serial":serial,"message":e.to_string()}),
                        );
                    }
                }
            }
            Event::TracksDeleted(ids, result) => self.finish_delete(ids, result)?,
            Event::Write(scope, change, result)
                if scope == self.cfg.scope && self.session.is_some() =>
            {
                result?;
                let kind = choice(&change, "kind");
                let id = choice(&change, "id");
                if kind == "like" || kind == "unlike" {
                    if let Some(t) = self.rows.get_mut(&id) {
                        t.favorite = kind == "like"
                    }
                }
                self.emit("written", &change);
                self.render();
                self.tell(tr("已同步至音乐服务器", "Synced with music server").into())
            }
            Event::Lyrics(id, lines) if id == self.current && !lines.is_empty() => {
                self.lyrics = lines;
                self.emit("lyrics", &self.lyrics);
                self.render()
            }
            Event::Cover(epoch, id, data) if epoch == self.cover_epoch => {
                self.requests.remove(&id);
                if let Some(pic) = Picture::new(data) {
                    if self.panel.is_some() {
                        self.pictures
                            .lock()
                            .unwrap()
                            .insert(id.clone(), pic.clone());
                        self.emit("cover", &json!([id, pic.url]));
                    }
                    if id == self.current {
                        self.change_image(Some(pic));
                        self.emit("picture", &self.picture);
                        self.render()
                    }
                } else {
                    self.emit("cover", &json!([id, ""]));
                }
            }
            Event::Artwork(revision, image, thumbnail) if revision == self.revision => {
                if let Some(pic) = thumbnail {
                    let _ = self.player.set_thumbnail(&pic);
                }
                self.mini.set_cover(image);
            }
            Event::Info(s) => self.tell(s),
            Event::Cache if self.panel.is_some() => self.emit("patch", &self.cached()),
            Event::State => {
                self.player.resume_when_ready()?;
                self.render();
            }
            Event::Failed => {
                self.player.stop();
                self.relay = None;
                self.tell(
                    tr(
                        "播放失败，请检查网络、文件和系统解码器",
                        "Playback failed. Check the network, file and system codecs.",
                    )
                    .into(),
                )
            }
            Event::Ended if self.player.loaded => {
                if self.cfg.mode == "one" {
                    self.player.seek(0)?;
                    self.player.inner.Play()?
                } else {
                    self.step(1)?
                }
            }
            _ => {}
        }
        Ok(())
    }
    pub fn boot(&mut self, full: bool) -> Result<()> {
        if self.cfg.hotkeys && !self.testing {
            if let Err(error) = self.cfg.shortcuts.register(self.host) {
                self.cfg.hotkeys = false;
                self.tell(error.to_string());
            }
        }
        unsafe {
            SetTimer(self.host, 1, 1500, None);
        }
        if full || !self.cfg.mini_enabled {
            self.show_full()?
        }
        if (self.local.is_empty()
            || self
                .local
                .iter()
                .any(|id| self.rows[id].file_stamp.is_none()))
            && (!self.cfg.files.is_empty() || !self.cfg.folders.is_empty())
        {
            self.scan()
        }
        self.place();
        self.render();
        if !self.testing {
            self.resume_account();
            if self.cfg.auto_update {
                self.check_update(false);
            }
        }
        Ok(())
    }
    fn update_language(&mut self) {
        if self.cfg.language.apply() {
            self.notice.clear();
            if !self.testing {
                unsafe { shell::tray(self.host, true) }
            }
            self.mini.place(&self.cfg, self.mini_enabled(), true);
        }
    }

    fn profile(&self, scope: &str) -> Result<Server> {
        self.cfg
            .servers
            .iter()
            .find(|p| p.scope == scope)
            .cloned()
            .ok_or_else(|| anyhow!(tr("找不到该服务器", "Server not found")))
    }
    fn cancel_login(&mut self) {
        self.login.take();
        self.resume_key.take();
        self.nav_login.take();
    }
    fn start_nav(
        &mut self,
        restoring: bool,
        connect: impl FnOnce() -> Result<Navidrome> + Send + 'static,
    ) {
        self.cancel_login();
        let key = uuid::Uuid::new_v4();
        self.nav_login = Some((key, restoring));
        self.emit("patch", &self.connection());
        background(move || post(Event::NavLogin(key, connect())));
    }

    /// Switch offline data immediately. Keep local tracks and local playback intact.
    fn set_profile(&mut self, next: Option<Server>) -> Result<()> {
        let old = self.cfg.scope.clone();
        self.session.take();
        if let Some(server) = next {
            self.cfg.select_server(server);
        } else {
            self.cfg.scope.clear();
            self.cfg.username.clear();
            self.cfg.fn_id.clear();
            self.cfg.auto_connect = false;
        }
        if old == self.cfg.scope {
            return Ok(());
        }
        self.rows.retain(|_, t| t.local());
        self.queue.retain(|k| self.rows.contains_key(k));
        if self.current().is_none() {
            self.relay = None;
            self.player.stop();
            self.cache.lock().unwrap().active.clear();
            self.set_current(String::new());
            self.cfg.position_ms = 0;
            self.load_media_info();
        }
        self.reset_pictures();
        for t in self.cache.lock().unwrap().tracks(&self.cfg.scope) {
            self.rows.insert(t.id.clone(), t);
        }
        self.queue.save(&self.root, &self.rows)
    }
    fn select(&mut self, profile: Option<Server>, auto_connect: bool) -> Result<()> {
        self.set_profile(profile)?;
        self.cfg.auto_connect = auto_connect;
        self.sync();
        self.render();
        self.save()
    }
    fn connected(
        &mut self,
        server: Server,
        api: Library,
        restoring: bool,
        remembered: bool,
    ) -> Result<()> {
        if !remembered {
            let _ = session_store::clear(&server.store(&self.root));
        }
        self.set_profile(Some(server))?;
        self.session = Some(api);
        if let Some(track) = self.current().filter(|t| !t.local()).cloned() {
            if self.picture.is_empty() {
                self.cover(&track.id);
            }
            if self.lyrics.is_empty() {
                self.load_lyrics(track);
            }
        }
        let saved = self.save();
        self.sync();
        self.render();
        if !restoring {
            self.emit("connected", &true);
        }
        saved.map_err(|_| {
            anyhow!(tr(
                "已连接，但未能保存本机设置",
                "Connected, but settings could not be saved"
            ))
        })?;
        ensure!(remembered, tr("已连接，但 Windows 未能保存登录信息，重启后请重新登录","Connected, but Windows could not save the credentials. Sign in again after restarting."));
        if !restoring {
            self.tell(tr("已连接音乐服务器", "Server connected").into());
        }
        Ok(())
    }
    fn resume_account(&mut self) {
        if !self.cfg.auto_connect {
            return;
        }
        let Some(server) = self.cfg.active_server().cloned() else {
            return;
        };
        if server.kind == Kind::Navidrome {
            let root = self.root.clone();
            self.start_nav(true, move || Navidrome::resume(&root, &server));
            return;
        }
        let Some(key) = self.begin_saved_resume() else {
            self.restore_with(|root, id| Login::open(root, id, LoginMode::Restore));
            return;
        };
        let root = server.store(&self.root);
        let id = self.cfg.fn_id.clone();
        let scope = self.cfg.scope.clone();
        background(move || post(Event::Login(key, Session::resume(&root, &id, &scope))));
    }
    pub(crate) fn begin_saved_resume(&mut self) -> Option<uuid::Uuid> {
        self.cfg.resume_id()?;
        if !session_store::exists(&self.cfg.active_server()?.store(&self.root)) {
            return None;
        }
        let key = uuid::Uuid::new_v4();
        self.resume_key = Some(key);
        self.emit("patch", &self.connection());
        Some(key)
    }
    pub(crate) fn restore_with(
        &mut self,
        open: impl FnOnce(&std::path::Path, String) -> Result<Login>,
    ) {
        let Some(id) = self.cfg.resume_id() else {
            return;
        };
        // Resolve the WAN route again using this ID's official WebView profile.
        // A saved username never grants access.
        match open(&self.root, id.to_owned()) {
            Ok(login) => {
                self.login = Some(login);
                self.emit("patch", &self.connection());
            }
            Err(_) => {
                self.emit("patch", &self.connection());
                self.emit(
                    "notice",
                    &tr(
                        "飞牛自动连接失败，请手动连接",
                        "Could not reconnect to fnOS. Sign in manually.",
                    ),
                )
            }
        }
    }
    pub fn shutdown(&mut self) {
        self.clear_volume_preview();
        self.mini.place(&self.cfg, false, false);
        self.remember_window();
        if self.cfg.hotkeys && !self.testing {
            self.cfg.shortcuts.unregister(self.host);
        }
        let _ = self.checkpoint();
        self.player.stop();
        self.relay = None;
        self.panel.take();
        self.login.take();
        if let Ok(mut c) = self.cache.lock() {
            c.active.clear();
            let _ = c.trim(0);
        }
    }
}
