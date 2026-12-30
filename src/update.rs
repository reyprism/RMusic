//! Only builds that explicitly name their release repository contact GitHub.
//! Neither the WebView nor the release body can supply an arbitrary URL.
use crate::{
    i18n::tr,
    model::{atomic_write, MIB},
};
use anyhow::{anyhow, ensure, Result};
use reqwest::{blocking::Client, header::ACCEPT, StatusCode};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{Read, Write},
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub fn repository() -> Option<&'static str> {
    option_env!("RMUSIC_REPOSITORY").filter(|name| valid_repo(name))
}
fn valid_repo(name: &str) -> bool {
    let valid = |s: &str| {
        !s.is_empty()
            && !matches!(s, "." | "..")
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    };
    name.split_once('/')
        .is_some_and(|(owner, repo)| valid(owner) && valid(repo))
}
fn version(s: &str) -> Option<[u64; 3]> {
    let mut parts = s.split('.');
    let mut numbers = [0; 3];
    for n in &mut numbers {
        let part = parts.next()?;
        *n = part.parse().ok()?;
        if n.to_string() != part {
            return None;
        }
    }
    parts.next().is_none().then_some(numbers)
}
#[derive(Clone, Debug)]
pub struct Release {
    pub tag: String,
    file: String,
    digest: String,
    size: u64,
}
fn parse(body: &Value, current: &str) -> Result<Option<Release>> {
    let invalid = tr(
        "更新信息不完整，请稍后重试",
        "Incomplete release information. Try again later.",
    );
    let tag = body["tag_name"].as_str().ok_or_else(|| anyhow!(invalid))?;
    let newer = tag
        .strip_prefix('v')
        .and_then(version)
        .ok_or_else(|| anyhow!(invalid))?;
    if body["draft"] == true
        || body["prerelease"] == true
        || newer <= version(current).ok_or_else(|| anyhow!(invalid))?
    {
        return Ok(None);
    }
    let file = format!("RMusic-{tag}-windows-x64.zip");
    let asset = body["assets"]
        .as_array()
        .and_then(|a| a.iter().find(|v| v["name"] == file))
        .ok_or_else(|| anyhow!(invalid))?;
    let digest = asset["digest"]
        .as_str()
        .and_then(|s| s.strip_prefix("sha256:"))
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or_else(|| anyhow!(invalid))?;
    let size = asset["size"]
        .as_u64()
        .filter(|n| (1..=256 * MIB).contains(n))
        .ok_or_else(|| anyhow!(invalid))?;
    Ok(Some(Release {
        tag: tag.to_owned(),
        file,
        digest: digest.to_owned(),
        size,
    }))
}

fn client() -> Result<Client> {
    Ok(Client::builder()
        .https_only(true)
        .http1_only()
        .connect_timeout(Duration::from_secs(10))
        .user_agent(concat!("RMusic/", env!("CARGO_PKG_VERSION")))
        .build()?)
}

pub fn check(repo: &str) -> Result<Option<Release>> {
    ensure!(valid_repo(repo));
    let response = client()?
        .get(format!(
            "https://api.github.com/repos/{repo}/releases/latest"
        ))
        .header(ACCEPT, "application/vnd.github+json")
        .timeout(Duration::from_secs(20))
        .send()?;
    ensure!(
        response.status() != StatusCode::NOT_FOUND,
        tr("暂时没有公开的正式版", "No public release is available yet")
    );
    let body: Value = serde_json::from_reader(response.error_for_status()?.take(4 * MIB))?;
    parse(&body, VERSION)
}
impl Release {
    fn save(&self, dir: &Path, mut input: impl Read) -> Result<PathBuf> {
        std::fs::create_dir_all(dir)?;
        let path = dir.join(&self.file);
        atomic_write(&path, |out| {
            let mut sha = Sha256::new();
            let mut buf = [0u8; 64 * 1024];
            let mut written = 0;
            loop {
                let n = input.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                written += n as u64;
                ensure!(written <= self.size);
                sha.update(&buf[..n]);
                out.write_all(&buf[..n])?;
            }
            ensure!(
                written == self.size
                    && format!("{:x}", sha.finalize()).eq_ignore_ascii_case(&self.digest)
            );
            Ok(())
        })?;
        Ok(path)
    }

    pub fn download(&self, repo: &str, root: &Path) -> Result<Prepared> {
        ensure!(valid_repo(repo));
        let url = format!(
            "https://github.com/{repo}/releases/download/{}/{}",
            self.tag, self.file
        );
        let response = client()?
            .get(url)
            .timeout(Duration::from_secs(300))
            .send()?
            .error_for_status()?;
        let tmp = tempfile::tempdir_in(root)?;
        let archive = self.save(tmp.path(), response)?;
        let prepared = self.prepare(&archive, &std::env::current_exe()?)?;
        // Exercise the verified binary before interrupting playback or renaming files.
        let probe = Command::new(prepared.stage.path().join("rmusic.exe"))
            .arg("--version")
            .output()?;
        ensure!(
            probe.status.success()
                && std::str::from_utf8(&probe.stdout)?.trim()
                    == format!("RMusic {}", &self.tag[1..])
        );
        Ok(prepared)
    }

    fn prepare(&self, path: &Path, exe: &Path) -> Result<Prepared> {
        use std::io::Seek;
        // Keep the same read-only handle through verification and extraction.
        let mut file = File::options().read(true).share_mode(1).open(path)?;
        let mut sha = Sha256::new();
        ensure!(file.metadata()?.len() == self.size);
        std::io::copy(&mut file, &mut sha)?;
        ensure!(format!("{:x}", sha.finalize()).eq_ignore_ascii_case(&self.digest));
        file.rewind()?;
        let mut zip = zip::ZipArchive::new(file)?;
        let dir = exe.parent().ok_or_else(|| anyhow!("Missing app folder"))?;
        ensure!(exe
            .file_name()
            .is_some_and(|s| s.eq_ignore_ascii_case("rmusic.exe")));
        let stage = tempfile::Builder::new()
            .prefix(".rmusic-")
            .tempdir_in(dir)?;
        // Never use paths from the archive as destination names.
        for name in FILES {
            let entry = zip.by_name(name)?;
            let len = entry.size();
            ensure!(entry.is_file() && (1..=128 * MIB).contains(&len));
            let mut out = File::create_new(stage.path().join(name))?;
            ensure!(std::io::copy(&mut entry.take(len + 1), &mut out)? == len);
            out.sync_all()?;
        }
        Ok(Prepared {
            stage,
            dir: dir.to_owned(),
        })
    }
}

const FILES: [&str; 4] = [
    "rmusic.exe",
    "RMusic-Readme.txt",
    "RMusic-License.txt",
    "RMusic-Notices.txt",
];

pub struct Prepared {
    stage: tempfile::TempDir,
    dir: PathBuf,
}

impl Prepared {
    pub fn restart(self) -> Result<()> {
        self.replace(|exe| {
            Command::new(exe).arg("--full").spawn()?;
            Ok(())
        })
    }

    fn replace(self, launch: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
        let stage = self.stage.path();
        let mut moved = Vec::new();
        let result = (|| -> Result<()> {
            for name in FILES {
                let dest = self.dir.join(name);
                let backup = if name == "rmusic.exe" {
                    // Windows can rename a running image, but cannot delete it yet.
                    self.dir.join("rmusic.previous.exe")
                } else {
                    stage.join(format!("{name}.old"))
                };
                let old = dest.try_exists()?;
                if old {
                    let metadata = fs::symlink_metadata(&dest)?;
                    ensure!(metadata.is_file() && crate::model::regular(&metadata));
                    fs::rename(&dest, &backup)?;
                }
                moved.push((dest.clone(), old.then_some(backup)));
                fs::rename(stage.join(name), dest)?;
            }
            launch(&self.dir.join("rmusic.exe"))
        })();
        if let Err(error) = result {
            for (dest, backup) in moved.into_iter().rev() {
                if let Some(old) = backup {
                    fs::rename(old, dest)?;
                } else if dest.try_exists()? {
                    fs::remove_file(dest)?;
                }
            }
            return Err(error);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn updates_only_the_shipped_files_and_rolls_back_on_failure() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path();
        let file = dir.join("test.zip");
        let exe = dir.join("rmusic.exe");
        fs::write(&exe, b"old")?;
        fs::write(dir.join("RMusic-License.txt"), b"previous license")?;
        fs::write(dir.join("settings.json"), b"private")?;
        let mut zip = zip::ZipWriter::new(File::create(&file)?);
        for name in FILES.into_iter().chain(["settings.json", "../outside.txt"]) {
            zip.start_file(name, zip::write::SimpleFileOptions::default())?;
            zip.write_all(b"updated")?;
        }
        drop(zip.finish()?);
        let bytes = fs::read(&file)?;
        let release = Release {
            file: "test.zip".into(),
            tag: "v0.2.0".into(),
            size: bytes.len() as u64,
            digest: format!("{:x}", Sha256::digest(&bytes)),
        };
        assert!(release.prepare(&file, &dir.join("other.exe")).is_err());
        let prepared = release.prepare(&file, &exe)?;
        assert!(prepared.replace(|_| Err(anyhow!("launch failed"))).is_err());
        assert_eq!(fs::read(&exe)?, b"old");
        assert_eq!(
            fs::read(dir.join("RMusic-License.txt"))?,
            b"previous license"
        );
        assert!(!dir.join("RMusic-Readme.txt").exists());
        let prepared = release.prepare(&file, &exe)?;
        fs::remove_file(prepared.stage.path().join("RMusic-Readme.txt"))?;
        assert!(prepared.replace(|_| panic!("partial update")).is_err());
        assert_eq!(fs::read(&exe)?, b"old");
        release.prepare(&file, &exe)?.replace(|new| {
            assert_eq!(fs::read(new)?, b"updated");
            Ok(())
        })?;
        assert_eq!(fs::read(dir.join("rmusic.previous.exe"))?, b"old");
        assert_eq!(fs::read(dir.join("settings.json"))?, b"private");
        let mut bad = bytes;
        bad[0] ^= 1;
        fs::write(&file, bad)?;
        assert!(release.prepare(&file, &exe).is_err());
        Ok(())
    }

    #[test]
    fn only_accept_newer_matching_stable_archives() -> Result<()> {
        assert!(valid_repo("sample/RMusic"));
        for invalid in ["a/../b", "bad.git", "/path", "a/b?x", "a/.."] {
            assert!(!valid_repo(invalid));
        }
        for invalid in ["1.2", "1.0.0-beta", "1.0.0/zip", "1.0.0.0", "01.0.0"] {
            assert!(version(invalid).is_none());
        }
        let mut data = json!({"tag_name":"v1.10.0","assets":[{"name":"RMusic-v1.10.0-windows-x64.zip","size":3,"digest":format!("sha256:{}",crate::model::hash("zip"))}]});
        assert!(parse(&data, "1.10.0")?.is_none());
        assert!(parse(&data, "2.0.0")?.is_none());
        let release = parse(&data, "1.9.0")?.unwrap();
        let dir = tempfile::tempdir()?;
        let file = release.save(dir.path(), &b"zip"[..])?;
        for bad in ["err", "zi", "zip!"] {
            assert!(release.save(dir.path(), bad.as_bytes()).is_err());
            assert_eq!(std::fs::read(&file)?, b"zip");
        }
        data["assets"][0]["digest"] = Value::Null;
        assert!(parse(&data, "1.9.0").is_err());
        data["prerelease"] = json!(true);
        assert!(parse(&data, "1.9.0")?.is_none());
        Ok(())
    }
}
