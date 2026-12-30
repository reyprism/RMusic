//! FIFO by completion. Reads never change sequence. Only manifest-owned audio is removable.
use crate::model::{atomic, audio_ext, hash, regular, Track};
use anyhow::{bail, ensure, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
pub type SharedCache = Arc<Mutex<Cache>>;
const FOLDER: &str = ".rmusic-audio-v1";
const INDEX: &str = "index.json";
#[derive(Clone, Serialize, Deserialize)]
struct Entry {
    track: Track,
    bytes: u64,
    ext: String,
}
impl Entry {
    fn path(&self, dir: &Path) -> PathBuf {
        dir.join(format!("{}.{}", hash(&self.track.id), self.ext))
    }
    fn valid(&self, dir: &Path) -> bool {
        !self.track.local()
            && !self.track.guid.is_empty()
            && self.bytes > 0
            && audio_ext(Path::new(&format!("a.{}", self.ext))).as_ref() == Some(&self.ext)
            && fs::symlink_metadata(self.path(dir))
                .is_ok_and(|m| regular(&m) && m.is_file() && m.len() == self.bytes)
    }
    fn remove_file(&self, dir: &Path, active: &str) -> Result<()> {
        ensure!(
            self.track.id != active,
            crate::i18n::tr("歌曲缓存仍被占用", "Cached song is still in use")
        );
        let path = self.path(dir);
        if path.try_exists()? {
            ensure!(
                self.valid(dir),
                crate::i18n::tr(
                    "缓存文件已被替换，已跳过删除",
                    "Cache file replaced. Deletion skipped."
                )
            );
            fs::remove_file(path)?;
        }
        Ok(())
    }
}

pub struct Cache {
    dir: PathBuf,
    limit: u64,
    rows: Vec<Entry>,
    pub active: String,
    writing: Option<(String, String)>, // unique transfer name and scoped track ID
}
fn check(dir: &Path) -> Result<()> {
    let m = fs::symlink_metadata(dir)?;
    ensure!(
        m.is_dir() && regular(&m),
        crate::i18n::tr(
            "缓存目录不能是符号链接或联接点",
            "The cache directory cannot be a symbolic link or junction"
        )
    );
    Ok(())
}
impl Cache {
    pub fn open(base: &Path, limit: u64) -> Result<Self> {
        let dir = base.join(FOLDER);
        fs::create_dir_all(&dir)?;
        check(&dir)?;
        let idx = dir.join(INDEX);
        let mut rows: Vec<Entry> = if idx.exists() {
            ensure!(
                regular(&fs::symlink_metadata(&idx)?),
                crate::i18n::tr("索引不能是链接", "The index cannot be a link")
            );
            serde_json::from_slice(&fs::read(&idx)?)?
        } else {
            vec![]
        };
        rows.retain(|e| e.valid(&dir));
        let mut c = Self {
            dir,
            limit,
            rows,
            active: String::new(),
            writing: None,
        };
        c.save()?;
        // A crash can only leave app-owned, UUID-named incomplete transfers.
        for f in fs::read_dir(&c.dir)?.flatten() {
            let n = f.file_name().to_string_lossy().to_string();
            if n.strip_prefix("rm-")
                .and_then(|s| s.strip_suffix(".part"))
                .is_some_and(|s| uuid::Uuid::parse_str(s).is_ok())
                && f.file_type().is_ok_and(|t| t.is_file())
            {
                let _ = fs::remove_file(f.path());
            }
        }
        c.trim(0)?;
        Ok(c)
    }
    fn save(&self) -> Result<()> {
        check(&self.dir)?;
        atomic(&self.dir.join(INDEX), &self.rows)
    }
    pub fn tracks(&self, scope: &str) -> Vec<Track> {
        self.rows
            .iter()
            .rev()
            .filter(|r| r.track.scope == scope)
            .map(|r| r.track.clone())
            .collect()
    }
    pub fn total(&self) -> u64 {
        self.rows.iter().map(|v| v.bytes).sum()
    }
    pub fn find(&self, id: &str) -> Option<PathBuf> {
        if check(&self.dir).is_err() {
            return None;
        }
        self.rows
            .iter()
            .find(|v| v.track.id == id && v.valid(&self.dir))
            .map(|e| e.path(&self.dir))
    }
    pub fn set_limit(&mut self, bytes: u64) -> Result<()> {
        self.limit = bytes;
        self.trim(0)
    }
    pub fn clear(&mut self) -> Result<()> {
        let old = self.limit;
        self.limit = 0;
        let ret = self.trim(0);
        self.limit = old;
        ret
    }
    fn is_writing(&self, name: &str) -> bool {
        self.writing
            .as_ref()
            .is_some_and(|(current, _)| current == name)
    }
    pub fn remove_tracks(&mut self, ids: &HashSet<&str>) -> Result<()> {
        if self
            .writing
            .as_ref()
            .is_some_and(|(_, track)| ids.contains(track.as_str()))
        {
            self.writing = None;
        }
        if !self.rows.iter().any(|e| ids.contains(e.track.id.as_str())) {
            return Ok(());
        }
        check(&self.dir)?;
        let mut result = Ok(());
        let before = self.rows.len();
        self.rows.retain(|entry| {
            if !ids.contains(entry.track.id.as_str()) {
                return true;
            }
            match entry.remove_file(&self.dir, &self.active) {
                Ok(()) => false,
                Err(error) => {
                    result = Err(error);
                    true
                }
            }
        });
        if self.rows.len() != before {
            self.save()?;
        }
        result
    }
    pub fn trim(&mut self, reserve: u64) -> Result<()> {
        check(&self.dir)?;
        if reserve > self.limit {
            bail!(crate::i18n::tr(
                "单曲超过容量上限",
                "Track exceeds the cache limit"
            ))
        }
        let mut changed = false;
        while self.total() > self.limit - reserve {
            let Some(i) = self.rows.iter().position(|e| e.track.id != self.active) else {
                break;
            };
            let entry = &self.rows[i];
            if entry.valid(&self.dir) {
                fs::remove_file(entry.path(&self.dir))?;
            }
            self.rows.remove(i);
            changed = true;
        }
        if changed {
            self.save()?
        }
        Ok(())
    }
    pub fn begin(store: &SharedCache, t: &Track, size: Option<u64>, ext: &str) -> Option<Transfer> {
        let mut c = store.lock().ok()?;
        if t.local()
            || t.guid.is_empty()
            || c.limit == 0
            || size.is_some_and(|n| n == 0 || n > c.limit)
            || c.writing.is_some()
            || c.find(&t.id).is_some()
        {
            return None;
        }
        if !ext.chars().all(|v| v.is_ascii_alphanumeric()) {
            return None;
        }
        let ext = audio_ext(Path::new(&format!("file.{}", ext)))?;
        if ext.contains(['\\', '/']) {
            return None;
        }
        check(&c.dir).ok()?;
        let name = format!("rm-{}.part", uuid::Uuid::new_v4());
        let path = c.dir.join(&name);
        let file = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&path)
            .ok()?;
        c.writing = Some((name.clone(), t.id.clone()));
        Some(Transfer {
            store: store.clone(),
            path,
            file: Some(file),
            name,
            expected: size,
            row: Entry {
                track: t.clone(),
                bytes: 0,
                ext,
            },
            completed: false,
        })
    }
}
pub struct Transfer {
    store: SharedCache,
    file: Option<fs::File>,
    path: PathBuf,
    name: String,
    expected: Option<u64>,
    row: Entry,
    completed: bool,
}
impl Transfer {
    pub fn push(&mut self, bytes: &[u8]) -> Result<()> {
        let n = self.row.bytes + bytes.len() as u64;
        let mut c = self.store.lock().unwrap();
        ensure!(
            c.is_writing(&self.name)
                && n <= c.limit
                && self.expected.unwrap_or(n) <= c.limit
                && n <= self.expected.unwrap_or(n),
            crate::i18n::tr("缓存任务已失效", "Cache job expired")
        );
        if c.total() + n > c.limit {
            c.trim(n)?;
        }
        ensure!(
            c.total() + n <= c.limit,
            crate::i18n::tr(
                "当前播放的缓存受保护",
                "The currently playing cache entry is protected"
            )
        );
        drop(c);
        self.file.as_mut().unwrap().write_all(bytes)?;
        self.row.bytes = n;
        Ok(())
    }
    pub fn commit(mut self) -> Result<()> {
        ensure!(
            self.row.bytes > 0 && self.expected.is_none_or(|n| n == self.row.bytes),
            crate::i18n::tr("下载不完整", "Incomplete download")
        );
        let f = self.file.take().unwrap();
        f.sync_data()?;
        drop(f);
        let mut c = self.store.lock().unwrap();
        check(&c.dir)?;
        ensure!(
            c.is_writing(&self.name)
                && c.dir.join(&self.name) == self.path
                && self.row.bytes <= c.limit,
            crate::i18n::tr("缓存目录或限制已改变", "Cache folder or limit changed")
        );
        let dest = self.row.path(&c.dir);
        ensure!(
            !dest.exists(),
            crate::i18n::tr("缓存文件已存在", "File already cached")
        );
        c.trim(self.row.bytes)?;
        ensure!(
            c.total() + self.row.bytes <= c.limit,
            crate::i18n::tr("空间不足", "Insufficient space")
        );
        fs::rename(&self.path, &dest)?;
        c.rows.retain(|r| r.track.id != self.row.track.id);
        c.rows.push(self.row.clone());
        if let Err(e) = c.save() {
            c.rows.pop();
            let _ = fs::remove_file(dest);
            return Err(e);
        }
        self.completed = true;
        Ok(())
    }
}
impl Drop for Transfer {
    fn drop(&mut self) {
        self.file.take();
        if !self.completed && self.path.parent().is_some_and(|dir| check(dir).is_ok()) {
            let _ = fs::remove_file(&self.path);
        }
        if let Ok(mut c) = self.store.lock() {
            if c.is_writing(&self.name) {
                c.writing = None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn track(id: &str) -> Track {
        Track {
            id: id.into(),
            guid: id.into(),
            scope: "account1".into(),
            ..Default::default()
        }
    }
    fn put(c: &SharedCache, id: &str) {
        let mut w = Cache::begin(c, &track(id), Some(4), "flac").unwrap();
        w.push(b"data").unwrap();
        w.commit().unwrap()
    }
    fn setup() -> (tempfile::TempDir, SharedCache) {
        let d = tempfile::tempdir().unwrap();
        let c = Cache::open(d.path(), 8).unwrap();
        (d, Arc::new(Mutex::new(c)))
    }
    #[test]
    fn fifo_even_after_read_and_restart() {
        let (d, c) = setup();
        put(&c, "old");
        put(&c, "later");
        assert!(c.lock().unwrap().find("old").is_some());
        drop(c);
        let c = Arc::new(Mutex::new(Cache::open(d.path(), 8).unwrap()));
        put(&c, "new");
        let c = c.lock().unwrap();
        assert!(c.find("old").is_none());
        assert!(c.find("later").is_some());
        assert_eq!(c.total(), 8);
        assert!(c.tracks("account2").is_empty())
    }
    #[test]
    fn protect_playing_and_unrelated_files() {
        let (d, c) = setup();
        let keep = d.path().join(FOLDER).join("my.mp3");
        fs::write(&keep, b"music").unwrap();
        put(&c, "a");
        put(&c, "b");
        c.lock().unwrap().active = "a".into();
        put(&c, "c");
        let mut c = c.lock().unwrap();
        assert!(c.find("b").is_none());
        c.set_limit(0).unwrap();
        assert!(c.find("a").is_some());
        c.active.clear();
        c.trim(0).unwrap();
        assert_eq!(c.total(), 0);
        assert_eq!(fs::read(keep).unwrap(), b"music")
    }
    #[test]
    fn batch_cleanup_protects_replaced_files_and_persists_other_removals() {
        let (d, store) = setup();
        put(&store, "a");
        put(&store, "b");
        let mut cache = store.lock().unwrap();
        let replaced = cache.find("a").unwrap();
        let original = cache.find("b").unwrap();
        fs::write(&replaced, b"replaced").unwrap();
        assert!(cache.remove_tracks(&HashSet::from(["a", "b"])).is_err());
        assert_eq!(fs::read(replaced).unwrap(), b"replaced");
        assert!(!original.exists());
        drop(cache);
        let reopened = Cache::open(d.path(), 8).unwrap();
        assert!(reopened.find("b").is_none());
    }
    #[test]
    fn remove_one_song_and_cancel_only_its_pending_transfer() {
        let (d, store) = setup();
        put(&store, "a");
        put(&store, "b");
        let path = store.lock().unwrap().find("a").unwrap();
        store
            .lock()
            .unwrap()
            .remove_tracks(&HashSet::from(["a"]))
            .unwrap();
        assert!(!path.exists());
        let mut transfer = Cache::begin(&store, &track("c"), Some(4), "mp3").unwrap();
        transfer.push(b"data").unwrap();
        store
            .lock()
            .unwrap()
            .remove_tracks(&HashSet::from(["c"]))
            .unwrap();
        assert!(transfer.commit().is_err());
        let mut other = Cache::begin(&store, &track("d"), Some(4), "mp3").unwrap();
        store
            .lock()
            .unwrap()
            .remove_tracks(&HashSet::from(["a"]))
            .unwrap();
        other.push(b"data").unwrap();
        other.commit().unwrap();
        drop(store);
        let cache = Cache::open(d.path(), 8).unwrap();
        assert_eq!(cache.total(), 8);
        assert!(cache.find("b").is_some() && cache.find("d").is_some());
        assert!(cache.find("a").is_none() && cache.find("c").is_none());
    }
    #[test]
    fn partial_or_oversized() {
        let (_d, c) = setup();
        put(&c, "a");
        assert!(Cache::begin(&c, &track("z"), Some(9), "mp3").is_none());
        let mut w = Cache::begin(&c, &track("x"), Some(4), "mp3").unwrap();
        w.push(b"ab").unwrap();
        assert!(w.commit().is_err());
        assert_eq!(c.lock().unwrap().total(), 4);
        assert!(Cache::begin(&c, &track("w"), Some(4), "../../fake.mp3").is_none());
    }
}
