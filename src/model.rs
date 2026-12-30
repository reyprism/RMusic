use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::Write,
    os::windows::{ffi::OsStrExt, fs::MetadataExt},
    path::{Path, PathBuf},
};
use windows::{
    core::HSTRING,
    Storage::{
        FileProperties::{ThumbnailMode, ThumbnailType},
        StorageFile,
        Streams::DataReader,
    },
};
use windows_sys::Win32::Storage::FileSystem::{
    MoveFileExW, FILE_ATTRIBUTE_REPARSE_POINT, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
};

pub const MIB: u64 = 1_048_576;
pub fn hash(value: &str) -> String {
    format!("{:x}", Sha256::digest(value.as_bytes()))
}
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
pub fn atomic<T: Serialize>(path: &Path, data: &T) -> Result<()> {
    atomic_write(path, |file| Ok(serde_json::to_writer(file, data)?))
}
pub fn atomic_write(path: &Path, encode: impl FnOnce(&mut fs::File) -> Result<()>) -> Result<()> {
    let tmp = path.with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
    let write = || -> Result<()> {
        let mut f = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&tmp)?;
        encode(&mut f)?;
        f.flush()?;
        f.sync_all()?;
        drop(f);
        let w = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
        if unsafe {
            MoveFileExW(
                w(&tmp).as_ptr(),
                w(path).as_ptr(),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        } == 0
        {
            return Err(std::io::Error::last_os_error().into());
        }
        Ok(())
    };
    let result = write();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}
pub fn regular(meta: &fs::Metadata) -> bool {
    meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0
}

#[derive(Serialize, Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct Artist {
    pub name: String,
    pub guid: String,
}

#[derive(Serialize, Deserialize, Default, Debug, Clone)]
#[serde(default, rename_all = "camelCase")]
pub struct Track {
    pub id: String,
    pub title: String,
    pub artist: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub artists: Vec<Artist>,
    pub album: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub album_guid: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub album_artist: String,
    pub duration: u64,
    pub track_number: u32,
    pub year: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_stamp: Option<(u64, u64)>,
    pub format: String,
    pub path: Option<PathBuf>,
    pub guid: String,
    pub cover_id: String,
    pub favorite: bool,
    pub is_cue: bool,
    pub scope: String,
}
impl Track {
    pub fn local(&self) -> bool {
        self.path.is_some()
    }
    pub fn slug(&self) -> String {
        let title = if self.title == "未命名" {
            crate::i18n::tr("未命名", "Untitled")
        } else {
            &self.title
        };
        let artist = if self.artist == "未知歌手" {
            crate::i18n::tr("未知歌手", "Unknown artist")
        } else {
            &self.artist
        };
        format!("{title} · {artist}")
    }
}
// Normal bounds use WINDOWPLACEMENT workspace coordinates, independent of the mini.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowState {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub maximized: bool,
}
#[derive(Serialize, Deserialize, Debug, Default, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum MusicSource {
    #[default]
    All,
    Nas,
    Local,
}
#[derive(Serialize, Deserialize, Debug, Default, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    System,
    Dark,
    Light,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(from = "serde_json::Value", into = "String")]
pub struct ThemeColor(pub [u8; 3]);

impl Default for ThemeColor {
    fn default() -> Self {
        Self([0x8a, 0x68, 0xed])
    }
}
impl ThemeColor {
    pub fn parse(value: &str) -> Option<Self> {
        let hex = value.strip_prefix('#')?;
        if hex.len() != 6 || !hex.bytes().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let [_, r, g, b] = u32::from_str_radix(hex, 16).ok()?.to_be_bytes();
        Some(Self([r, g, b]))
    }
}
impl From<ThemeColor> for String {
    fn from(ThemeColor([r, g, b]): ThemeColor) -> Self {
        format!("#{r:02X}{g:02X}{b:02X}")
    }
}
impl From<serde_json::Value> for ThemeColor {
    fn from(value: serde_json::Value) -> Self {
        // A bad color in an existing settings file must not block startup.
        value.as_str().and_then(Self::parse).unwrap_or_default()
    }
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub language: crate::i18n::Language,
    pub auto_update: bool,
    pub servers: Vec<crate::provider::Server>,
    pub theme: Theme,
    pub theme_color: ThemeColor,
    pub hotkeys: bool,
    pub shortcuts: crate::shortcuts::Shortcuts,
    pub mini_enabled: bool,
    pub position_ms: u64,
    pub music_source: MusicSource,
    pub pause_on_lock: bool,
    pub fn_id: String,
    #[serde(alias = "fnAutoConnect")]
    pub auto_connect: bool,
    pub scope: String,
    pub username: String,
    pub cache_root: PathBuf,
    pub max_mib: u64,
    pub volume: f64,
    pub mode: String,
    pub dock: String,
    pub x: i32,
    pub y: i32,
    pub pinned: bool,
    pub locked: bool,
    pub opacity: u8,
    pub window: Option<WindowState>,
    pub lyric_progress: bool,
    pub folders: Vec<PathBuf>,
    pub files: Vec<PathBuf>,
    pub favorites: HashSet<String>,
    pub history: Vec<String>,
    pub last: String,
    pub auto_hide: bool,
}
pub fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("LOCALAPPDATA").expect("LOCALAPPDATA")).join("RMusic")
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            language: Default::default(),
            auto_update: true,
            servers: Vec::new(),
            theme: Theme::System,
            theme_color: ThemeColor::default(),
            hotkeys: false,
            shortcuts: Default::default(),
            mini_enabled: true,
            position_ms: 0,
            music_source: MusicSource::All,
            pause_on_lock: true,
            fn_id: String::new(),
            auto_connect: true,
            scope: String::new(),
            username: String::new(),
            cache_root: home().join("Cache"),
            max_mib: 5120,
            volume: 0.65,
            mode: "list".into(),
            dock: "right".into(),
            x: 0,
            y: 0,
            pinned: true,
            locked: false,
            opacity: 96,
            window: None,
            lyric_progress: true,
            folders: vec![],
            files: vec![],
            favorites: HashSet::new(),
            history: vec![],
            last: String::new(),
            auto_hide: true,
        }
    }
}
impl Settings {
    pub fn resume_id(&self) -> Option<&str> {
        (self.auto_connect && !self.fn_id.is_empty() && !self.scope.is_empty())
            .then_some(self.fn_id.as_str())
    }
    pub fn read(root: &Path) -> Result<Self> {
        fs::create_dir_all(root)?;
        let cfg = root.join("settings.json");
        if !cfg.exists() {
            return Ok(Self::default());
        }
        let s: Self = serde_json::from_slice(&fs::read(cfg)?).context(crate::i18n::tr(
            "设置损坏，已保留原文件",
            "Damaged settings. The original file has been kept.",
        ))?;
        if s.max_mib > 1024 * 1024 || !s.cache_root.is_absolute() {
            bail!(crate::i18n::tr("缓存设置无效", "Invalid cache settings"))
        }
        Ok(s)
    }
}

const FORMATS: &[&str] = &[
    "mp3", "flac", "wav", "aac", "m4a", "wma", "ogg", "opus", "alac", "aif", "aiff", "mp4",
];
pub fn audio_ext(path: &Path) -> Option<String> {
    let s = path.extension()?.to_str()?.to_ascii_lowercase();
    FORMATS.contains(&s.as_str()).then_some(s)
}
fn storage(path: &Path) -> windows::core::Result<StorageFile> {
    StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_os_str()))?.get()
}
fn read_track(path: PathBuf, ext: String) -> Track {
    let label = path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();
    let (artist, title) = label.split_once(" - ").unwrap_or(("未知歌手", &label));
    let mut t = Track {
        id: format!("pc:{}", hash(&path.to_string_lossy().to_lowercase())),
        title: title.to_string(),
        artist: artist.to_string(),
        album: path
            .parent()
            .and_then(Path::file_name)
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        format: ext.to_uppercase(),
        ..Track::default()
    };
    if let Ok(p) = storage(&path).and_then(|f| f.Properties()?.GetMusicPropertiesAsync()?.get()) {
        if let Ok(s) = p.Title() {
            if !s.is_empty() {
                t.title = s.to_string_lossy()
            }
        }
        if let Ok(s) = p.Artist() {
            if !s.is_empty() {
                t.artist = s.to_string_lossy()
            }
        }
        if let Ok(s) = p.Album() {
            if !s.is_empty() {
                t.album = s.to_string_lossy()
            }
        }
        if let Ok(s) = p.AlbumArtist() {
            t.album_artist = s.to_string_lossy()
        }
        t.track_number = p.TrackNumber().unwrap_or_default();
        t.year = p.Year().unwrap_or_default();
        if let Ok(d) = p.Duration() {
            t.duration = (d.Duration.max(0) / 10000) as u64
        }
    }
    t.path = Some(path);
    t
}
pub fn local_records(root: &Path) -> Vec<Track> {
    fs::read(root.join("local.json"))
        .ok()
        .and_then(|data| serde_json::from_slice(&data).ok())
        .unwrap_or_default()
}
pub fn scan(mut inputs: Vec<PathBuf>, previous: Vec<Track>) -> (Vec<Track>, usize) {
    let mut previous: HashMap<_, _> = previous
        .into_iter()
        .filter_map(|t| Some((t.path.clone()?, t)))
        .collect();
    let mut seen = HashSet::new();
    let mut data = Vec::new();
    let mut skipped = 0;
    while let Some(p) = inputs.pop() {
        let Ok(meta) = fs::symlink_metadata(&p) else {
            skipped += 1;
            continue;
        };
        if !regular(&meta) || !seen.insert(p.to_string_lossy().to_lowercase()) {
            continue;
        }
        if meta.is_dir() {
            if p.file_name()
                .is_some_and(|s| s.eq_ignore_ascii_case(".rmusic-audio-v1"))
            {
                continue;
            }
            if let Ok(d) = p.read_dir() {
                inputs.extend(d.flatten().map(|v| v.path()))
            } else {
                skipped += 1
            }
        } else if let Some(ext) = audio_ext(&p) {
            let stamp = Some((meta.last_write_time(), meta.file_size()));
            let mut track = previous
                .remove(&p)
                .filter(|t| t.file_stamp == stamp)
                .unwrap_or_else(|| read_track(p, ext));
            track.file_stamp = stamp;
            data.push(track);
        }
    }
    data.sort_by_cached_key(|t| t.title.to_lowercase());
    (data, skipped)
}
pub fn thumb(p: &Path) -> Result<Vec<u8>> {
    if let Ok(th) = storage(p).and_then(|f| {
        f.GetThumbnailAsyncOverloadDefaultOptions(ThumbnailMode::MusicView, 384)?
            .get()
    }) {
        if th.Type()? == ThumbnailType::Image && (1..=2 * MIB).contains(&th.Size()?) {
            let r = DataReader::CreateDataReader(&th.GetInputStreamAt(0)?)?;
            let loaded = r.LoadAsync(th.Size()? as u32)?.get()?;
            let mut bytes = vec![0; loaded as usize];
            r.ReadBytes(&mut bytes)?;
            return Ok(bytes);
        }
    }
    if let Some(dir) = p.parent() {
        for cp in [
            p.with_extension("jpg"),
            dir.join("cover.jpg"),
            dir.join("folder.jpg"),
            dir.join("cover.png"),
        ] {
            if fs::metadata(&cp).is_ok_and(|m| m.len() < 2 * MIB) {
                return Ok(fs::read(cp)?);
            }
        }
    }
    bail!(crate::i18n::tr("没有封面", "No artwork"))
}
pub fn parse_lrc(s: &str) -> Vec<(u64, String)> {
    let mut result = vec![];
    let mut offset = 0i64;
    for line in s.lines() {
        let mut tail = line.trim_start_matches('\u{feff}').trim();
        let mut stamps = vec![];
        while let Some((tag, text)) = tail.strip_prefix('[').and_then(|s| s.split_once(']')) {
            tail = text.trim_start();
            let Some((m, sec)) = tag.split_once(':') else {
                continue;
            };
            if m == "offset" {
                offset = sec.parse().unwrap_or_default();
                continue;
            }
            if let (Ok(m), Ok(sec)) = (m.parse::<u32>(), sec.parse::<f64>()) {
                if (0.0..60.0).contains(&sec) {
                    stamps.push(m as u64 * 60000 + (sec * 1000.).round() as u64)
                }
            }
        }
        if !tail.is_empty() {
            for time in stamps {
                result.push((time, tail.to_string()))
            }
        }
    }
    for (t, _) in &mut result {
        *t = t.saturating_add_signed(offset)
    }
    result.sort_by_key(|v| v.0);
    // Keep the source line first, even for translations in a separate LRC block.
    let mut grouped: Vec<(u64, String)> = Vec::with_capacity(result.len());
    for (ms, text) in result {
        if let Some((_, lines)) = grouped.last_mut().filter(|(t, _)| *t == ms) {
            if !lines.lines().any(|line| line == text) {
                lines.push('\n');
                lines.push_str(&text);
            }
        } else {
            grouped.push((ms, text));
        }
    }
    grouped
}
// Plain LRC has line timestamps. Both renderers use the same per-mille fill.
pub fn lyric_position(lines: &[(u64, String)], ms: u64, duration: u64) -> (Option<usize>, u16) {
    let next = lines.partition_point(|(t, _)| *t <= ms);
    let Some(i) = next.checked_sub(1) else {
        return (None, 0);
    };
    let start = lines[i].0;
    let span = match lines.get(next) {
        Some((end, _)) => end - start,
        None if duration > start => duration - start,
        None => 4000,
    };
    (
        Some(i),
        (((ms - start) as u128 * 1000 / span as u128).min(1000)) as u16,
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn multiple_timestamps() {
        assert_eq!(
            parse_lrc("[offset:-250]\n[00:00.10][01:05.431]test"),
            vec![(0, "test".into()), (65181, "test".into())]
        )
    }
    #[test]
    fn lyric_clock_handles_repeats_seek_and_unknown_duration() {
        let lines = parse_lrc("[00:01][00:03]repeat\n[00:03]second");
        assert_eq!(lyric_position(&lines, 900, 5000), (None, 0));
        assert_eq!(lyric_position(&lines, 2000, 5000), (Some(0), 500));
        assert_eq!(lines[1].1, "repeat\nsecond");
        assert_eq!(lyric_position(&lines, 3000, 5000), (Some(1), 0));
        assert_eq!(lyric_position(&lines, 5000, 5000), (Some(1), 1000));
        assert_eq!(lyric_position(&lines, 5000, 0), (Some(1), 500));
        assert_eq!(lyric_position(&lines, 1000, 0), (Some(0), 0));
    }
    #[test]
    fn scan_reuses_only_unmodified_files() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("test.mp3");
        fs::write(&file, b"old").unwrap();
        let inputs = vec![file.clone(), root.path().to_owned()];
        let (mut tracks, _) = scan(inputs.clone(), vec![]);
        assert_eq!(tracks.len(), 1);
        tracks[0].title = "cached".into();
        let (tracks, _) = scan(inputs.clone(), tracks);
        assert_eq!(tracks[0].title, "cached");
        fs::write(&file, b"changed").unwrap();
        let (tracks, _) = scan(inputs.clone(), tracks);
        assert_ne!(tracks[0].title, "cached");
        fs::remove_file(file).unwrap();
        assert!(scan(inputs, tracks).0.is_empty());
    }
    #[test]
    fn theme_color_round_trips_without_breaking_old_or_invalid_settings() {
        for json in [
            "{}",
            r##"{"themeColor":"#ff00zz"}"##,
            r#"{"themeColor":33}"#,
        ] {
            let settings: Settings = serde_json::from_str(json).unwrap();
            assert_eq!(String::from(settings.theme_color), "#8A68ED");
        }
        let color = ThemeColor::parse("#08b6ab").unwrap();
        assert_eq!(color.0, [8, 182, 171]);
        assert_eq!(serde_json::to_value(color).unwrap(), "#08B6AB");
        for invalid in ["#123", "ffffff", "#+00123", "#112233ff", "#颜色"] {
            assert_eq!(ThemeColor::parse(invalid), None);
        }
    }
    #[test]
    fn legacy_settings_keep_mini_position() {
        let cfg: Settings = serde_json::from_str(r#"{"x":-1300,"y":120,"opacity":78}"#).unwrap();
        assert!(cfg.lyric_progress && cfg.window.is_none());
        assert_eq!(cfg.music_source, MusicSource::All);
        assert!(cfg.pause_on_lock);
        assert!(cfg.mini_enabled && !cfg.hotkeys);
        assert_eq!(cfg.shortcuts, crate::shortcuts::Shortcuts::default());
        assert_eq!((cfg.x, cfg.y, cfg.opacity), (-1300, 120, 78));
    }
    #[test]
    fn only_restore_a_previously_connected_account() {
        let mut cfg: Settings =
            serde_json::from_str(r#"{"fnId":"demo","username":"user"}"#).unwrap();
        assert!(cfg.resume_id().is_none());
        cfg.scope = "scope".into();
        assert_eq!(cfg.resume_id(), Some("demo"));
        cfg.auto_connect = false;
        let saved: Settings = serde_json::from_slice(&serde_json::to_vec(&cfg).unwrap()).unwrap();
        assert!(saved.resume_id().is_none());
    }
    #[test]
    fn extensions() {
        assert_eq!(audio_ext(Path::new("a.FLAC")).as_deref(), Some("flac"));
        assert!(audio_ext(Path::new("b.lrc")).is_none())
    }
}
