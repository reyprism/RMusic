//! Compatibility with the browser API documented at https://github.com/seasonyuu/FnMusic/blob/main/api.md
//! The user completes FN Connect and signs in in an isolated official WebView.
//! The route and login cookies never cross the local UI bridge or leave their origin.
use crate::model::{hash, parse_lrc, Artist, Track, MIB};
use crate::provider::{digest, DeleteAccess, MusicProvider, Page};
use crate::session_store;
use anyhow::{anyhow, bail, ensure, Result};
use reqwest::{
    blocking::{Client, RequestBuilder, Response},
    header::{HeaderValue, CONTENT_TYPE, COOKIE, RANGE},
    redirect::Policy,
};
use serde_json::{json, Value};
use std::{
    io::Read,
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use url::Url;
use zeroize::Zeroizing;

pub fn login_url(id: &str) -> Result<String> {
    ensure!(
        (1..=64).contains(&id.len())
            && id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_'),
        crate::i18n::tr(
            "请只填写飞牛 ID，不要填写网址或密码",
            "Enter only your FN ID, without a URL or password"
        )
    );
    Ok(format!("https://fnos.net/{id}/music/"))
}
pub fn valid_host(url: &Url) -> bool {
    let host = url.host_str().unwrap_or_default();
    url.scheme() == "https"
        && url.port_or_known_default() == Some(443)
        && url.username().is_empty()
        && url.password().is_none()
        && (host.ends_with(".fnos.net")
            || host.ends_with(".5ddd.com")
            || host.ends_with(".fnnas.com"))
}
pub fn music_origin(page: &str) -> Option<String> {
    let u = Url::parse(page).ok()?;
    (valid_host(&u) && (u.path() == "/music" || u.path().starts_with("/music/")))
        .then(|| u.origin().ascii_serialization())
}
pub fn navigation(page: &str) -> bool {
    Url::parse(page).is_ok_and(|u| {
        valid_host(&u)
            || (u.scheme() == "https" && matches!(u.host_str(), Some("fnos.net" | "fnnas.com")))
    })
}
fn canonical(u: &Url) -> String {
    let mut pairs = u
        .query_pairs()
        .filter(|(_, v)| !matches!(v.as_ref(), "null" | "undefined"))
        .collect::<Vec<_>>();
    pairs.sort_by(|a, b| a.0.cmp(&b.0));
    pairs
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("&")
}
fn authx(u: &Url, body: Option<&str>) -> Result<String> {
    // Public web-client protocol identifiers, independent of user authentication.
    const CLIENT_PREFIX: &str = "NDzZTVxnRKP8Z0jXg1VAMonaG8akvh";
    const CLIENT_ID: &str = "6D5602D4-A342-4799-A0F0-BB795E7167D0";
    let nonce = uuid::Uuid::new_v4().as_u128() % 900000 + 100000;
    let ms = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis();
    let data = digest(&body.map(str::to_owned).unwrap_or_else(|| canonical(u)))?;
    let sig = digest(&format!(
        "{CLIENT_PREFIX}_{}_{nonce}_{ms}_{data}_{CLIENT_ID}",
        u.path()
    ))?;
    Ok(format!("nonce={nonce}&timestamp={ms}&sign={sig}"))
}
#[derive(Debug)]
pub struct ReauthorizationRequired;
impl std::fmt::Display for ReauthorizationRequired {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(crate::i18n::tr(
            "登录已过期或无权限，请重新登录飞牛音乐",
            "Session expired or access denied. Sign in to fnOS Music again.",
        ))
    }
}
impl std::error::Error for ReauthorizationRequired {}

#[derive(Clone)]
pub struct Session {
    client: Client,
    origin: String,
    cookies: HeaderValue,
    pub scope: String,
    pub user: String,
    delete_access: DeleteAccess,
}
fn txt(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}
fn api_error(data: &Value) -> String {
    use crate::i18n::tr;
    let code = data["code"].as_i64().unwrap_or(-1);
    // Translate known reasons. Raw server messages may include private paths or URLs.
    let reason = ["msg", "message"]
        .iter()
        .filter_map(|key| data[*key].as_str())
        .map(str::trim)
        .find(|s| !s.is_empty() && s.len() <= 128)
        .unwrap_or_default()
        .to_ascii_lowercase();
    let message = match reason.as_str() {
        "permission denied" | "access denied" | "forbidden" | "no permission" | "无权限"
        | "权限不足" => tr(
            "飞牛音乐拒绝访问，请检查账号权限",
            "Access denied. Check your fnOS Music permissions.",
        ),
        "shared library no write permission" => tr(
            "当前账号没有共享音乐库的写入权限",
            "This account cannot write to the shared music library.",
        ),
        "resource not found" | "资源不存在" => tr(
            "飞牛音乐找不到该资源，请刷新曲库",
            "Resource not found. Refresh the fnOS Music library.",
        ),
        _ => tr(
            "飞牛音乐未完成操作",
            "fnOS Music could not complete the operation",
        ),
    };
    if code < 0 {
        return tr(
            "飞牛音乐返回的业务码无效",
            "Invalid fnOS Music response code",
        )
        .into();
    }
    crate::tr_format!("{message}（业务码 {code}）", "{message} (code {code})")
}
fn synced_lyrics(data: &Value) -> Vec<(u64, String)> {
    let Some(list) = data["list"].as_array() else {
        return vec![];
    };
    // A preferred entry may be empty or have only unsynchronized plain text.
    let preferred = list
        .iter()
        .position(|item| item["guid"] == data["preferred"]);
    preferred
        .into_iter()
        .chain((0..list.len()).filter(|&i| Some(i) != preferred))
        .filter_map(|i| list[i]["content"].as_str())
        .map(parse_lrc)
        .find(|lines| !lines.is_empty())
        .unwrap_or_default()
}
fn artist_credits(t: &Value) -> (String, Vec<Artist>) {
    let mut artists = t["artists"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| {
            let name = a["name"].as_str().or_else(|| a.as_str())?.trim();
            (!name.is_empty()).then(|| Artist {
                name: name.to_owned(),
                guid: txt(&a["guid"]),
            })
        })
        .collect::<Vec<_>>();
    let artist = if artists.is_empty() {
        t["artist"]["name"]
            .as_str()
            .or_else(|| t["artist"].as_str())
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_default()
            .to_owned()
    } else {
        artists
            .iter()
            .map(|a| a.name.as_str())
            .collect::<Vec<_>>()
            .join(" / ")
    };
    if !artist.is_empty() && artists.len() <= 1 {
        if let Some(id) = t["artist"]["guid"]
            .as_str()
            .or_else(|| t["artistGUID"].as_str())
            .or_else(|| t["artistGuid"].as_str())
            .filter(|id| !id.is_empty() && artists.first().is_none_or(|a| a.guid.is_empty()))
        {
            artists = vec![Artist {
                name: artist.clone(),
                guid: id.to_owned(),
            }];
        }
    }
    (artist, artists)
}
pub fn group(v: &Value, kind: &str, scope: &str) -> Option<Value> {
    let is_artist = matches!(kind, "artists" | "artistInfo");
    let role = if is_artist { "artist" } else { "album" };
    let group = v.get(role).filter(|g| g.is_object()).unwrap_or(v);
    let guid = group["guid"].as_str().filter(|s| !s.is_empty())?;
    let name = group["name"].as_str().filter(|s| !s.trim().is_empty())?;
    let credits = if group["artists"].is_null() && v["artists"].is_array() {
        v
    } else {
        group
    };
    let (artist, artists) = artist_credits(credits);
    let cover = group["coverId"]
        .as_str()
        .filter(|id| !id.is_empty())
        .map(|id| format!("art:{scope}:{id}"));
    let count = |field: &str| {
        let n = group.get(field).unwrap_or(&v[field]);
        n.as_u64().or_else(|| n.as_str()?.parse().ok())
    };
    Some(json!({
        "type": role, "scope": scope, "guid": guid, "name": name, "coverKey": cover,
        "artist": artist, "artists": artists, "count": count("trackCount"),
        "albumCount": count("albumCount"), "releaseDate": group["releaseDate"].as_str()
    }))
}
pub fn track(v: &Value, scope: &str) -> Option<Track> {
    let favorite = v["isFavorite"].as_bool().unwrap_or(false);
    let t = v.get("track").filter(|v| v.is_object()).unwrap_or(v);
    let guid = t["guid"].as_str()?.to_owned();
    if guid.is_empty() {
        return None;
    }
    let (artist, artists) = artist_credits(t);
    let duration = t["duration"]
        .as_u64()
        .or_else(|| t["audioSpec"]["duration"].as_u64())
        .unwrap_or(0);
    Some(Track {
        id: format!("nas:{}", hash(&format!("{scope}/{guid}"))),
        scope: scope.into(),
        guid,
        title: t["title"]
            .as_str()
            .or_else(|| t["name"].as_str())
            .unwrap_or("未命名")
            .to_string(),
        artist: if artist.is_empty() {
            "未知歌手".into()
        } else {
            artist
        },
        artists,
        album: t["album"]["name"]
            .as_str()
            .or_else(|| t["album"].as_str())
            .unwrap_or("")
            .into(),
        album_guid: t["album"]["guid"]
            .as_str()
            .or_else(|| t["albumGUID"].as_str())
            .or_else(|| t["albumGuid"].as_str())
            .unwrap_or_default()
            .to_owned(),
        format: txt(&t["audioSpec"]["format"]).to_ascii_uppercase(),
        duration,
        cover_id: t["coverId"]
            .as_str()
            .or_else(|| t["album"]["coverId"].as_str())
            .unwrap_or("")
            .to_owned(),
        favorite: favorite || t["isFavorite"].as_bool().unwrap_or(false),
        is_cue: t["isCue"] == true || v["isCue"] == true,
        ..Track::default()
    })
}
impl Session {
    #[cfg(test)]
    pub(crate) fn fixture(addr: std::net::SocketAddr) -> Self {
        assert!(addr.ip().is_loopback());
        Self {
            client: Client::builder()
                .no_proxy()
                .timeout(Duration::from_secs(6))
                .build()
                .unwrap(),
            origin: format!("http://{addr}"),
            cookies: HeaderValue::from_static("music-token=test-local"),
            scope: "test".into(),
            user: "test".into(),
            delete_access: DeleteAccess::Allowed,
        }
    }
    fn remote_client() -> reqwest::Result<Client> {
        // With native-tls, reqwest 0.13.1 advertises h2 via ALPN even in
        // HTTP/1-only builds. A relay selecting h2 would panic in hyper.
        Client::builder()
            .https_only(true)
            .http1_only()
            .retry(reqwest::retry::never())
            .redirect(Policy::none())
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(1800))
            .pool_idle_timeout(Duration::from_secs(30))
            .build()
    }
    pub fn connect(origin: String, token: &str, relay: bool, id: &str) -> Result<Self> {
        Self::candidate(origin, token, relay)?.verify_account(id)
    }
    fn candidate(origin: String, token: &str, relay: bool) -> Result<Self> {
        let url = Url::parse(&origin)?;
        ensure!(
            valid_host(&url)
                && url.origin().ascii_serialization() == origin
                && !token.is_empty()
                && !token.contains([';', '\r', '\n']),
            crate::i18n::tr("登录页面或会话无效", "Invalid sign-in page or session")
        );
        let mut cookies = HeaderValue::from_str(&format!(
            "{}music-token={token}",
            if relay { "mode=relay; " } else { "" }
        ))?;
        cookies.set_sensitive(true);
        Ok(Self {
            client: Self::remote_client()?,
            origin,
            cookies,
            scope: String::new(),
            user: String::new(),
            delete_access: DeleteAccess::UnknownRole,
        })
    }
    pub fn remember(&self, root: &Path, id: &str) -> Result<()> {
        // Only these two fields from the verified music session are retained.
        // The route and cookie stay together, including on FN Connect relays.
        let data = Zeroizing::new(format!("{}\n{}", self.origin, self.cookies.to_str()?));
        session_store::save(root, id, &self.scope, data.as_bytes())
    }
    pub fn resume(root: &Path, id: &str, scope: &str) -> Result<Self> {
        Self::resume_with(root, id, scope, Self::verify_account)
    }
    fn resume_with(
        root: &Path,
        id: &str,
        scope: &str,
        verify: impl FnOnce(Self, &str) -> Result<Self>,
    ) -> Result<Self> {
        login_url(id)?;
        let bytes = session_store::load(root, id, scope)?;
        let (origin, cookie) = std::str::from_utf8(&bytes)?
            .split_once('\n')
            .ok_or(ReauthorizationRequired)?;
        let relay = cookie.strip_prefix("mode=relay; ");
        let token = relay
            .unwrap_or(cookie)
            .strip_prefix("music-token=")
            .ok_or(ReauthorizationRequired)?;
        let candidate = Self::candidate(origin.to_owned(), token, relay.is_some())?;
        let session = verify(candidate, id)?;
        ensure!(session.scope == scope, ReauthorizationRequired);
        Ok(session)
    }
    fn verify_account(mut self, id: &str) -> Result<Self> {
        let me = self.json(self.request("user/me", &[], None)?, 15)?;
        let guid = me["guid"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                anyhow!(crate::i18n::tr(
                    "无法确认飞牛音乐用户",
                    "Cannot verify the fnOS Music account"
                ))
            })?;
        self.scope = hash(&format!("{}:{guid}", id.to_lowercase()));
        self.user = me["name"].as_str().unwrap_or("飞牛用户").into();
        self.delete_access = match me["role"].as_str() {
            Some("admin") => DeleteAccess::Allowed,
            Some("member") => DeleteAccess::AdminOnly,
            _ => DeleteAccess::UnknownRole,
        };
        Ok(self)
    }
    fn request(
        &self,
        path: &str,
        pairs: &[(&str, &str)],
        body: Option<String>,
    ) -> Result<RequestBuilder> {
        let mut url = Url::parse(&format!("{}/music/api/v1/{path}", self.origin))?;
        if !pairs.is_empty() {
            url.query_pairs_mut().extend_pairs(pairs);
        }
        let header = authx(&url, body.as_deref())?;
        let builder = match body {
            Some(body) => self
                .client
                .post(url)
                .header(CONTENT_TYPE, "application/json")
                .body(body),
            None => self.client.get(url),
        };
        Ok(builder
            .header("authx", header)
            .header(COOKIE, self.cookies.clone())
            .header("Referer", format!("{}/music/", self.origin)))
    }
    fn send(&self, b: RequestBuilder) -> Result<Response> {
        let r = b.send().map_err(|e| {
            if e.is_timeout() {
                anyhow!(crate::i18n::tr(
                    "飞牛音乐响应超时，请检查远程连接后重试",
                    "fnOS Music timed out. Check the connection and retry."
                ))
            } else {
                anyhow!(crate::i18n::tr(
                    "远程连接失败，请检查网络或重新连接飞牛 ID",
                    "Connection failed. Check the network or reconnect to your FN ID."
                ))
            }
        })?;
        match r.status().as_u16() {
            200 | 206 => Ok(r),
            401 | 403 => bail!(ReauthorizationRequired),
            300..=399 => bail!(crate::i18n::tr(
                "远程线路发生跳转，请重新连接。扩展请使用 NAS 代理播放",
                "The server redirected the request. Reconnect or use NAS proxy playback."
            )),
            n => bail!(crate::tr_format!(
                "飞牛音乐响应 HTTP {n}",
                "fnOS Music returned HTTP {n}"
            )),
        }
    }
    fn json(&self, b: RequestBuilder, timeout_secs: u64) -> Result<Value> {
        let r = self.send(b.timeout(Duration::from_secs(timeout_secs)))?;
        let data: Value = serde_json::from_reader(r.take(16 * MIB)).map_err(|_| {
            anyhow!(crate::i18n::tr(
                "飞牛接口响应格式异常，请检查登录和服务版本",
                "Invalid fnOS response. Check the session and server version."
            ))
        })?;
        if matches!(data["code"].as_i64(), Some(401 | 403)) {
            bail!(ReauthorizationRequired);
        }
        if data["code"] != 0 {
            bail!(api_error(&data))
        }
        Ok(data["data"].clone())
    }
    fn get(&self, p: &str, q: &[(&str, &str)]) -> Result<Value> {
        self.json(self.request(p, q, None)?, 30)
    }
    fn raw_list(&self, kind: &str, q: &str, page: u64) -> Result<Value> {
        let p = page.clamp(1, 100000).to_string();
        let mut args = vec![("page", p.as_str()), ("size", "100")];
        let path = match kind {
            "library" => "track/list",
            "favorites" => "favorite-track/list",
            "history" => "play-history/list",
            "search" => {
                args.push(("q", q));
                "search/track"
            }
            "playlist" => {
                args.push(("playlistGUID", q));
                "track/playlist-detail/list"
            }
            "playlists" => {
                args.clear();
                "playlist/list"
            }
            "album" => {
                args.push(("albumGUID", q));
                "track/album-detail/list"
            }
            "artist" => {
                args.push(("artistGUID", q));
                "track/artist-detail/list"
            }
            "artistAlbums" => {
                args.push(("artistGUID", q));
                "album/artist-detail/list"
            }
            "albumInfo" => return self.get("album/detail", &[("guid", q)]),
            "artistInfo" => return self.get("artist/detail", &[("guid", q)]),
            "albums" => "album/list",
            "artists" => "artist/list",
            _ => bail!(crate::i18n::tr("不支持的页面", "Unsupported page")),
        };
        self.get(path, &args)
    }
}

impl MusicProvider for Session {
    fn scope(&self) -> &str {
        &self.scope
    }

    fn list(&self, kind: &str, arg: &str, page: u64) -> Result<Page> {
        let data = self.raw_list(kind, arg, page)?;
        let rows = data["list"].as_array().map_or(&[][..], Vec::as_slice);
        let mut page = Page {
            total: data["total"]
                .as_u64()
                .or_else(|| data["total"].as_str()?.parse().ok())
                .unwrap_or(rows.len() as u64),
            received: rows.len(),
            ..Page::default()
        };
        match kind {
            "albumInfo" | "artistInfo" => page.items.extend(group(&data, kind, &self.scope)),
            "albums" | "artists" | "artistAlbums" => page.items.extend(
                rows.iter().filter_map(|row| group(row, kind, &self.scope))),
            "playlists" => page.items.extend(rows.iter().filter(|v|v["guid"].is_string()).map(
                |v| json!({"guid":v["guid"], "name":v["name"], "count":v["trackCount"], "cover":v["coverId"], "scope":self.scope}))),
            _ => for mut song in rows.iter().filter_map(|v| track(v, &self.scope)) {
                song.favorite |= kind == "favorites";
                page.tracks.push(song);
            }
        }
        Ok(page)
    }

    fn write(&self, kind: &str, guid: &str, args: &[String]) -> Result<()> {
        let arg = args.first();
        let (path, data) = match kind {
            "like" => ("favorite-track/create", json!({"trackGUID":guid})),
            "unlike" => ("favorite-track/delete", json!({"trackGUID":guid})),
            "new" => ("playlist/create", json!({"name":arg})),
            "rename" => ("playlist/edit", json!({"guid":guid,"name":arg})),
            "delete" => ("playlist/delete", json!({"guid":guid})),
            "add" => ("playlist/add-track", json!({"guid":guid,"trackGUIDs":args})),
            "remove" => (
                "playlist/remove-track",
                json!({"guid":guid,"trackGUIDs":args}),
            ),
            _ => bail!(crate::i18n::tr("不支持的操作", "Unsupported action")),
        };
        self.json(self.request(path, &[], Some(data.to_string()))?, 30)?;
        Ok(())
    }
    fn delete_access(&self) -> DeleteAccess {
        self.delete_access
    }
    fn check_delete(&self, track: &Track) -> Result<()> {
        match self.delete_access {
            DeleteAccess::Allowed => {}
            DeleteAccess::AdminOnly => bail!(crate::i18n::tr(
                "仅飞牛音乐管理员可删除原文件，请在设置中切换账号",
                "Only fnOS Music admins can delete files. Switch accounts in Settings."
            )),
            _ => bail!(crate::i18n::tr(
                "无法确认飞牛音乐管理员权限，请重新登录",
                "Could not verify fnOS Music admin access. Sign in again."
            )),
        }
        ensure!(
            !track.local()
                && !self.scope.is_empty()
                && track.scope == self.scope
                && track.id == format!("nas:{}", hash(&format!("{}/{}", self.scope, track.guid))),
            crate::i18n::tr(
                "只能删除当前飞牛账号的歌曲",
                "Only songs from the current fnOS account can be deleted"
            )
        );
        ensure!(
            !track.guid.is_empty()
                && track
                    .guid
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_')),
            crate::i18n::tr(
                "这首歌曲没有可单独删除的飞牛原文件",
                "This song has no separate file to delete on fnOS"
            )
        );
        ensure!(
            !track.is_cue,
            crate::i18n::tr(
                "CUE 分轨可能共用同一个原文件，无法单独删除",
                "CUE tracks may share the same file and cannot be deleted individually"
            )
        );
        Ok(())
    }
    fn delete_tracks(&self, tracks: &[Track]) -> Result<()> {
        ensure!(
            !tracks.is_empty(),
            crate::i18n::tr("请先选择歌曲", "Select songs first")
        );
        // Validate the whole batch before submitting a single irreversible request.
        // Only server GUIDs from verified tracks belong here, never file or folder paths.
        let mut guids = Vec::with_capacity(tracks.len());
        for track in tracks {
            self.check_delete(track)?;
            guids.push(&track.guid);
        }
        let body = json!({"folderPaths": [], "trackGUIDs": guids, "isPermanent": true});
        let request = self.request("folder-view/delete", &[], Some(body.to_string()))?;
        let data = self.json(request, 30)?;
        // A failed count alone cannot identify which local copies are safe to remove.
        ensure!(
            data != false
                && data.get("success").is_none_or(|v| v == true)
                && data.get("failCount").is_none_or(|v| v == 0)
                && data
                    .get("successCount")
                    .is_none_or(|v| v.as_u64() == Some(tracks.len() as u64)),
            crate::i18n::tr(
                "飞牛未确认全部删除，请先刷新曲库核对",
                "fnOS did not confirm every deletion. Refresh the library to check the results."
            )
        );
        Ok(())
    }
    fn lyrics(&self, t: &Track) -> Result<Vec<(u64, String)>> {
        let data = self.get("lyric/list", &[("trackGUID", &t.guid)])?;
        Ok(synced_lyrics(&data))
    }
    fn cover(&self, id: &str) -> Result<Vec<u8>> {
        ensure!(!id.is_empty(), crate::i18n::tr("无封面", "No artwork"));
        let b = self.request("static/cover", &[("coverId", id), ("size", "360")], None)?;
        let r = self.send(b.timeout(Duration::from_secs(12)))?;
        let mut bytes = vec![];
        r.take(2 * MIB + 1).read_to_end(&mut bytes)?;
        ensure!(
            bytes.len() <= 2 * MIB as usize,
            crate::i18n::tr("封面过大", "Artwork too large")
        );
        Ok(bytes)
    }
    fn audio(&self, t: &Track, range: Option<&str>) -> Result<Response> {
        ensure!(
            t.scope == self.scope,
            crate::i18n::tr("不是当前用户的曲目", "Track belongs to a different account")
        );
        let mut req = self.request("track/stream", &[("guid", &t.guid)], None)?;
        if let Some(r) = range {
            req = req.header(RANGE, r);
        }
        let r = self.send(req)?;
        let mime = r
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("application/octet-stream");
        ensure!(
            mime.starts_with("audio/")
                || mime.starts_with("video/mp4")
                || mime.contains("octet-stream")
                || mime.contains("application/flac"),
            crate::i18n::tr(
                "飞牛没有返回有效音频，检查音源和账号权限",
                "No audio from fnOS. Check the source and permissions."
            )
        );
        Ok(r)
    }
}
#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    #[test]
    fn lyric_selection_prefers_usable_timestamps() {
        let mut data = json!({"preferred":"b","list":[
            {"guid":"a","content":"[00:01]备用"},
            {"guid":"b","content":"[00:02]首选"}
        ]});
        assert_eq!(synced_lyrics(&data), vec![(2000, "首选".into())]);
        data["list"][1]["content"] = json!("无时间戳");
        assert_eq!(synced_lyrics(&data), vec![(1000, "备用".into())]);
        data["list"][0]["content"] = Value::Null;
        assert!(synced_lyrics(&data).is_empty());
    }
    const SITE: &str = "https://demo.fnos.net";
    const USER: &str = r#"{"code":0,"data":{"guid":"42","name":"Listener"}}"#;
    fn local_account(mut session: Session, id: &str, body: &'static str) -> Result<Session> {
        use std::{
            io::{BufRead, BufReader, Write},
            net::TcpListener,
            thread,
        };
        let server = TcpListener::bind("127.0.0.1:0")?;
        ensure!(session.origin == SITE && session.cookies.is_sensitive());
        let local = Session::fixture(server.local_addr()?);
        session.client = local.client;
        session.origin = local.origin;
        let handle = thread::spawn(move || {
            let (mut conn, _) = server.accept().unwrap();
            conn.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut lines = BufReader::new(&conn).lines();
            assert!(lines
                .next()
                .unwrap()
                .unwrap()
                .starts_with("GET /music/api/v1/user/me "));
            let mut saw_session = false;
            for line in lines {
                let line = line.unwrap();
                if line.is_empty() {
                    break;
                }
                if let Some((key, value)) = line.split_once(':') {
                    if key.eq_ignore_ascii_case("cookie") {
                        saw_session = value.trim() == "mode=relay; music-token=sample%2Fsession";
                    }
                }
            }
            assert!(
                saw_session,
                "expected the original music session and relay flag"
            );
            write!(conn, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        });
        let result = session.verify_account(id);
        handle.join().unwrap();
        let mut verified = result?;
        verified.origin = SITE.into();
        Ok(verified)
    }
    fn check_account(body: &'static str) -> Result<Session> {
        local_account(
            Session::candidate(SITE.into(), "sample%2Fsession", true)?,
            "Demo",
            body,
        )
    }

    #[test]
    fn login_requires_a_verified_account() {
        let s = check_account(USER).unwrap();
        assert_eq!(s.user, "Listener");
        assert_eq!(s.scope, hash("demo:42"));
        assert!(check_account(r#"{"code":0,"data":{}}"#).is_err());
        assert!(check_account(r#"{"code":401,"data":{"guid":"42"}}"#).is_err());
    }

    #[test]
    fn only_a_verified_music_admin_can_delete_a_file() -> Result<()> {
        for (body, expected) in [
            (USER, DeleteAccess::UnknownRole),
            (
                r#"{"code":0,"data":{"guid":"42","role":"other"}}"#,
                DeleteAccess::UnknownRole,
            ),
            (
                r#"{"code":0,"data":{"guid":"42","role":"member"}}"#,
                DeleteAccess::AdminOnly,
            ),
            (
                r#"{"code":0,"data":{"guid":"42","role":"admin"}}"#,
                DeleteAccess::Allowed,
            ),
        ] {
            let mut session = check_account(body)?;
            session.origin = "http://127.0.0.1:0".into();
            let song = track(&json!({"guid":"a"}), &session.scope).unwrap();
            assert_eq!(session.delete_access(), expected);
            if expected == DeleteAccess::Allowed {
                session.check_delete(&song)?;
            } else {
                let reason = session.check_delete(&song).unwrap_err();
                assert_eq!(
                    session.delete_tracks(&[song]).unwrap_err().to_string(),
                    reason.to_string()
                );
            }
        }
        Ok(())
    }

    #[test]
    fn api_errors_translate_known_reasons_without_echoing_server_data() {
        let denied = api_error(&json!({"code":100003,"msg":"Permission denied"}));
        let missing = api_error(&json!({"code":100005,"message":"resource not found"}));
        let fallback = api_error(&json!({"code":100003,"msg":"https://example.com/private"}));
        assert!(
            denied.contains("100003")
                && (denied.contains("权限") || denied.contains("permissions"))
        );
        assert!(
            missing.contains("100005") && (missing.contains("刷新") || missing.contains("Refresh"))
        );
        assert!(fallback.contains("100003") && !fallback.contains("private"));
        assert_ne!(fallback, denied);
    }

    #[test]
    fn session_survives_process_exit() -> Result<()> {
        use crate::model::{atomic, Settings};
        use std::{env, os::windows::process::CommandExt, process::Command};
        use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
        // The two processes share only the temporary directory. Neither creates
        // a WebView, and every account check goes to the local test server.
        const PHASE: &str = "RMUSIC_TEST_RESTART_PHASE";
        match env::var(PHASE).as_deref() {
            Ok("save") => {
                let root = env::current_dir()?;
                let s = check_account(USER)?;
                let cfg = Settings {
                    fn_id: "Demo".into(),
                    scope: s.scope.clone(),
                    username: s.user.clone(),
                    ..Default::default()
                };
                s.remember(&root, &cfg.fn_id)?;
                atomic(&root.join("settings.json"), &cfg)?;
            }
            Ok("resume") => {
                let root = env::current_dir()?;
                let cfg = Settings::read(&root)?;
                let id = cfg.resume_id().unwrap();
                let restore = |body| {
                    Session::resume_with(&root, id, &cfg.scope, |s, id| local_account(s, id, body))
                };
                let session = restore(USER)?;
                ensure!(session.user == cfg.username && session.scope == cfg.scope);
                for body in [
                    r#"{"code":401}"#,
                    r#"{"code":0,"data":{"guid":"different"}}"#,
                ] {
                    assert!(restore(body).is_err_and(|e| e.is::<ReauthorizationRequired>()));
                }
            }
            _ => {
                let tmp = tempfile::tempdir()?;
                for phase in ["save", "resume"] {
                    let output = Command::new(env::current_exe()?)
                        .args([
                            "--exact",
                            "fn_api::tests::session_survives_process_exit",
                            "--nocapture",
                        ])
                        .creation_flags(CREATE_NO_WINDOW)
                        .current_dir(tmp.path())
                        .env(PHASE, phase)
                        .output()?;
                    ensure!(
                        output.status.success()
                            && String::from_utf8_lossy(&output.stdout).contains("1 passed"),
                        "restart stage {phase} failed: {}",
                        String::from_utf8_lossy(&output.stderr)
                    );
                    ensure!(session_store::exists(tmp.path()));
                }
                let settings = std::fs::read_to_string(tmp.path().join("settings.json"))?;
                assert!(!settings.contains("sample%2Fsession"));
            }
        }
        Ok(())
    }

    pub(crate) fn expect_post(
        server: &std::net::TcpListener,
        endpoint: &str,
        expected: Value,
        response: &str,
    ) -> Result<()> {
        use std::io::{BufRead, BufReader, Write};
        let (mut socket, _) = server.accept()?;
        socket.set_read_timeout(Some(Duration::from_secs(4)))?;
        let mut reader = BufReader::new(&socket);
        let mut line = String::new();
        reader.read_line(&mut line)?;
        ensure!(line.starts_with(&format!("POST /music/api/v1/{endpoint} ")));
        let mut size = 0;
        loop {
            line.clear();
            ensure!(reader.read_line(&mut line)? > 0);
            if line.trim().is_empty() {
                break;
            }
            if let Some(n) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                size = n.trim().parse()?;
            }
        }
        let mut data = vec![0; size];
        reader.read_exact(&mut data)?;
        assert_eq!(serde_json::from_slice::<Value>(&data)?, expected);
        write!(
            socket,
            "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{response}",
            response.len()
        )?;
        Ok(())
    }
    #[test]
    fn playlist_edits_and_permanent_song_deletion_use_distinct_targets() -> Result<()> {
        use std::{net::TcpListener, thread};
        let server = TcpListener::bind("127.0.0.1:0")?;
        let session = Session::fixture(server.local_addr()?);
        let handle = thread::spawn(move || -> Result<()> {
            for (endpoint, expected) in [
                (
                    "playlist/add-track",
                    json!({"guid":"test-set","trackGUIDs":["a","b"]}),
                ),
                ("playlist/delete", json!({"guid":"test-set"})),
                (
                    "folder-view/delete",
                    json!({"folderPaths":[], "trackGUIDs":["a"], "isPermanent":true}),
                ),
            ] {
                expect_post(&server, endpoint, expected, r#"{"code":0}"#)?;
            }
            Ok(())
        });
        session.write("add", "test-set", &["a".into(), "b".into()])?;
        session.write("delete", "test-set", &[])?;
        session.delete_tracks(&[track(&json!({"guid":"a"}), "test").unwrap()])?;
        handle.join().unwrap()
    }
    #[test]
    fn invalid_track_rejects_the_entire_delete_batch() {
        let api = Session::fixture(([127, 0, 0, 1], 0).into());
        let valid = track(&json!({"guid":"one"}), "test").unwrap();
        let cue = track(&json!({"guid":"two","isCue":true}), "test").unwrap();
        assert!(api.delete_tracks(&[]).is_err());
        let error = api.delete_tracks(&[valid, cue]).unwrap_err();
        assert!(error.to_string().contains("CUE"));
    }

    #[test]
    fn cannot_delete_foreign_local_virtual_or_shared_audio() {
        let api = Session::fixture(([127, 0, 0, 1], 0).into());
        for (data, scope) in [
            (json!({"guid":"a"}), "other"),
            (json!({"guid":"a", "isCue":true}), "test"),
            (json!({"guid":"online:service:123"}), "test"),
            (json!({"guid":"virtual:123"}), "test"),
        ] {
            assert!(api.check_delete(&track(&data, scope).unwrap()).is_err());
        }
        let mut song = track(&json!({"guid":"a"}), "test").unwrap();
        song.path = Some("local.mp3".into());
        assert!(api.check_delete(&song).is_err());
        song.path = None;
        song.guid = "b".into();
        assert!(api.check_delete(&song).is_err());
    }
    #[test]
    fn remote_hosts() {
        assert!(login_url("demo").unwrap().ends_with("/demo/music/"));
        assert!(login_url("../foo").is_err());
        assert!(music_origin("https://fnos.net/id/music/").is_none());
        assert!(music_origin("https://demo.fnos.net/music/").is_some());
        assert!(Session::candidate("https://demo.fnos.net/path".into(), "sample", true).is_err());
        assert!(Session::candidate(SITE.into(), "bad; other=1", false).is_err());
        for u in [
            "https://test.fnos.net.evil.test/music/",
            "https://one:pass@a.fnos.net/music/",
            "http://me.fnos.net/music/",
        ] {
            assert!(music_origin(u).is_none())
        }
    }
    #[test]
    fn query_encoding() {
        assert_eq!(
            canonical(
                &Url::parse("https://test.invalid/?q=A%2BB+%26+C&size=99&page=1&z=null").unwrap()
            ),
            "page=1&q=A+B & C&size=99"
        )
    }
    #[test]
    fn albums_and_artists_keep_scoped_covers_counts_and_links() {
        let album = group(
            &json!({
                "guid":"ab", "name":"Record", "artists":[{"name":"First", "guid":"singer"}],
                "coverId":"album_photo", "trackCount":12, "releaseDate":"2025-08-18"
            }),
            "artistAlbums",
            "test",
        )
        .unwrap();
        assert_eq!(album["coverKey"], "art:test:album_photo");
        assert_eq!(album["artists"][0]["guid"], "singer");
        assert_eq!(album["count"], 12);
        assert_eq!(album["type"], "album");
        let person = group(&json!({
            "guid":"singer", "name":"First", "trackCount":"206", "albumCount":26, "coverId":"portrait"
        }), "artistInfo", "demo").unwrap();
        assert_eq!(person["type"], "artist");
        assert_eq!(person["count"], 206);
        assert_eq!(person["albumCount"], 26);
        assert_eq!(person["coverKey"], "art:demo:portrait");
        assert!(group(&json!({"name":"No ID"}), "artists", "demo").is_none());
    }
    #[test]
    fn track_credits_survive_cache_and_ui_serialization() {
        let t = track(
            &json!({"track": {
                "guid":"t", "artists":[{"guid":"x","name":"First"}, {"name":"Second","guid":"y"}],
                "album":{"name":"Collection","guid":"z"}
            }}),
            "test",
        )
        .unwrap();
        let stored = json!(t);
        assert_eq!(stored["artist"], "First / Second");
        assert_eq!(stored["artists"][1]["guid"], "y");
        assert_eq!(stored["albumGuid"], "z");
        let saved: Track = serde_json::from_value(stored).unwrap();
        assert_eq!(saved.artists[0].guid, "x");
        let old: Track =
            serde_json::from_value(json!({"artist":"First", "album":"Collection"})).unwrap();
        assert!(old.artists.is_empty() && old.album_guid.is_empty());
    }
    #[test]
    fn parse_virtual_track() {
        let t=track(&json!({"track":{"guid":"virtual:123","title":"demo","artists":[{"name":"a"},{"name":"b"}],"audioSpec":{"format":"flac","duration":5432}}}),"demo").unwrap();
        assert_eq!(t.artist, "a / b");
        assert_eq!(t.duration, 5432);
        assert_eq!(t.format, "FLAC");
        assert!(t.path.is_none())
    }
}
