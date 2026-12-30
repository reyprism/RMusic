//! Per-playback loopback adapter. Windows MediaPlayer can issue byte ranges, but
//! must never be given NAS cookies or an arbitrary upstream URL.
use crate::{
    cache::{Cache, SharedCache},
    model::Track,
    provider::Library,
};
use anyhow::{bail, ensure, Result};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread,
    time::Duration,
};

pub struct Relay {
    pub url: String,
    addr: SocketAddr,
    closed: Arc<AtomicBool>,
}
impl Drop for Relay {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::Release);
        let _ = TcpStream::connect_timeout(&self.addr, Duration::from_millis(80));
    }
}
type Notice = Arc<dyn Fn(Option<String>) + Send + Sync>;
impl Relay {
    pub fn open(t: Track, api: Library, cache: SharedCache, notify: Notice) -> Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        let addr = listener.local_addr()?;
        let suffix = match t.format.to_lowercase().as_str() {
            "flac" => "flac",
            "m4a" => "m4a",
            "aac" => "aac",
            "wav" => "wav",
            "ogg" => "ogg",
            "wma" => "wma",
            _ => "mp3",
        };
        let path = format!("/{}/sound.{suffix}", uuid::Uuid::new_v4().simple());
        let url = format!("http://{addr}{path}");
        let closed = Arc::new(AtomicBool::new(false));
        let end = closed.clone();
        thread::spawn(move || {
            for stream in listener.incoming() {
                if end.load(Ordering::Acquire) {
                    break;
                }
                let Ok(mut socket) = stream else { break };
                if Arc::strong_count(&end) > 8 {
                    continue;
                }
                let (api, cache, notify, t, path, end) = (
                    api.clone(),
                    cache.clone(),
                    notify.clone(),
                    t.clone(),
                    path.clone(),
                    end.clone(),
                );
                thread::spawn(move || {
                    let _ = socket.set_read_timeout(Some(Duration::from_secs(4)));
                    let _ = socket.set_write_timeout(Some(Duration::from_secs(15)));
                    let Ok((head, range)) = parse(&mut socket, &path) else {
                        let _ = socket
                            .write_all(b"HTTP/1.1 404 Not Found\r\nConnection: close\r\n\r\n");
                        return;
                    };
                    if end.load(Ordering::Acquire) {
                        return;
                    }
                    match api.audio(&t, range.as_deref()) {
                        Err(e) => {
                            let _ = socket.write_all(
                                b"HTTP/1.1 502 Bad Gateway\r\nConnection: close\r\n\r\n",
                            );
                            if !end.load(Ordering::Acquire) {
                                notify(Some(e.to_string()))
                            }
                        }
                        Ok(mut r) => {
                            let status = r.status().as_u16();
                            let mut headers=format!("HTTP/1.1 {status} {}\r\nConnection: close\r\nCache-Control: no-store\r\n",if status==206{"Partial Content"}else{"OK"});
                            for k in [
                                "content-type",
                                "content-length",
                                "content-range",
                                "accept-ranges",
                                "etag",
                                "last-modified",
                            ] {
                                if let Some(v) = r.headers().get(k).and_then(|v| v.to_str().ok()) {
                                    headers.push_str(&format!("{k}: {v}\r\n"))
                                }
                            }
                            headers.push_str("\r\n");
                            if socket.write_all(headers.as_bytes()).is_err() || head {
                                return;
                            }
                            let len = r.content_length();
                            let entire = status == 200
                                || full_range(
                                    r.headers()
                                        .get("content-range")
                                        .and_then(|v| v.to_str().ok()),
                                    len,
                                );
                            let ext = match r
                                .headers()
                                .get("content-type")
                                .and_then(|s| s.to_str().ok())
                                .and_then(|s| s.split(';').next())
                                .unwrap_or("")
                            {
                                "audio/flac" | "audio/x-flac" | "application/flac" => "flac",
                                "audio/mpeg" | "audio/mp3" => "mp3",
                                "audio/wav" | "audio/x-wav" => "wav",
                                "audio/mp4" | "video/mp4" => "m4a",
                                "audio/ogg" => "ogg",
                                "audio/aac" => "aac",
                                _ => suffix,
                            };
                            // Only stage the initial full stream. Seeking and short
                            // range probes must reach MediaPlayer without extra delay.
                            let startup = if entire
                                && range.as_deref().is_none_or(|v| v.starts_with("bytes=0-"))
                            {
                                startup_bytes(len, t.duration, ext)
                            } else {
                                0
                            };
                            let Ok(first) = read_start(&mut r, startup, &end) else {
                                if !end.load(Ordering::Acquire) {
                                    notify(Some(
                                        crate::i18n::tr(
                                            "音频预加载中断，请检查远程连接",
                                            "Audio buffering interrupted. Check your connection.",
                                        )
                                        .into(),
                                    ));
                                }
                                return;
                            };
                            if end.load(Ordering::Acquire) {
                                return;
                            }
                            let mut stream = first.as_slice().chain(r);
                            let mut write = if entire {
                                Cache::begin(&cache, &t, len, ext)
                            } else {
                                None
                            };
                            let mut buf = [0u8; 65536];
                            while !end.load(Ordering::Acquire) {
                                match stream.read(&mut buf) {
                                    Ok(0) => {
                                        if let Some(w) = write {
                                            let e = w.commit().err().map(|e| {
                                                crate::tr_format!(
                                                    "缓存未完成 · {e}",
                                                    "Incomplete cache · {e}"
                                                )
                                            });
                                            notify(e)
                                        }
                                        break;
                                    }
                                    Ok(n) => {
                                        if socket.write_all(&buf[..n]).is_err() {
                                            break;
                                        }
                                        if let Some(w) = &mut write {
                                            if let Err(e) = w.push(&buf[..n]) {
                                                write = None;
                                                notify(Some(crate::tr_format!(
                                                    "本次仅在线播放 · {e}",
                                                    "Streaming only · {e}"
                                                )))
                                            }
                                        }
                                    }
                                    Err(_) => break,
                                }
                            }
                        }
                    }
                });
            }
        });
        Ok(Self { url, closed, addr })
    }
}
// Estimate four seconds of audio and bound the allocation for unusual or
// missing duration metadata.
fn startup_bytes(len: Option<u64>, duration_ms: u64, ext: &str) -> usize {
    let bytes = match len {
        Some(size) if duration_ms > 0 => size.saturating_mul(4000).div_ceil(duration_ms),
        _ if matches!(ext, "flac" | "wav") => 512 * 1024,
        _ => 128 * 1024,
    };
    bytes
        .clamp(64 * 1024, 2 * 1024 * 1024)
        .min(len.unwrap_or(u64::MAX)) as usize
}
fn read_start(input: &mut impl Read, n: usize, closed: &AtomicBool) -> std::io::Result<Vec<u8>> {
    let mut data = vec![0; n];
    let mut filled = 0;
    while filled < n && !closed.load(Ordering::Acquire) {
        let size = input.read(&mut data[filled..])?;
        if size == 0 {
            // A short track can end before the target when its length is unknown.
            break;
        }
        filled += size;
    }
    data.truncate(filled);
    Ok(data)
}
fn full_range(range: Option<&str>, n: Option<u64>) -> bool {
    let Some(rest) = range.and_then(|s| s.strip_prefix("bytes 0-")) else {
        return false;
    };
    let Some((end, total)) = rest.split_once('/') else {
        return false;
    };
    let Ok(total) = total.parse::<u64>() else {
        return false;
    };
    total > 0 && end.parse::<u64>().ok() == Some(total - 1) && n.is_none_or(|v| v == total)
}
fn parse(input: impl Read, path: &str) -> Result<(bool, Option<String>)> {
    let mut reader = BufReader::new(input.take(16384));
    let mut s = String::new();
    reader.read_line(&mut s)?;
    let mut fields = s.split_whitespace();
    let head = match fields.next() {
        Some("GET") => false,
        Some("HEAD") => true,
        _ => bail!("method"),
    };
    ensure!(fields.next() == Some(path), "path");
    let mut range = None;
    loop {
        s.clear();
        ensure!(reader.read_line(&mut s)? > 0, "headers");
        if s == "\r\n" {
            return Ok((head, range));
        }
        if let Some((k, v)) = s.split_once(':') {
            if k.eq_ignore_ascii_case("range") {
                let v = v.trim();
                ensure!(
                    v.len() < 64
                        && v.strip_prefix("bytes=").is_some_and(|z| z.contains('-')
                            && z.bytes().all(|c| c.is_ascii_digit() || c == b'-')),
                    "range"
                );
                range = Some(v.to_owned());
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn authenticated_stream_to_fifo() {
        use std::sync::{mpsc, Mutex};
        let d = tempfile::tempdir().unwrap();
        let c = Arc::new(Mutex::new(Cache::open(d.path(), 1024).unwrap()));
        let nas = TcpListener::bind("127.0.0.1:0").unwrap();
        let session = Arc::new(crate::fn_api::Session::fixture(nas.local_addr().unwrap()));
        let server = thread::spawn(move || {
            let (mut s, _) = nas.accept().unwrap();
            s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut reader = BufReader::new(&s);
            let mut headers = String::new();
            while !headers.ends_with("\r\n\r\n") {
                assert_ne!(reader.read_line(&mut headers).unwrap(), 0)
            }
            assert!(headers.starts_with("GET /music/api/v1/track/stream?guid=example "));
            let headers = headers.to_lowercase();
            assert!(headers.contains("authx: nonce="));
            assert!(headers.contains("cookie: music-token=test-local"));
            assert!(headers.contains("range: bytes=0-"));
            s.write_all(b"HTTP/1.1 206 Partial Content\r\nContent-Type: audio/wav\r\nContent-Length: 256\r\nContent-Range: bytes 0-255/256\r\nSet-Cookie: private=test\r\nConnection: close\r\n\r\n").unwrap();
            s.write_all(&[0u8; 256]).unwrap();
        });
        let t = Track {
            id: "id".into(),
            guid: "example".into(),
            scope: "test".into(),
            format: "WAV".into(),
            ..Default::default()
        };
        let (tx, rx) = mpsc::channel();
        let relay = Relay::open(
            t,
            session,
            c.clone(),
            Arc::new(move |v| {
                let _ = tx.send(v);
            }),
        )
        .unwrap();
        let url = url::Url::parse(&relay.url).unwrap();
        let mut s = TcpStream::connect(relay.addr).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        write!(
            s,
            "GET {} HTTP/1.1\r\nHost: localhost\r\nRange: bytes=0-\r\n\r\n",
            url.path()
        )
        .unwrap();
        let mut response = Vec::new();
        s.read_to_end(&mut response).unwrap();
        assert!(response.ends_with(&[0u8; 256]));
        assert!(!String::from_utf8_lossy(&response)
            .to_lowercase()
            .contains("cookie"));
        assert!(rx.recv_timeout(Duration::from_secs(2)).unwrap().is_none());
        assert_eq!(
            std::fs::read(c.lock().unwrap().find("id").unwrap()).unwrap(),
            vec![0u8; 256]
        );
        server.join().unwrap();
    }
    #[test]
    fn startup_is_bounded_and_preserves_short_or_unknown_lengths() {
        assert_eq!(startup_bytes(Some(5_000_000), 200_000, "mp3"), 100_000);
        assert_eq!(startup_bytes(Some(30_000_000), 200_000, "flac"), 600_000);
        assert_eq!(startup_bytes(Some(u64::MAX), 1, "wav"), 2 * 1024 * 1024);
        assert_eq!(startup_bytes(Some(42), 0, "mp3"), 42);
        let closed = AtomicBool::new(false);
        let mut audio = &b"short"[..];
        let size = startup_bytes(None, 0, "mp3");
        assert_eq!(read_start(&mut audio, size, &closed).unwrap(), b"short");
        let mut audio = &b"seek"[..];
        assert!(read_start(&mut audio, 0, &closed).unwrap().is_empty());
        closed.store(true, Ordering::Release);
        assert!(read_start(&mut audio, size, &closed).unwrap().is_empty());
        assert_eq!(audio, b"seek");
    }
    #[test]
    fn avoid_fragment_cache() {
        assert!(full_range(Some("bytes 0-199/200"), Some(200)));
        assert!(!full_range(Some("bytes 0-1/200"), Some(2)));
        assert!(!full_range(Some("bytes 100-199/200"), Some(100)));
        assert!(!full_range(None, None))
    }
    #[test]
    fn local_paths() {
        assert_eq!(
            parse(
                &b"GET /demo HTTP/1.1\r\nRange: bytes=40-\r\n\r\n"[..],
                "/demo"
            )
            .unwrap(),
            (false, Some("bytes=40-".into()))
        );
        assert!(parse(&b"GET /other HTTP/1.1\r\n\r\n"[..], "/demo").is_err())
    }
}
