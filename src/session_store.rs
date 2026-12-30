//! Each account has a separate DPAPI-protected store. Keep the original
//! entropy format so sessions from the single-server version still work.
use crate::model::atomic_write;
use anyhow::{ensure, Result};
use std::{
    fs,
    io::{Error, ErrorKind, Write},
    path::Path,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    },
};
use zeroize::{Zeroize, Zeroizing};

const FILE: &str = "fn-session.dpapi";
const MAX_SIZE: usize = 64 * 1024;

pub fn exists(root: &Path) -> bool {
    root.join(FILE).is_file()
}

pub fn clear(root: &Path) -> Result<()> {
    match fs::remove_file(root.join(FILE)) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

fn blob(bytes: &[u8]) -> Result<CRYPT_INTEGER_BLOB> {
    Ok(CRYPT_INTEGER_BLOB {
        cbData: bytes.len().try_into()?,
        pbData: bytes.as_ptr().cast_mut(),
    })
}

fn dpapi(bytes: &[u8], id: &str, scope: &str, protect: bool) -> Result<Zeroizing<Vec<u8>>> {
    ensure!(!id.is_empty() && !scope.is_empty() && (1..=MAX_SIZE).contains(&bytes.len()));
    let binding = format!("RMusic/fn-session/v1/{}/{scope}", id.to_ascii_lowercase());
    let entropy = blob(binding.as_bytes())?;
    let input = blob(bytes)?;
    let mut out = CRYPT_INTEGER_BLOB::default();
    unsafe {
        let ok = if protect {
            CryptProtectData(
                &input,
                null(),
                &entropy,
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                &entropy,
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        if ok == 0 {
            return Err(Error::last_os_error().into());
        }
        ensure!(!out.pbData.is_null());
        let data = std::slice::from_raw_parts_mut(out.pbData, out.cbData as usize);
        let result = Zeroizing::new(data.to_vec());
        data.zeroize();
        LocalFree(out.pbData.cast());
        Ok(result)
    }
}

pub fn save(root: &Path, id: &str, scope: &str, data: &[u8]) -> Result<()> {
    let protected = dpapi(data, id, scope, true)?;
    fs::create_dir_all(root)?;
    ensure!(protected.len() <= MAX_SIZE);
    atomic_write(&root.join(FILE), |file| Ok(file.write_all(&protected)?))
}

pub fn migrate(root: &Path, cfg: &mut crate::model::Settings) -> Result<()> {
    use crate::provider::{Kind, Server};
    if cfg.fn_id.is_empty() || cfg.scope.is_empty() || !cfg.servers.is_empty() {
        return Ok(());
    }
    let profile = Server {
        kind: Kind::Fnos,
        address: cfg.fn_id.clone(),
        username: cfg.username.clone(),
        scope: cfg.scope.clone(),
    };
    let store = profile.store(root);
    if exists(root) && !exists(&store) {
        fs::create_dir_all(&store)?;
        fs::rename(root.join(FILE), store.join(FILE))?;
    }
    cfg.servers.push(profile);
    Ok(())
}

pub fn load(root: &Path, id: &str, scope: &str) -> Result<Zeroizing<Vec<u8>>> {
    let file = root.join(FILE);
    ensure!(fs::metadata(&file)?.len() <= MAX_SIZE as u64);
    dpapi(&fs::read(file)?, id, scope, false)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_account_and_new_server_have_independent_credentials() -> Result<()> {
        use crate::{
            model::Settings,
            provider::{Kind, Server},
        };
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let mut cfg: Settings = serde_json::from_str(
            r#"{"fnId":"home","username":"alex","scope":"one","fnAutoConnect":false}"#,
        )?;
        save(root, "home", "one", b"original")?;
        migrate(root, &mut cfg)?;
        migrate(root, &mut cfg)?;
        ensure!(!cfg.auto_connect && !exists(root) && cfg.servers.len() == 1);
        let first = cfg.active_server().unwrap().clone();
        let second = Server {
            kind: Kind::Navidrome,
            address: "https://music.example.org".into(),
            username: "alex".into(),
            scope: "two".into(),
        };
        cfg.select_server(second.clone());
        save(
            &second.store(root),
            &second.address,
            &second.scope,
            b"other",
        )?;
        cfg.select_server(second.clone());
        ensure!(cfg.servers.len() == 2 && cfg.resume_id().is_none());
        cfg.select_server(first.clone());
        ensure!(cfg.resume_id() == Some("home"));
        ensure!(load(&first.store(root), "home", "one")?.as_slice() == b"original");
        clear(&first.store(root))?;
        ensure!(load(&second.store(root), &second.address, "two")?.as_slice() == b"other");
        Ok(())
    }

    #[test]
    fn bound_to_account_and_removed_on_disconnect() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let marker = b"fixture-only-session";
        save(root, "Demo", "one", marker)?;
        let data = fs::read(root.join(FILE))?;
        assert!(!data.windows(marker.len()).any(|w| w == marker));
        ensure!(load(root, "demo", "one")?.as_slice() == marker);
        assert!(load(root, "demo", "two").is_err());
        assert!(load(root, "other", "one").is_err());
        fs::write(root.join(FILE), b"broken")?;
        assert!(load(root, "demo", "one").is_err());
        clear(root)?;
        clear(root)?;
        assert!(!exists(root));
        Ok(())
    }
}
