//! Shared contract for server-backed music libraries. Local files are indexed
//! separately and never need a connection or a server credential.
use crate::{
    i18n::tr,
    model::{hash, Settings, Track},
};
use anyhow::{bail, Result};
use reqwest::blocking::Response;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use windows::{
    core::HSTRING,
    Security::Cryptography::{Core::HashAlgorithmProvider, CryptographicBuffer},
};

pub(crate) fn digest(text: &str) -> Result<String> {
    let alg = HashAlgorithmProvider::OpenAlgorithm(&HSTRING::from("MD5"))?;
    let input = CryptographicBuffer::CreateFromByteArray(text.as_bytes())?;
    Ok(
        CryptographicBuffer::EncodeToHexString(&alg.HashData(&input)?)?
            .to_string_lossy()
            .to_ascii_lowercase(),
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Fnos,
    Navidrome,
}

/// Public metadata only. A scope identifies one verified account on one server.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Server {
    pub kind: Kind,
    pub address: String,
    pub username: String,
    pub scope: String,
}
impl Server {
    pub fn store(&self, root: &Path) -> PathBuf {
        // Never use a path component supplied by the server or the UI.
        root.join("sessions").join(hash(&self.scope))
    }
}
impl Settings {
    pub fn active_server(&self) -> Option<&Server> {
        self.servers.iter().find(|p| p.scope == self.scope)
    }
    pub fn select_server(&mut self, server: Server) {
        self.fn_id = if server.kind == Kind::Fnos {
            server.address.clone()
        } else {
            String::new()
        };
        self.scope.clone_from(&server.scope);
        self.username.clone_from(&server.username);
        self.auto_connect = true;
        match self.servers.iter_mut().find(|p| p.scope == server.scope) {
            Some(profile) => *profile = server,
            None => self.servers.push(server),
        }
    }
}

#[derive(Default, Debug)]
pub struct Page {
    pub tracks: Vec<Track>,
    pub items: Vec<Value>,
    pub total: u64,
    /// Server row count before invalid or deleted entries are filtered out.
    pub received: usize,
}

pub type Library = Arc<dyn MusicProvider>;

/// Live session policy for deleting original files. Never read from saved settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DeleteAccess {
    Unsupported,
    UnknownRole,
    AdminOnly,
    Allowed,
}

pub trait MusicProvider: Send + Sync {
    fn scope(&self) -> &str;
    fn list(&self, kind: &str, argument: &str, page: u64) -> Result<Page>;
    fn write(&self, kind: &str, target: &str, args: &[String]) -> Result<()>;
    fn lyrics(&self, track: &Track) -> Result<Vec<(u64, String)>>;
    fn cover(&self, id: &str) -> Result<Vec<u8>>;
    fn audio(&self, track: &Track, range: Option<&str>) -> Result<Response>;
    fn delete_access(&self) -> DeleteAccess {
        DeleteAccess::Unsupported
    }
    fn check_delete(&self, _track: &Track) -> Result<()> {
        bail!(tr(
            "此服务器不支持删除原文件",
            "This server does not support deleting original files"
        ))
    }
    fn delete_tracks(&self, _tracks: &[Track]) -> Result<()> {
        bail!(tr(
            "此服务器不支持删除原文件",
            "This server does not support deleting original files"
        ))
    }
}
