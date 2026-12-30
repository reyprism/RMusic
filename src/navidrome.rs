//! Navidrome via the public OpenSubsonic API. Credentials and authenticated
//! stream URLs never go to MediaPlayer, the cache index or the WebView.
use crate::{
    i18n::tr,
    model::{hash, Artist, Track, MIB},
    provider::{digest, Kind, MusicProvider, Page, Server},
    session_store,
};
use anyhow::{anyhow, bail, ensure, Result};
use reqwest::{
    blocking::{Client, RequestBuilder, Response},
    header::{CONTENT_TYPE, RANGE},
    redirect::Policy,
};
use serde_json::{json, Value};
use std::{io::Read, path::Path, time::Duration};
use url::Url;
use zeroize::Zeroizing;

const PAGE: usize = 100;

pub struct Navidrome {
    pub server: Server,
    client: Client,
    password: Zeroizing<String>,
}

fn profile(address: &str, user: &str) -> Result<Server> {
    let invalid = tr(
        "请填写完整的 HTTP 或 HTTPS 服务器地址，不含账号、查询参数或片段",
        "Enter an HTTP or HTTPS server URL without credentials, a query or a fragment",
    );
    let url = Url::parse(address.trim()).map_err(|_| anyhow!(invalid))?;
    ensure!(
        matches!(url.scheme(), "http" | "https")
            && url.has_host()
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none(),
        invalid
    );
    let address = url.as_str().trim_end_matches('/').to_owned();
    let user = user.trim();
    ensure!(
        !user.is_empty() && user.len() <= 256 && !user.contains(char::is_control),
        tr("请填写有效的用户名", "Enter a valid username")
    );
    Ok(Server {
        scope: hash(&format!("navidrome\0{address}\0{user}")),
        kind: Kind::Navidrome,
        address,
        username: user.into(),
    })
}
fn field<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or_default()
}
fn rows<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v[key].as_array().map_or(&[], Vec::as_slice)
}
fn credits(v: &Value) -> Vec<Artist> {
    let mut artists: Vec<_> = rows(v, "artists")
        .iter()
        .filter_map(|a| {
            let name = a["name"].as_str()?.to_owned();
            Some(Artist {
                name,
                guid: field(a, "id").into(),
            })
        })
        .collect();
    if artists.is_empty() && !field(v, "artist").is_empty() {
        artists.push(Artist {
            name: field(v, "artist").into(),
            guid: field(v, "artistId").into(),
        });
    }
    artists
}
fn track(v: &Value, scope: &str) -> Option<Track> {
    let guid = v["id"].as_str().filter(|s| !s.is_empty())?;
    if v["isDir"] == true || v["isVideo"] == true {
        return None;
    }
    let artists = credits(v);
    let artist = if field(v, "artist").is_empty() {
        artists
            .iter()
            .map(|a| a.name.as_str())
            .collect::<Vec<_>>()
            .join(" / ")
    } else {
        field(v, "artist").into()
    };
    Some(Track {
        id: format!("nas:{}", hash(&format!("{scope}/{guid}"))),
        scope: scope.into(),
        guid: guid.into(),
        title: v["title"].as_str().unwrap_or("未命名").into(),
        artist: if artist.is_empty() {
            "未知歌手".into()
        } else {
            artist
        },
        artists,
        album: field(v, "album").into(),
        album_guid: field(v, "albumId").into(),
        album_artist: field(v, "albumArtist").into(),
        cover_id: field(v, "coverArt").into(),
        duration: (v["duration"].as_f64().unwrap_or_default() * 1000.).round() as u64,
        track_number: v["track"].as_u64().unwrap_or_default() as u32,
        year: v["year"].as_u64().unwrap_or_default() as u32,
        favorite: !v["starred"].is_null() && v["starred"] != false,
        format: field(v, "suffix").to_ascii_uppercase(),
        ..Track::default()
    })
}
fn group(v: &Value, role: &str, scope: &str) -> Option<Value> {
    let id = v["id"].as_str().filter(|s| !s.is_empty())?;
    let name = v["name"].as_str()?;
    let cover = v["coverArt"]
        .as_str()
        .filter(|c| !c.is_empty())
        .map(|c| format!("art:{scope}:{c}"));
    Some(
        json!({"type":role,"scope":scope, "guid":id, "name":name,"coverKey":cover,
        "artist":v["artist"],"artists":credits(v),"count":v["songCount"], "albumCount":v["albumCount"],
        "releaseDate":v["year"].as_u64().map(|y|y.to_string())}),
    )
}

fn lyrics(data: &Value) -> Vec<(u64, String)> {
    for block in rows(&data["lyricsList"], "structuredLyrics") {
        if block["synced"] != true {
            continue;
        }
        let offset = block["offset"].as_i64().unwrap_or(0);
        let mut result = vec![];
        for line in rows(block, "line") {
            let Some(start) = line["start"].as_u64() else {
                continue;
            };
            let text = field(line, "value").trim();
            if !text.is_empty() {
                result.push((
                    start.saturating_add_signed(offset.saturating_neg()),
                    text.to_owned(),
                ));
            }
        }
        if !result.is_empty() {
            result.sort_by_key(|v| v.0);
            return result;
        }
    }
    vec![]
}

fn parse_response(data: Value) -> Result<Value> {
    let mut data = data;
    let body = data
        .get_mut("subsonic-response")
        .map(Value::take)
        .unwrap_or_default();
    match field(&body, "status") {
        "ok" => Ok(body),
        "failed" => match body["error"]["code"].as_u64() {
            Some(40..=44) => bail!(tr(
                "Navidrome 登录失败，请检查用户名和密码",
                "Navidrome sign-in failed. Check your username and password."
            )),
            Some(50) => bail!(tr(
                "Navidrome 账号没有此操作的权限",
                "Your Navidrome account does not have permission for this action."
            )),
            Some(70) => bail!(tr("Navidrome 找不到该项目", "Item not found on Navidrome")),
            code => bail!(
                "{} ({})",
                tr("Navidrome 请求失败", "Navidrome request failed"),
                code.unwrap_or(0)
            ),
        },
        _ => bail!(tr(
            "请检查 Navidrome 地址和服务版本",
            "Check the Navidrome address and server version"
        )),
    }
}

impl Navidrome {
    pub fn connect(address: &str, username: &str, password: Zeroizing<String>) -> Result<Self> {
        let server = profile(address, username)?;
        ensure!(
            !password.is_empty() && password.len() <= 4096,
            tr("请输入密码", "Enter your password")
        );
        let client = Client::builder()
            .http1_only()
            .retry(reqwest::retry::never())
            .redirect(Policy::none())
            .connect_timeout(Duration::from_secs(8))
            .timeout(Duration::from_secs(1800))
            .user_agent(concat!("RMusic/", env!("CARGO_PKG_VERSION")))
            .build()?;
        let session = Self {
            server,
            client,
            password,
        };
        session.get("ping", &[])?;
        Ok(session)
    }
    pub fn remember(&self, root: &Path) -> Result<()> {
        let s = &self.server;
        session_store::save(
            &s.store(root),
            &s.address,
            &s.scope,
            self.password.as_bytes(),
        )
    }
    pub fn resume(root: &Path, s: &Server) -> Result<Self> {
        ensure!(
            profile(&s.address, &s.username)? == *s,
            tr(
                "服务器信息已更改，请重新登录",
                "Server details have changed. Please sign in again."
            )
        );
        let data = session_store::load(&s.store(root), &s.address, &s.scope).map_err(|_| {
            anyhow!(tr(
                "无法恢复 Navidrome 登录，请重新输入密码",
                "Sign in to Navidrome again to restore this connection."
            ))
        })?;
        Self::connect(
            &s.address,
            &s.username,
            Zeroizing::new(std::str::from_utf8(&data)?.to_owned()),
        )
    }
    fn request(&self, endpoint: &str, args: &[(&str, &str)]) -> Result<RequestBuilder> {
        // A fresh salt per request. Send the token as form data to keep it out of URL logs.
        let salt = uuid::Uuid::new_v4().simple().to_string();
        let secret = Zeroizing::new(format!("{}{}", self.password.as_str(), salt));
        let token = Zeroizing::new(digest(&secret)?);
        let mut params = url::form_urlencoded::Serializer::new(String::new());
        params
            .extend_pairs([
                ("u", self.server.username.as_str()),
                ("s", &salt),
                ("t", token.as_str()),
                ("c", "RMusic"),
                ("v", "1.16.1"),
                ("f", "json"),
            ])
            .extend_pairs(args.iter().copied());
        Ok(self
            .client
            .post(format!("{}/rest/{endpoint}.view", self.server.address))
            .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(params.finish()))
    }
    fn send(&self, req: RequestBuilder) -> Result<Response> {
        let response = req.send().map_err(|_| {
            anyhow!(tr(
                "无法连接 Navidrome，请检查地址、网络和证书",
                "Cannot reach Navidrome. Check the server URL, network and certificate."
            ))
        })?;
        ensure!(
            response.status().is_success(),
            "{} HTTP {}",
            tr("Navidrome 请求失败", "Navidrome request failed"),
            response.status().as_u16()
        );
        Ok(response)
    }
    fn get(&self, endpoint: &str, args: &[(&str, &str)]) -> Result<Value> {
        let response = self.send(
            self.request(endpoint, args)?
                .timeout(Duration::from_secs(25)),
        )?;
        let data = serde_json::from_reader::<_, Value>(response.take(32 * MIB)).map_err(|_| {
            anyhow!(tr(
                "Navidrome 响应无效，请检查服务器地址",
                "Invalid Navidrome response. Check the server URL."
            ))
        })?;
        parse_response(data)
    }
    fn convert(&self, source: &[Value], kind: &str, total: usize) -> Page {
        let mut result = Page {
            received: source.len(),
            total: total as u64,
            ..Page::default()
        };
        for v in source {
            match kind {
                "artists" | "artistInfo" => result.items.extend(group(v, "artist", self.scope())),
                "albums" | "artistAlbums" | "albumInfo" => {
                    result.items.extend(group(v, "album", self.scope()))
                }
                "playlists" => result.items.extend(group(v, "playlist", self.scope())),
                _ => {
                    if let Some(mut song) = track(v, self.scope()) {
                        song.favorite |= kind == "favorites";
                        result.tracks.push(song);
                    }
                }
            }
        }
        result
    }
    fn artist_tracks(&self, albums: &[Value], offset: usize) -> Result<Page> {
        // getArtist returns albums, not tracks. Only open albums overlapping this page.
        let mut songs = Vec::new();
        let mut total: usize = 0;
        for album in albums {
            let count = album["songCount"].as_u64().map(|n| n as usize);
            if let Some(n) = count {
                if total.saturating_add(n) <= offset || songs.len() == PAGE {
                    total = total.saturating_add(n);
                    continue;
                }
            }
            let data = self.get("getAlbum", &[("id", field(album, "id"))])?;
            let tracks = rows(&data["album"], "song");
            songs.extend(
                tracks
                    .iter()
                    .skip(offset.saturating_sub(total))
                    .take(PAGE - songs.len())
                    .cloned(),
            );
            total = total.saturating_add(tracks.len());
        }
        Ok(self.convert(&songs, "artist", total))
    }
}

impl MusicProvider for Navidrome {
    fn scope(&self) -> &str {
        &self.server.scope
    }
    fn list(&self, kind: &str, q: &str, page: u64) -> Result<Page> {
        let offset = ((page.clamp(1, 100000) - 1) as usize) * PAGE;
        let id = [("id", q)];
        let data;
        let entries = match kind {
            "library" | "search" | "artists" | "albums" => {
                let target = match kind {
                    "artists" => "artist",
                    "albums" => "album",
                    _ => "song",
                };
                let max = (PAGE + 1).to_string();
                let count = |key| if key == target { max.as_str() } else { "0" };
                let offset_key = format!("{target}Offset");
                data = self.get(
                    "search3",
                    &[
                        ("query", if kind == "search" { q } else { "" }),
                        ("songCount", count("song")),
                        ("albumCount", count("album")),
                        ("artistCount", count("artist")),
                        (&offset_key, &offset.to_string()),
                    ],
                )?;
                let list = rows(&data["searchResult3"], target);
                // search3 has no total. Request one look-ahead row to avoid a final empty fetch.
                return Ok(self.convert(&list[..list.len().min(PAGE)], kind, offset + list.len()));
            }
            "playlists" => {
                data = self.get("getPlaylists", &[])?;
                let all = rows(&data["playlists"], "playlist");
                return Ok(self.convert(all, kind, all.len()));
            }
            "favorites" => {
                data = self.get("getStarred2", &[])?;
                rows(&data["starred2"], "song")
            }
            "playlist" => {
                data = self.get("getPlaylist", &id)?;
                rows(&data["playlist"], "entry")
            }
            "album" | "albumInfo" => {
                data = self.get("getAlbum", &id)?;
                if kind == "albumInfo" {
                    std::slice::from_ref(&data["album"])
                } else {
                    rows(&data["album"], "song")
                }
            }
            "artist" | "artistInfo" | "artistAlbums" => {
                data = self.get("getArtist", &id)?;
                let artist = &data["artist"];
                let albums = rows(artist, "album");
                match kind {
                    "artist" => return self.artist_tracks(albums, offset),
                    "artistInfo" => std::slice::from_ref(artist),
                    _ => albums,
                }
            }
            // OpenSubsonic has no per-track listening history. RMusic keeps its own.
            "history" => return Ok(Page::default()),
            _ => bail!(tr("不支持的页面", "Unsupported view")),
        };
        Ok(self.convert(
            &entries[offset.min(entries.len())..(offset + PAGE).min(entries.len())],
            kind,
            entries.len(),
        ))
    }
    fn write(&self, kind: &str, guid: &str, args: &[String]) -> Result<()> {
        let name = || {
            args.first()
                .map(String::as_str)
                .ok_or_else(|| anyhow!(tr("请填写歌单名称", "Enter a playlist name")))
        };
        match kind {
            "like" | "unlike" => self.get(
                if kind == "like" { "star" } else { "unstar" },
                &[("id", guid)],
            )?,
            "new" => self.get("createPlaylist", &[("name", name()?)])?,
            "rename" => self.get("updatePlaylist", &[("playlistId", guid), ("name", name()?)])?,
            "delete" => self.get("deletePlaylist", &[("id", guid)])?,
            "add" => {
                let mut params = vec![("playlistId", guid)];
                params.extend(args.iter().map(|id| ("songIdToAdd", id.as_str())));
                self.get("updatePlaylist", &params)?
            }
            "remove" => {
                let data = self.get("getPlaylist", &[("id", guid)])?;
                let target = name()?;
                let index = rows(&data["playlist"], "entry")
                    .iter()
                    .position(|v| field(v, "id") == target)
                    .ok_or_else(|| {
                        anyhow!(tr(
                            "歌单已更改，请刷新后重试",
                            "Playlist changed. Refresh and try again."
                        ))
                    })?;
                self.get(
                    "updatePlaylist",
                    &[
                        ("playlistId", guid),
                        ("songIndexToRemove", &index.to_string()),
                    ],
                )?
            }
            _ => bail!(tr("不支持的操作", "Unsupported action")),
        };
        Ok(())
    }
    fn lyrics(&self, t: &Track) -> Result<Vec<(u64, String)>> {
        ensure!(t.scope == self.scope());
        Ok(lyrics(&self.get("getLyricsBySongId", &[("id", &t.guid)])?))
    }
    fn cover(&self, id: &str) -> Result<Vec<u8>> {
        let r = self.send(
            self.request("getCoverArt", &[("id", id), ("size", "360")])?
                .timeout(Duration::from_secs(12)),
        )?;
        let mut bytes = vec![];
        r.take(2 * MIB + 1).read_to_end(&mut bytes)?;
        ensure!(bytes.len() <= 2 * MIB as usize);
        Ok(bytes)
    }
    fn audio(&self, t: &Track, range: Option<&str>) -> Result<Response> {
        ensure!(
            t.scope == self.scope() && !t.local(),
            tr(
                "请选择当前服务器的歌曲",
                "Select a song on the current server"
            )
        );
        let mut req = self.request("stream", &[("id", &t.guid), ("format", "raw")])?;
        if let Some(bytes) = range {
            req = req.header(RANGE, bytes);
        }
        let r = self.send(req)?;
        let mime = r
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        ensure!(
            mime.starts_with("audio/")
                || mime.starts_with("video/mp4")
                || mime.starts_with("application/octet-stream")
                || mime.starts_with("application/ogg")
                || mime.starts_with("application/flac"),
            tr(
                "Navidrome 未返回音频，请检查曲目和账号权限",
                "Navidrome returned no audio. Check the track and account permissions."
            )
        );
        Ok(r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader},
        net::TcpListener,
        thread,
    };

    #[test]
    fn identity_includes_server_path_and_user() -> Result<()> {
        let first = profile("HTTPS://Home.test:443/music/", "alex")?;
        assert_eq!(first, profile("https://home.test/music", "alex")?);
        for (url, user) in [
            ("https://home.test", "alex"),
            ("https://home.test/music", "lee"),
            ("https://backup.test/music", "alex"),
        ] {
            let other = profile(url, user)?;
            assert_ne!(
                track(&json!({"id":"1"}), &first.scope).unwrap().id,
                track(&json!({"id":"1"}), &other.scope).unwrap().id
            );
        }
        for url in [
            "localhost:4533",
            "file:///test",
            "https://a:b@example.org",
            "https://host/?v=1",
            "https://host/#key",
        ] {
            assert!(profile(url, "user").is_err());
        }
        assert!(parse_response(json!([])).is_err());
        assert!(parse_response(json!({"subsonic-response":{"status":"failed","error":{"code":40,"message":"untrusted"}}})).unwrap_err().to_string().find("untrusted").is_none());
        Ok(())
    }

    #[test]
    fn synced_lines_use_milliseconds_and_open_subsonic_offset() {
        let lines = json!({"lyricsList":{"structuredLyrics":[{"synced":false},
            {"synced":true,"offset":100,"line":[{"value":"B","start":2200},{"value":"A","start":50},{"value":""}]}]}});
        assert_eq!(lyrics(&lines), vec![(0, "A".into()), (2100, "B".into())]);
    }

    #[test]
    fn navidrome_form_auth_paging_media_writes_and_restore() -> Result<()> {
        use std::io::Write;
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let base = format!("http://{}/nd/", listener.local_addr()?);
        let server = thread::spawn(move || -> Result<()> {
            let mut last_salt = String::new();
            let sample = json!({"id":"s1", "title":"Test", "artist":"One / Two", "artists":[{"id":"a","name":"One"},{"id":"b","name":"Two"}],
                "albumId":"al","album":"Album","coverArt":"c","duration":123.5,"track":7,"suffix":"flac"});
            for action in [
                "ping",
                "search3",
                "search3",
                "search3",
                "getAlbum",
                "getArtist",
                "getAlbum",
                "getPlaylists",
                "getPlaylist",
                "getStarred2",
                "star",
                "unstar",
                "createPlaylist",
                "updatePlaylist",
                "updatePlaylist",
                "getPlaylist",
                "updatePlaylist",
                "deletePlaylist",
                "getLyricsBySongId",
                "getCoverArt",
                "stream",
                "ping",
            ] {
                let (mut socket, _) = listener.accept()?;
                socket.set_read_timeout(Some(Duration::from_secs(5)))?;
                let mut input = BufReader::new(&socket);
                let mut headers = String::new();
                while !headers.ends_with("\r\n\r\n") {
                    assert_ne!(input.read_line(&mut headers)?, 0);
                }
                assert!(headers.starts_with(&format!("POST /nd/rest/{action}.view HTTP/1.1")));
                let headers = headers.to_lowercase();
                let length: usize = headers
                    .lines()
                    .find_map(|line| line.strip_prefix("content-length: "))
                    .unwrap()
                    .parse()?;
                let mut body = vec![0; length];
                input.read_exact(&mut body)?;
                let args: Vec<_> = url::form_urlencoded::parse(&body).collect();
                let arg = |name: &str| {
                    args.iter()
                        .find(|(k, _)| k == name)
                        .map_or("", |(_, v)| v.as_ref())
                };
                assert_eq!(arg("u"), "test + user");
                assert_eq!(arg("f"), "json");
                assert_eq!(arg("p"), "");
                assert_ne!(arg("s"), last_salt);
                last_salt = arg("s").to_owned();
                assert_eq!(arg("t"), digest(&format!(" demo + {last_salt}"))?);
                let mut data = json!({"status":"ok"});
                match action {
                    "search3" => {
                        assert_eq!(arg("songCount"), "101");
                        let n = match (arg("query"), arg("songOffset")) {
                            ("", "0") => 101,
                            ("", "100") | ("a&b +", "0") => 1,
                            other => panic!("Unexpected query {other:?}"),
                        };
                        data["searchResult3"] = json!({"song":vec![sample.clone();n]});
                    }
                    "getArtist" => {
                        data["artist"] =
                            json!({"id":"a","name":"One","album":[{"id":"al","songCount":1}]});
                    }
                    "getAlbum" => {
                        assert_eq!(arg("id"), "al");
                        data["album"] = json!({"name":"Album","id":"al","song":[sample]});
                    }
                    "getPlaylists" => {
                        data["playlists"] =
                            json!({"playlist":[{"id":"p","name":"Saved","songCount":2}]})
                    }
                    "getPlaylist" => data["playlist"] = json!({"entry":[{"id":"other"},sample]}),
                    "getStarred2" => data["starred2"] = json!({"song":[sample]}),
                    "star" | "unstar" => assert_eq!(arg("id"), "s1"),
                    "createPlaylist" => assert_eq!(arg("name"), "Listen later"),
                    "deletePlaylist" => assert_eq!(arg("id"), "p"),
                    "updatePlaylist" => {
                        assert_eq!(arg("playlistId"), "p");
                        if !arg("songIdToAdd").is_empty() {
                            assert_eq!(
                                args.iter()
                                    .filter(|(k, _)| k == "songIdToAdd")
                                    .map(|(_, v)| v.as_ref())
                                    .collect::<Vec<_>>(),
                                ["s1", "s2"]
                            );
                        } else if !arg("name").is_empty() {
                            assert_eq!(arg("name"), "Mix");
                        } else {
                            assert_eq!(arg("songIndexToRemove"), "1");
                        }
                    }
                    "getLyricsBySongId" => {
                        data["lyricsList"] = json!({"structuredLyrics":[{"synced":true,"line":[{"start":100,"value":"demo"}]}]})
                    }
                    "stream" | "getCoverArt" => {
                        let mime = if action == "stream" {
                            assert!(headers.contains("range: bytes=2-"));
                            assert_eq!(arg("format"), "raw");
                            "audio/flac"
                        } else {
                            assert_eq!(arg("id"), "c");
                            "image/png"
                        };
                        write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nContent-Length: 3\r\nConnection: close\r\n\r\nabc")?;
                        continue;
                    }
                    _ => {}
                }
                let reply = json!({"subsonic-response":data}).to_string();
                write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",reply.len())?;
            }
            Ok(())
        });
        let api = Navidrome::connect(&base, "test + user", Zeroizing::new(" demo + ".into()))?;
        let first = api.list("library", "", 1)?;
        assert_eq!(
            (first.total, first.received, first.tracks.len()),
            (101, 100, 100)
        );
        assert_eq!(api.list("library", "", 2)?.tracks.len(), 1);
        let t = api.list("search", "a&b +", 1)?.tracks.remove(0);
        assert_eq!(
            (&t.artists[1].guid, t.duration, t.track_number),
            (&"b".to_string(), 123500, 7)
        );
        assert_eq!(api.list("album", "al", 1)?.tracks[0].id, t.id);
        assert_eq!(api.list("artist", "a", 1)?.tracks[0].id, t.id);
        assert_eq!(api.list("playlists", "", 1)?.items[0]["count"], 2);
        assert_eq!(api.list("playlist", "p", 1)?.tracks.len(), 2);
        assert!(api.list("favorites", "", 1)?.tracks[0].favorite);
        api.write("like", "s1", &[])?;
        api.write("unlike", "s1", &[])?;
        api.write("new", "", &["Listen later".into()])?;
        api.write("rename", "p", &["Mix".into()])?;
        api.write("add", "p", &["s1".into(), "s2".into()])?;
        api.write("remove", "p", &["s1".into()])?;
        api.write("delete", "p", &[])?;
        assert!(api.delete_tracks(std::slice::from_ref(&t)).is_err());
        assert_eq!(api.lyrics(&t)?, vec![(100, "demo".into())]);
        assert_eq!(api.cover("c")?, b"abc");
        assert_eq!(api.audio(&t, Some("bytes=2-"))?.bytes()?.as_ref(), b"abc");
        let root = tempfile::tempdir()?;
        api.remember(root.path())?;
        assert!(!serde_json::to_string(&api.server)?.contains("demo"));
        let restored = Navidrome::resume(root.path(), &api.server)?;
        assert_eq!(restored.scope(), api.scope());
        let mut altered = api.server.clone();
        altered.address.push_str("/other");
        assert!(Navidrome::resume(root.path(), &altered).is_err());
        server.join().unwrap()
    }
}
