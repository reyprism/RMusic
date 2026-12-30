//! A hidden native smoke test. Never starts a tray icon, never uses the user's profile.
use super::*;
use anyhow::{ensure, Result};
use std::{
    fs,
    io::Write,
    time::{Duration, Instant},
};
fn silent_wav(rate: u32, channels: u16) -> Result<Vec<u8>> {
    let mut file = Vec::new();
    let width = channels * 2;
    let byte_rate = rate * u32::from(width);
    let count = byte_rate * 12;
    file.write_all(b"RIFF")?;
    file.write_all(&(36 + count).to_le_bytes())?;
    file.write_all(b"WAVEfmt \x10\0\0\0\x01\0")?;
    file.write_all(&channels.to_le_bytes())?;
    file.write_all(&rate.to_le_bytes())?;
    file.write_all(&byte_rate.to_le_bytes())?;
    file.write_all(&width.to_le_bytes())?;
    file.write_all(b"\x10\0data")?;
    file.write_all(&count.to_le_bytes())?;
    file.resize(44 + count as usize, 0);
    Ok(file)
}

#[test]
#[ignore = "Windows integration: muted MediaPlayer with a stalled loopback stream"]
fn interrupted_start() -> Result<()> {
    use std::{
        io::{BufRead, BufReader},
        net::TcpListener,
        sync::{Arc, Mutex},
        thread,
    };
    unsafe { RoInitialize(RO_INIT_SINGLETHREADED)? }
    let dir = tempfile::tempdir()?;
    let data = silent_wav(96_000, 2)?;
    let nas = TcpListener::bind("127.0.0.1:0")?;
    let session = Session::fixture(nas.local_addr()?);
    let (first, received) = mpsc::channel();
    let (release, resume) = mpsc::channel();
    let server = thread::spawn(move || -> Result<()> {
        let (mut conn, _) = nas.accept()?;
        conn.set_read_timeout(Some(Duration::from_secs(5)))?;
        let mut reader = BufReader::new(&conn);
        let mut headers = String::new();
        while !headers.ends_with("\r\n\r\n") {
            ensure!(reader.read_line(&mut headers)? > 0);
        }
        let size = data.len();
        write!(conn, "HTTP/1.1 206 Partial Content\r\nContent-Type: audio/wav\r\nContent-Length: {size}\r\nContent-Range: bytes 0-{}/{size}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n", size-1)?;
        // Stop after 3.33 s of PCM, just past the player's own startup threshold.
        let at = 1248 * 1024;
        for chunk in data[..at].chunks(64 * 1024) {
            conn.write_all(chunk)?;
            thread::sleep(Duration::from_millis(24));
        }
        first.send(())?;
        resume.recv_timeout(Duration::from_secs(8))?;
        conn.write_all(&data[at..])?;
        Ok(())
    });
    let track = Track {
        id: "silent".into(),
        guid: "silent".into(),
        scope: "test".into(),
        duration: 12000,
        format: "WAV".into(),
        ..Default::default()
    };
    let cache = Arc::new(Mutex::new(cache::Cache::open(dir.path(), 0)?));
    let relay = relay::Relay::open(track.clone(), Arc::new(session), cache, Arc::new(|_| {}))?;
    let mut player = audio::Player::new(0.)?;
    player.open(&relay.url, &track, 0)?;
    let until = Instant::now() + Duration::from_secs(6);
    while received.try_recv().is_err() {
        ensure!(Instant::now() < until, "No audio request");
        pump_messages();
        thread::sleep(Duration::from_millis(10));
    }
    let delay = Instant::now() + Duration::from_millis(4700);
    let mut early = 0;
    while Instant::now() < delay {
        pump_messages();
        early = early.max(player.time().0);
        thread::sleep(Duration::from_millis(10));
    }
    eprintln!("Playback position before the stream resumed: {early} ms");
    release.send(())?;
    let until = Instant::now() + Duration::from_secs(6);
    // Check the clock actually advances past the simulated stall.
    while player.time().0 < 3500 {
        ensure!(Instant::now() < until, "Playback did not resume");
        pump_messages();
        thread::sleep(Duration::from_millis(10));
    }
    server.join().unwrap()?;
    drop(player);
    unsafe { RoUninitialize() }
    ensure!(
        early == 0,
        "Short burst before the initial buffer was ready"
    );
    Ok(())
}
#[test]
#[ignore = "Windows integration: hidden WebView2 and muted local audio"]
fn hidden_app() -> Result<()> {
    let mut token = 0;
    unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        OleInitialize(None)?;
        let startup = gp::GdiplusStartupInput {
            GdiplusVersion: 1,
            ..Default::default()
        };
        ensure!(gp::GdiplusStartup(&mut token, &startup, null_mut()) == 0);
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("Test - 静音.wav");
    fs::write(&path, silent_wav(44100, 1)?)?;
    fs::write(
        path.with_extension("lrc"),
        "[00:00]测试开场\n[00:00.25]测试换行",
    )?;
    let cfg = model::Settings {
        language: i18n::Language::Chinese,
        cache_root: dir.path().join("audio"),
        files: vec![path],
        volume: 0.,
        ..Default::default()
    };
    let h = unsafe { shell::window()? };
    unsafe {
        ensure!(!mini::app_icon(16).is_null(), "Missing tray icon");
        ensure!(
            SendMessageW(h, WM_GETICON, ICON_SMALL as usize, 0) != 0,
            "Missing window icon"
        );
        ensure!(IsWindowVisible(h) == 0, "Application host became visible");
    }
    let (tx, rx) = mpsc::channel();
    let _ = BUS.set((h as usize, tx));
    // The same stable top-level HWND must receive single-instance activation,
    // even when the strip does not exist. A sent broadcast bypasses GetMessage.
    unsafe {
        ensure!(FindWindowW(wide(shell::CLASS).as_ptr(), null()) == h);
        SendMessageW(h, shell::OPEN, 0, 0);
        ensure!(matches!(rx.try_recv(), Ok(Event::Action("open"))));
        SendMessageW(h, WM_HOTKEY, 2, 0);
        ensure!(matches!(rx.try_recv(), Ok(Event::Hotkey(1))));
    }
    let mut app = app::App::new(dir.path().into(), h, cfg, true)?;
    app.boot(true)?;
    let moved = app.panel.as_ref().unwrap().move_hidden();
    let until = Instant::now() + Duration::from_secs(22);
    let mut state = 0;
    let mut next = Instant::now();
    while Instant::now() < until && state < 6 {
        pump_messages();
        while let Ok(event) = rx.try_recv() {
            match &event {
                Event::Ui(v) if v["cmd"] == "ready" => {
                    eprintln!("WebView2 loaded");
                    if state == 0 {
                        state = 1
                    } else if state == 4 {
                        let restored = app.panel.as_ref().unwrap();
                        ensure!(!restored.visible());
                        assert_eq!(restored.placement(), Some(moved));
                        state = 5
                    }
                }
                Event::Failed => anyhow::bail!("MediaPlayer rejected silent test WAV"),
                _ => {}
            }
            app.handle(event)?;
        }
        if Instant::now() >= next {
            match state {
                1 if dir.path().join("local.json").exists() => {
                    let list: Vec<Track> =
                        serde_json::from_slice(&fs::read(dir.path().join("local.json"))?)?;
                    ensure!(list.len() == 1);
                    eprintln!("Scanned local library");
                    app.handle(Event::Ui(
                        serde_json::json!({"cmd":"play","id":list[0].id,"queue":[list[0].id]}),
                    ))?;
                    state = 2;
                }
                2 if app.sample_clock().0 > 80 => {
                    ensure!(app.sample_clock().1 >= 11900);
                    app.handle(Event::Action("mini"))?;
                    ensure!(app.panel.is_none());
                    ensure!(model::Settings::read(dir.path())?.window == Some(moved));
                    eprintln!(
                        "Full view released; still playing at {:?}",
                        app.sample_clock()
                    );
                    next = Instant::now() + Duration::from_millis(450);
                    state = 3;
                }
                3 => {
                    ensure!(
                        app.sample_clock().0 >= 450,
                        "Music stopped when panel closed"
                    );
                    ensure!(app.cfg.pause_on_lock);
                    simulate_session_change(&mut app, h, &rx, WTS_SESSION_LOCK)?;
                    let paused = app.sample_clock().0;
                    simulate_session_change(&mut app, h, &rx, WTS_SESSION_LOCK)?;
                    simulate_session_change(&mut app, h, &rx, WTS_SESSION_UNLOCK)?;
                    ensure!(
                        paused >= 400 && app.sample_clock().0.abs_diff(paused) < 40,
                        "Lock did not preserve the paused position"
                    );
                    let (old_strip, alpha, face) = app.mini.test_frame()?;
                    unsafe {
                        ensure!(
                            GetWindowThreadProcessId(h, null_mut())
                                != GetWindowThreadProcessId(old_strip, null_mut())
                        );
                        let created = RegisterWindowMessageW(wide("TaskbarCreated").as_ptr());
                        SendMessageW(h, created, 0, 0);
                    }
                    let mut restarted = false;
                    while let Ok(event) = rx.try_recv() {
                        let created = matches!(event, Event::TaskbarCreated);
                        app.handle(event)?;
                        if created {
                            restarted = true;
                            break;
                        }
                    }
                    ensure!(restarted, "Host missed TaskbarCreated");
                    let (strip, new_alpha, restored) = app.mini.test_frame()?;
                    ensure!(strip != old_strip && restored == face && alpha == new_alpha);
                    unsafe {
                        ensure!(
                            IsWindow(old_strip) == 0 && IsWindow(h) != 0 && IsWindowVisible(h) == 0
                        );
                    }
                    ensure!(
                        face.line == "测试换行" && face.progress.is_some(),
                        "Local LRC did not follow playback after switching to mini"
                    );
                    check_mini_volume(&mut app, strip, &rx)?;
                    // The hidden mini must open the desktop view from the cover,
                    // including when it is displaying the default music icon.
                    unsafe {
                        PostMessageW(strip, WM_LBUTTONDOWN, 0, (20 << 16) | 24);
                        PostMessageW(strip, WM_LBUTTONUP, 0, (20 << 16) | 24);
                    }
                    state = 4;
                }
                5 => {
                    // The UI's ready message precedes the first sync and may
                    // also precede decoding the logo in the new WebView.
                    if view_matches(
                        &app,
                        r#"document.querySelector('.now b')?.innerText.includes('静音') &&
                            document.querySelector('.brand img')?.naturalWidth > 0"#,
                        "Restored track and logo",
                    )? {
                        state = 6;
                    } else {
                        next = Instant::now() + Duration::from_millis(100);
                    }
                }
                _ => {}
            }
        }
        std::thread::sleep(Duration::from_millis(12))
    }
    ensure!(
        state == 6,
        "Timed out while waiting for native smoke stage {state}"
    );
    ensure!(
        app.mini.test_frame()?.2.line == "测试换行",
        "Mini was hidden or stale while the main panel was open"
    );
    check_view(
        &app,
        r#"document.querySelector('.hero-line[aria-current="true"]')?.innerText === '测试换行'"#,
        "Home lyrics and mini player disagreed after reopening the panel",
    )?;
    check_options_and_lyrics(&mut app, &rx)?;
    check_theme_color(&mut app, &rx)?;
    check_cover(&mut app, &rx)?;
    check_lock_option(&mut app, h, &rx, dir.path())?;
    check_desktop_preferences(&mut app, &rx, dir.path())?;
    let saved = model::Settings::read(dir.path())?;
    ensure!(saved.opacity == 73 && !saved.lyric_progress && saved.window == Some(moved));
    ensure!(saved.theme_color == model::ThemeColor([8, 182, 171]));
    check_library(&mut app, &rx, dir.path())?;
    login::tests::check_switch_profile(dir.path())?;
    let first = login::tests::check_hidden_login(dir.path(), &rx)?;
    app.check_login_result(first, Err(anyhow::anyhow!("test failure")))?;
    ensure!(!session_store::exists(dir.path()));
    check_view(
        &app,
        r#"document.querySelector('.dialog [role="alert"]')?.innerText === 'test failure' && document.querySelector('.dialog .primary')?.innerText.includes('重新连接')"#,
        "Sign-in failure did not show a retry dialog",
    )?;
    let retry = login::tests::check_hidden_login(dir.path(), &rx)?;
    let session = Session::fixture(([127, 0, 0, 1], 0).into());
    app.check_login_result(retry, Ok(session))?;
    ensure!(session_store::exists(
        &app.cfg.active_server().unwrap().store(dir.path())
    ));
    // Read the rendered page after the native success event. No list requests
    // from this synthetic account are dispatched to a server.
    check_view(
        &app,
        r#"!document.querySelector('.shade:not(.modal-leave-active) .dialog') && document.querySelector('.connection').innerText.trim() === 'test' && document.querySelector('.heading h1').innerText === '歌曲'"#,
        "Sign-in did not open the music library",
    )?;
    check_music_links(&app, &rx)?;
    app.handle(Event::Action("mini"))?;
    app.handle(Event::Lyrics(
        app.cfg.last.clone(),
        model::parse_lrc("[00:59]测试首行\n[00:59]测试译文"),
    ))?;
    app.tell("临时提示".into());
    unsafe {
        ensure!(IsWindowVisible(h) == 0, "Application host became visible");
        let (_, alpha, face) = app.mini.test_frame()?;
        ensure!(alpha == 186, "73% opacity was not applied to the mini");
        ensure!(
            face.theme_color == saved.theme_color,
            "Mini lost the selected color"
        );
        ensure!(face.name == "临时提示" && face.line == "测试首行" && face.progress.is_none());
        app.handle(Event::Timer(4))?;
        app.cfg.lyric_progress = true;
        app.handle(Event::Lyrics(
            app.cfg.last.clone(),
            model::parse_lrc("[00:00]当前歌词"),
        ))?;
        app.handle(Event::Lyrics(app.cfg.last.clone(), vec![]))?;
        app.handle(Event::Lyrics(
            "stale".into(),
            model::parse_lrc("[00:00]上一首"),
        ))?;
        let (_, _, face) = app.mini.test_frame()?;
        ensure!(face.name != "临时提示" && face.line == "当前歌词" && face.progress.is_some());
        app.cfg.lyric_progress = false;
        ensure!(
            IsWindowVisible(h) == 0,
            "Rendering activated a hidden window"
        );
    }
    app.shutdown();
    drop(app);
    check_queue_resume(dir.path(), h, &rx)?;
    check_restart(dir.path(), h, &rx)?;
    check_song_deletion(h, &rx)?;
    check_servers(h, &rx)?;
    unsafe {
        DestroyWindow(h);
        gp::GdiplusShutdown(token);
        OleUninitialize();
        RoUninitialize();
    }
    Ok(())
}

fn check_servers(h: HWND, rx: &mpsc::Receiver<Event>) -> Result<()> {
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
        thread,
    };
    let root = tempfile::tempdir()?;
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let address = format!("http://{}", listener.local_addr()?);
    let responder = thread::spawn(move || -> Result<()> {
        for path in ["first", "second", "first"] {
            let (mut socket, _) = listener.accept()?;
            socket.set_read_timeout(Some(Duration::from_secs(5)))?;
            let mut input = BufReader::new(&socket);
            let mut headers = String::new();
            while !headers.ends_with("\r\n\r\n") {
                ensure!(input.read_line(&mut headers)? > 0);
            }
            ensure!(headers.starts_with(&format!("POST /{path}/rest/ping.view ")));
            let n: usize = headers
                .to_ascii_lowercase()
                .lines()
                .find_map(|line| line.strip_prefix("content-length: "))
                .unwrap()
                .parse()?;
            input.read_exact(&mut vec![0; n])?;
            let body = r#"{"subsonic-response":{"status":"ok"}}"#;
            write!(
                socket,
                "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )?;
        }
        Ok(())
    });
    let mut cfg = model::Settings {
        cache_root: root.path().join("cache"),
        volume: 0.,
        ..Default::default()
    };
    let mut app = app::App::new(root.path().into(), h, cfg.clone(), true)?;
    let wait_login = |app: &mut app::App| -> Result<()> {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let e = rx.recv_timeout(deadline.saturating_duration_since(Instant::now()))?;
            if let Event::NavLogin(key, result) = e {
                let session = result?;
                let expected = session.server.scope.clone();
                app.handle(Event::NavLogin(key, Ok(session)))?;
                ensure!(app.cfg.scope == expected && app.panel.is_none());
                return Ok(());
            }
        }
    };
    for path in ["first", "second"] {
        app.handle(Event::Ui(serde_json::json!({"cmd":"connectNavidrome","address":format!("{address}/{path}"),"username":"user","password":"fixture-only"})))?;
        wait_login(&mut app)?;
    }
    app.shutdown();
    drop(app);
    cfg = model::Settings::read(root.path())?;
    ensure!(!serde_json::to_string(&cfg)?.contains("fixture-only"));
    ensure!(cfg.servers.len() == 2 && cfg.scope == cfg.servers[1].scope);
    let first = cfg.servers[0].clone();
    let second = cfg.servers[1].clone();
    let mut app = app::App::new(root.path().into(), h, cfg, true)?;
    app.handle(Event::Ui(
        serde_json::json!({"cmd":"switchServer","id":first.scope}),
    ))?;
    wait_login(&mut app)?;
    ensure!(app.cfg.scope == first.scope && app.cfg.servers.len() == 2);
    app.handle(Event::Ui(
        serde_json::json!({"cmd":"removeServer","id":second.scope}),
    ))?;
    ensure!(!session_store::exists(&second.store(root.path())));
    ensure!(session_store::exists(&first.store(root.path())));
    app.handle(Event::Ui(serde_json::json!({"cmd":"disconnect"})))?;
    ensure!(!session_store::exists(&first.store(root.path())));
    ensure!(!app.cfg.auto_connect && app.cfg.servers.len() == 1);
    app.handle(Event::Ui(
        serde_json::json!({"cmd":"removeServer","id":first.scope}),
    ))?;
    ensure!(app.cfg.servers.is_empty() && app.cfg.scope.is_empty());
    app.shutdown();
    responder.join().unwrap()
}

fn check_desktop_preferences(
    app: &mut app::App,
    rx: &mpsc::Receiver<Event>,
    root: &std::path::Path,
) -> Result<()> {
    use serde_json::json;
    for language in ["en", "zh-CN"] {
        check_view(
            app,
            &format!(
                r#"(() => {{
                const select = document.querySelector('#language')
                select.value = '{language}'
                select.dispatchEvent(new Event('change', {{ bubbles: true }}))
                return true
            }})()"#
            ),
            "Language setting missing",
        )?;
        receive_option(app, rx, "language")?;
        let saved = model::Settings::read(root)?;
        ensure!(serde_json::to_value(saved.language)? == language);
        if language == "en" {
            ensure!(crate::i18n::tr("下一首", "Next") == "Next");
            check_view(
                app,
                r#"document.documentElement.lang === 'en' &&
                document.querySelector('.heading h1').innerText === 'Settings' &&
                document.querySelector('.shortcut-key') === null &&
                document.querySelector('[aria-label="Global shortcuts"]') !== null &&
                document.querySelector('main').innerText.includes('Add server')"#,
                "Language change was not applied to the live library",
            )?;
        }
    }
    check_view(
        app,
        r#"document.querySelector('[aria-label="全局快捷键"]').click(); true"#,
        "Hotkeys switch missing",
    )?;
    receive_option(app, rx, "hotkeys")?;
    check_view(
        app,
        r#"
        (() => {
            const buttons = [...document.querySelectorAll('.shortcut-key')]
            if (buttons.map(b => b.innerText).join('|') !== 'Ctrl + Alt + 空格|Ctrl + Alt + ←|Ctrl + Alt + →|Ctrl + Alt + M') return false
            buttons[3].click()
            window.dispatchEvent(new KeyboardEvent('keydown', {code:'KeyJ',key:'J',ctrlKey:true,shiftKey:true}))
            return true
        })()
    "#,
        "Hotkey editor did not show the new defaults",
    )?;
    receive_option(app, rx, "shortcuts")?;
    let saved = model::Settings::read(root)?;
    ensure!(saved.hotkeys && saved.shortcuts.window == "Ctrl+Shift+J");
    ensure!(app
        .handle(Event::Ui(
            json!({"cmd":"options","shortcuts":{"window":"Ctrl+Alt+Space"}})
        ))
        .is_err());
    ensure!(app.cfg.shortcuts == saved.shortcuts);
    app.handle(Event::Ui(json!({"cmd":"recordShortcut","value":true})))?;
    app.handle(Event::Hotkey(3))?;
    ensure!(
        app.panel.is_some(),
        "Recording an existing binding toggled the window"
    );
    app.handle(Event::Ui(json!({"cmd":"recordShortcut","value":false})))?;
    let toggle_mini = |app: &mut app::App| -> Result<()> {
        check_view(
            app,
            r#"document.querySelector('.section-title [aria-label="迷你播放器"]').click(); true"#,
            "Mini switch missing",
        )?;
        receive_option(app, rx, "miniEnabled")
    };
    toggle_mini(app)?;
    ensure!(!model::Settings::read(root)?.mini_enabled && app.mini.test_frame().is_err());
    app.handle(Event::Hotkey(3))?;
    app.handle(Event::TaskbarCreated)?;
    ensure!(app.panel.is_none() && app.mini.test_frame().is_err());
    app.handle(Event::Hotkey(3))?;
    let until = Instant::now() + Duration::from_secs(8);
    'ready: loop {
        pump_messages();
        for event in rx.try_iter() {
            let ready = matches!(&event, Event::Ui(v) if v["cmd"] == "ready");
            app.handle(event)?;
            if ready {
                break 'ready;
            }
        }
        ensure!(Instant::now() < until, "Window did not reopen");
        std::thread::sleep(Duration::from_millis(10));
    }
    check_view(
        app,
        r#"
        document.querySelector('.heading h1')?.innerText === '设置'
          && !document.querySelector('header .mini')
          && !document.querySelector('[aria-label="不透明度"]')
          && document.querySelector('.shortcut-grid').innerText.includes('Ctrl + Shift + J')
    "#,
        "Page, hotkeys or disabled mini did not survive WebView recreation",
    )?;
    toggle_mini(app)?;
    ensure!(app.cfg.mini_enabled && app.mini.test_frame().is_ok() && app.panel.is_some());
    app.handle(Event::Ui(
        json!({"cmd":"options","hotkeys":false,"shortcuts":{}}),
    ))?;
    ensure!(app.cfg.shortcuts == shortcuts::Shortcuts::default());
    Ok(())
}

// Local files and a loopback server only. Check both single and batch deletion during playback.
fn check_song_deletion(h: HWND, rx: &mpsc::Receiver<Event>) -> Result<()> {
    use serde_json::json;
    use std::{
        collections::HashMap,
        net::TcpListener,
        sync::{Arc, Mutex},
        thread,
    };
    let root = tempfile::tempdir()?;
    let make = |guid| fn_api::track(&json!({"guid":guid, "title":guid}), "test").unwrap();
    let songs = [make("first"), make("second"), make("third"), make("fourth")];
    let ids = songs.each_ref().map(|song| song.id.clone());
    let cfg = model::Settings {
        language: i18n::Language::Chinese,
        scope: "test".into(),
        fn_id: "demo".into(),
        cache_root: root.path().join("cache"),
        history: ids.to_vec(),
        volume: 0.,
        ..Default::default()
    };
    let wav = silent_wav(44100, 1)?;
    let capacity = (songs.len() * wav.len()) as u64;
    let store = Arc::new(Mutex::new(cache::Cache::open(&cfg.cache_root, capacity)?));
    for song in &songs {
        let mut transfer =
            cache::Cache::begin(&store, song, Some(wav.len() as u64), "wav").unwrap();
        transfer.push(&wav)?;
        transfer.commit()?;
    }
    let paths = ids
        .each_ref()
        .map(|id| store.lock().unwrap().find(id).unwrap());
    drop(store);
    let mut app = app::App::new(root.path().into(), h, cfg, true)?;
    // The single deletion precedes the cursor. The batch removes the current
    // and following tracks together and should only switch to the fourth song.
    app.handle(Event::Ui(json!({"cmd":"play","id":ids[1],"queue":ids})))?;
    app.handle(Event::Lyrics(ids[1].clone(), vec![(0, "test".into())]))?;
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let session = Session::fixture(listener.local_addr()?);
    session.remember(&app.cfg.active_server().unwrap().store(root.path()), "demo")?;
    let key = app.begin_saved_resume().unwrap();
    app.handle(Event::Login(key, Ok(session)))?;
    let server = thread::spawn(move || -> Result<()> {
        let single = &["first"][..];
        let batch = &["second", "third"][..];
        for (guids, body) in [
            (single, r#"{"code":100003,"msg":"permission denied"}"#),
            (single, r#"{"code":403}"#),
            (single, r#"{"code":0}"#),
            (batch, r#"{"code":0,"data":{"failCount":1}}"#),
            (batch, r#"{"code":0,"data":{"successCount":1}}"#),
            (
                batch,
                r#"{"code":0,"data":{"successCount":2,"failCount":0}}"#,
            ),
        ] {
            fn_api::tests::expect_post(
                &listener,
                "folder-view/delete",
                json!({"folderPaths":[],"trackGUIDs":guids,"isPermanent":true}),
                body,
            )?;
        }
        Ok(())
    });
    app.handle(Event::Ui(json!({"cmd":"deleteTrack","id":ids[0]})))?;
    app.handle(Event::Ui(
        json!({"cmd":"deleteTracks","scope":"test","ids":ids}),
    ))?;
    for invalid in [
        json!({"cmd":"deleteTracks","scope":"other","ids":ids,"confirmed":true}),
        json!({"cmd":"deleteTracks","scope":"test","ids":[],"confirmed":true}),
        json!({"cmd":"deleteTracks","scope":"test","ids":[ids[1],"missing"],"confirmed":true}),
    ] {
        ensure!(
            app.handle(Event::Ui(invalid)).is_err(),
            "Invalid batch was accepted"
        );
    }
    for (batch, expected_error, remaining) in [
        (false, Some("100003"), 0),
        (false, Some("登录"), 0),
        (false, None, 1),
        (true, Some("刷新曲库"), 1),
        (true, Some("刷新曲库"), 1),
        (true, None, 3),
    ] {
        let delete = || {
            Event::Ui(if batch {
                json!({"cmd":"deleteTracks","scope":"test","ids":[ids[1],ids[2],ids[1]],"confirmed":true})
            } else {
                json!({"cmd":"deleteTrack","id":ids[0],"confirmed":true})
            })
        };
        app.handle(delete())?;
        ensure!(
            app.handle(delete()).is_err(),
            "Duplicate delete was accepted"
        );
        let until = Instant::now() + Duration::from_secs(6);
        'response: loop {
            pump_messages();
            for event in rx.try_iter() {
                let finished = matches!(event, Event::TracksDeleted(..));
                let result = app.handle(event);
                if finished {
                    if let Some(expected) = expected_error {
                        let error = result.unwrap_err().to_string();
                        ensure!(
                            error.contains(expected) && error.contains("已保留本机缓存"),
                            "{error}"
                        );
                    } else {
                        result?;
                    }
                    break 'response;
                }
                result?;
            }
            ensure!(Instant::now() < until, "No response to the mock deletion");
            thread::sleep(Duration::from_millis(10));
        }
        let saved = model::Settings::read(root.path())?;
        let queue = queue::Queue::load(root.path(), "test", &mut HashMap::new()).unwrap();
        ensure!(saved.last == ids[remaining.max(1)] && queue.ids == ids[remaining..]);
        for (index, id) in ids.iter().enumerate() {
            ensure!(paths[index].exists() == (index >= remaining));
            ensure!(saved.history.contains(id) == (index >= remaining));
        }
        if expected_error.is_none() {
            ensure!(app.handle(delete()).is_err());
        }
    }
    server.join().unwrap()?;
    app.shutdown();
    drop(app);
    let cache = cache::Cache::open(&root.path().join("cache"), capacity)?;
    ensure!(ids[..3].iter().all(|id| cache.find(id).is_none()) && cache.find(&ids[3]).is_some());
    Ok(())
}

fn check_mini_volume(app: &mut app::App, strip: HWND, rx: &mpsc::Receiver<Event>) -> Result<()> {
    // The test track is paused and silent. Drive the real strip and host
    // timers, including a second step before the first deadline.
    let step = |delta: i16, app: &mut app::App| -> Result<()> {
        unsafe {
            SendMessageW(strip, WM_MOUSEWHEEL, (delta as u16 as usize) << 16, 0);
        }
        for event in rx.try_iter() {
            app.handle(event)?;
        }
        Ok(())
    };
    ensure!(app.mini.test_frame()?.2.volume.is_none());
    step(120, app)?;
    ensure!(app.mini.test_frame()?.2.volume == Some(5));
    std::thread::sleep(Duration::from_millis(600));
    step(-120, app)?;
    let start = Instant::now();
    loop {
        pump_messages();
        for event in rx.try_iter() {
            app.handle(event)?;
        }
        let preview = app.mini.test_frame()?.2.volume;
        if preview.is_none() {
            ensure!(
                start.elapsed() >= Duration::from_millis(2950),
                "Preview cleared too early"
            );
            return Ok(());
        }
        ensure!(preview == Some(0) && start.elapsed() < Duration::from_secs(4));
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn check_cover(app: &mut app::App, rx: &mpsc::Receiver<Event>) -> Result<()> {
    app.test_cover(include_bytes!("../assets/rmusic.png").to_vec())?;
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        pump_messages();
        for event in rx.try_iter() {
            app.handle(event)?;
        }
        if app.test_thumbnail().is_ok() {
            break;
        }
        ensure!(Instant::now() < until, "SMTC cover was not applied");
        std::thread::sleep(Duration::from_millis(10))
    }
    // MediaPlayer and WebView2 decode the image independently. Wait for
    // the actual image load even when the SMTC thumbnail is ready first.
    let image_ready = r#"(() => {
        const image = document.querySelector('.now img')
        return image.getAttribute('src').startsWith('/cover/') && image.complete && image.naturalWidth === 128
    })()"#;
    while !view_matches(app, image_ready, "WebView2 cover load")? {
        ensure!(
            Instant::now() < until,
            "WebView2 did not receive the binary cover"
        );
        std::thread::sleep(Duration::from_millis(15));
    }
    Ok(())
}

fn check_queue_resume(root: &std::path::Path, h: HWND, rx: &mpsc::Receiver<Event>) -> Result<()> {
    use serde_json::json;
    let cfg = model::Settings::read(root)?;
    let first = cfg.last.clone();
    let mut app = app::App::new(root.into(), h, cfg, true)?;
    let added = root.join("second.wav");
    fs::write(&added, silent_wav(44100, 1)?)?;
    app.handle(Event::Import(vec![added, root.join("settings.json")]))?;
    let until = Instant::now() + Duration::from_secs(5);
    let second = 'scan: loop {
        pump_messages();
        for event in rx.try_iter() {
            if let Event::Scanned(_, tracks, _) = &event {
                ensure!(tracks.len() == 2);
                let other = tracks.iter().find(|t| t.id != first).unwrap().id.clone();
                app.handle(event)?;
                break 'scan other;
            }
        }
        ensure!(Instant::now() < until, "Import timed out");
        std::thread::sleep(Duration::from_millis(10));
    };
    app.handle(Event::Ui(json!({"cmd":"queue","op":"next","id":second})))?;
    app.handle(Event::Ui(json!({"cmd":"seek","id":first,"ms":4200})))?;
    app.shutdown();
    drop(app);
    let cfg = model::Settings::read(root)?;
    ensure!(cfg.position_ms == 4200 && cfg.last == first);
    let mut app = app::App::new(root.into(), h, cfg, true)?;
    ensure!(app.sample_clock() == (0, 0), "Unexpected autoplay");
    app.handle(Event::Action("toggle"))?;
    let until = Instant::now() + Duration::from_secs(4);
    while app.sample_clock().0 < 4300 {
        ensure!(
            Instant::now() < until,
            "Did not resume silent WAV at the checkpoint"
        );
        pump_messages();
        for event in rx.try_iter() {
            app.handle(event)?;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    app.handle(Event::Action("next"))?;
    ensure!(
        app.cfg.last == second && app.cfg.position_ms == 0,
        "Queue did not survive restart"
    );
    app.handle(Event::Ui(json!({"cmd":"queue","op":"clear"})))?;
    ensure!(app.cfg.last.is_empty() && app.sample_clock() == (0, 0));
    app.shutdown();
    Ok(())
}

// Deliver only to this hidden test window. Never change the real desktop state.
fn simulate_session_change(
    app: &mut app::App,
    h: HWND,
    rx: &mpsc::Receiver<Event>,
    change: u32,
) -> Result<()> {
    unsafe {
        SendMessageW(h, WM_WTSSESSION_CHANGE, change as usize, 0);
    }
    let until = Instant::now() + Duration::from_millis(220);
    while Instant::now() < until {
        pump_messages();
        for event in rx.try_iter() {
            app.handle(event)?;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    Ok(())
}
fn check_lock_option(
    app: &mut app::App,
    h: HWND,
    rx: &mpsc::Receiver<Event>,
    root: &std::path::Path,
) -> Result<()> {
    let toggle = |app: &mut app::App| -> Result<()> {
        check_view(
            app,
            r#"document.querySelector('[aria-label="锁屏时自动暂停"]').click(); true"#,
            "Missing pause-on-lock option",
        )?;
        receive_option(app, rx, "pauseOnLock")
    };
    toggle(app)?;
    ensure!(!model::Settings::read(root)?.pause_on_lock);
    let start = app.sample_clock().0;
    app.handle(Event::Action("toggle"))?;
    simulate_session_change(app, h, rx, WTS_SESSION_LOCK)?;
    simulate_session_change(app, h, rx, WTS_SESSION_UNLOCK)?;
    ensure!(
        app.sample_clock().0 > start + 150,
        "Disabled lock setting still paused playback"
    );
    toggle(app)?;
    ensure!(model::Settings::read(root)?.pause_on_lock);
    simulate_session_change(app, h, rx, WTS_SESSION_LOCK)?;
    let paused = app.sample_clock().0;
    simulate_session_change(app, h, rx, WTS_SESSION_UNLOCK)?;
    ensure!(
        app.sample_clock().0.abs_diff(paused) < 40,
        "Unexpected playback after unlock"
    );
    Ok(())
}

fn check_library(
    app: &mut app::App,
    rx: &mpsc::Receiver<Event>,
    root: &std::path::Path,
) -> Result<()> {
    check_view(
        app,
        r#"(() => {
          const rail = document.querySelector('.nav-rail')
          const home = rail.querySelector('[title=首页]')
          const current = rail.querySelector('[aria-current=page]')
          const lens = rail.querySelector('.nav-lens')
          const target = () => Number(lens.style.getPropertyValue('--target-y'))
          home.dispatchEvent(new PointerEvent('pointerover', {bubbles: true, pointerType: 'mouse'}))
          const hovered = target() === home.offsetTop && current.matches('.setting')
          rail.dispatchEvent(new PointerEvent('pointerout', {bubbles: true, pointerType: 'mouse'}))
          return hovered && target() === current.offsetTop && current.matches('[aria-current=page]')
        })()"#,
        "Navigation preview did not return to Settings",
    )?;
    check_view(
        app,
        r#"
      document.querySelector('.source-switch button:nth-child(2)').click()
      Array.from(document.querySelectorAll('nav button[title]')).slice(3).map(b => b.title).join() === '歌曲,专辑,歌手'
    "#,
        "Library navigation mismatch",
    )?;
    receive_option(app, rx, "musicSource")?;
    ensure!(model::Settings::read(root)?.music_source == model::MusicSource::Local);
    check_view(
        app,
        "document.querySelector('.cache-entry').click(); true",
        "Missing playback cache",
    )?;
    check_view(
        app,
        r#"document.querySelector('.heading h1').innerText === '播放缓存' &&
        (document.querySelector('nav [title=最近播放]').click(), true)"#,
        "Cache entry did not open",
    )?;
    check_view(
        app,
        "document.querySelector('.queue-entry').click(); true",
        "Missing queue entry",
    )?;
    check_view(
        app,
        r#"document.querySelector('.heading h1').innerText === '最近播放' &&
        document.querySelector('.queue-title h2').innerText === '播放队列' &&
        document.querySelector('.queue-track b').innerText.includes('静音') &&
        (document.querySelector('[title=关闭队列]').click(), document.querySelector('nav [title=专辑]').click(), true)"#,
        "Recent did not open the queue",
    )?;
    check_view(
        app,
        r#"document.querySelector('.collection-counts').innerText.includes('1 首歌曲') &&
        (document.querySelector('.collection-link').click(), true)"#,
        "Missing local album",
    )?;
    check_view(
        app,
        r#"!!document.querySelector('.track') &&
        (document.querySelector('.profile.album .artist button').click(), true)"#,
        "Album credits unavailable",
    )?;
    check_view(
        app,
        r#"document.querySelector('.profile.artist').innerText.includes('1 张专辑') &&
        (document.querySelector('.tabs button:last-child').click(), true)"#,
        "Incorrect artist summary",
    )?;
    check_view(
        app,
        r#"!!document.querySelector('.collection-link') && !document.querySelector('.track')
        && (document.querySelector('.setting').click(), true)"#,
        "Artist albums did not replace the song list",
    )?;
    check_view(
        app,
        "document.querySelector('.source-switch button:last-child').click(); true",
        "Missing combined source",
    )?;
    receive_option(app, rx, "musicSource")?;
    ensure!(model::Settings::read(root)?.music_source == model::MusicSource::All);
    Ok(())
}

fn check_music_links(app: &app::App, rx: &mpsc::Receiver<Event>) -> Result<()> {
    use serde_json::json;
    check_view(
        app,
        "document.querySelector('.connection').click(); true",
        "Missing active server settings",
    )?;
    check_view(
        app,
        "document.querySelector('.server-list').innerText.includes('管理员')",
        "Verified admin role did not reach Settings",
    )?;
    app.panel
        .as_ref()
        .unwrap()
        .emit("patch", &json!({"deleteAccess":"adminOnly"}));
    check_view(
        app,
        r#"(() => {
            const row = document.querySelector('.server-list .row')
            const button = [...row.querySelectorAll('button')].find(b => b.innerText === '切换账号')
            if (!row.innerText.includes('普通成员') || !button || button.disabled) return false
            button.click()
            return true
        })()"#,
        "Member role or account switch is missing",
    )?;
    // Consume the IPC request here so the test never navigates to an external login page.
    let until = Instant::now() + Duration::from_secs(2);
    loop {
        pump_messages();
        if rx.try_iter().any(|event| matches!(event, Event::Ui(ref data) if data == &json!({"cmd":"connect","id":"demo"}))) {
            break;
        }
        ensure!(
            Instant::now() < until,
            "Switch account did not use the saved FN ID"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    check_view(
        app,
        "document.querySelector('.now .artist button').click(); true",
        "The footer artist is not clickable",
    )?;
    check_view(
        app,
        r#"document.querySelector('.profile-type').innerText.includes('本地音乐') &&
            document.querySelector('.track .song-title').innerText.includes('静音')"#,
        "Local artist did not open the local song list",
    )?;
    check_view(
        app,
        "document.querySelector('nav [title=首页]').click(); true",
        "Home missing",
    )?;
    let track = fn_api::track(
        &json!({
            "guid":"track", "title":"Duet",
            "artists":[{"guid":"a","name":"First"},{"guid":"b","name":"Second"}],
            "album":{"guid":"record","name":"Record"}
        }),
        "test",
    )
    .unwrap();
    app.panel.as_ref().unwrap().emit(
        "sync",
        &json!({
            "settings":app.cfg, "connected":true, "library":[], "queue":[], "history":[track],
            "current":track, "cached":[], "lyrics":[]
        }),
    );
    check_view(
        app,
        "document.querySelectorAll('.hero .artist button')[1].click(); true",
        "Missing duet link",
    )?;
    check_view(
        app,
        r#"document.querySelector('.heading h1').innerText === 'Second' &&
            (document.querySelector('.track .album button').click(), true)"#,
        "Selecting a collaborator did not open their songs",
    )?;
    check_view(
        app,
        r#"document.querySelector('.heading h1').innerText === 'Record' &&
            (document.querySelector('.now .art').click(), true)"#,
        "The song row did not open its album",
    )?;
    check_view(
        app,
        "document.querySelector('.details .artist button').click(); true",
        "Missing details link",
    )?;
    check_view(
        app,
        r#"(() => {
          if (document.querySelector('.details:not([inert])') || document.querySelector('.heading h1').innerText !== 'First') return false
          const title = document.querySelector('.track .song-title')
          for (const [type, detail] of [['click', 1], ['click', 2], ['dblclick', 2]]) {
            title.dispatchEvent(new MouseEvent(type, { detail, bubbles: true }))
          }
          document.querySelector('[title=后退]').click()
          return true
        })()"#,
        "Navigating from details did not reveal the artist list",
    )?;
    check_view(
        app,
        "document.querySelector('.heading h1').innerText === 'Record'",
        "Back lost the album",
    )?;
    let mut commands = vec![];
    let mut serial = None;
    for event in rx.try_iter() {
        if let Event::Ui(v) = event {
            match v["cmd"].as_str() {
                Some("list")
                    if matches!(v["kind"].as_str(), Some("artist" | "album" | "search")) =>
                {
                    serial = v["serial"].as_u64();
                    commands.push(json!([v["kind"], v["q"]]))
                }
                Some("play" | "toggle") => commands.push(v["cmd"].clone()),
                _ => {}
            }
        }
    }
    assert_eq!(
        json!(commands),
        json!([
            ["artist", "b"],
            ["album", "record"],
            ["artist", "a"],
            "toggle",
            ["album", "record"]
        ])
    );
    let mut second = track.clone();
    second.id = "nas:second".into();
    second.title = "Second song".into();
    app.panel.as_ref().unwrap().emit(
        "remote",
        &json!({
            "kind":"album", "serial":serial.unwrap(), "page":1, "items":[track, second], "total":2
        }),
    );
    check_view(
        app,
        r#"(() => {
          const shell = document.querySelector('.shell')
          const visible = selector => document.querySelector(selector).getBoundingClientRect().width > 0
          shell.style.width = '1200px'
          if (!visible('.now .album button')) return false
          shell.style.width = '860px'
          return !visible('.now .album button') && visible('.now .artist button')
            && visible('.track .album button') && document.querySelectorAll('.track .song-title').length === 2
            && document.querySelector('footer').scrollWidth <= shell.clientWidth
        })()"#,
        "Album results or compact footer layout did not render",
    )?;
    check_view(
        app,
        "document.querySelectorAll('.track .more')[1].click(); true",
        "Missing song menu",
    )?;
    check_view(
        app,
        r#"(() => {
            const action = document.querySelector('.track-menu .delete-song')
            return action.disabled && action.innerText.includes('仅管理员') && action.title.includes('切换账号')
        })()"#,
        "A member could attempt to delete a song",
    )?;
    app.panel
        .as_ref()
        .unwrap()
        .emit("patch", &json!({"deleteAccess":"unknownRole"}));
    check_view(
        app,
        "document.querySelector('.track-menu .delete-song').disabled",
        "An unknown role could delete a song",
    )?;
    app.panel
        .as_ref()
        .unwrap()
        .emit("patch", &json!({"deleteAccess":"allowed"}));
    check_view(
        app,
        "document.querySelector('.track-menu .delete-song').click(); true",
        "Delete action missing",
    )?;
    check_view(
        app,
        r#"(() => {
        const dialog = document.querySelector('.dialog')
        if (!dialog.innerText.includes('Second song') || !dialog.innerText.includes('无法撤销')) return false
        dialog.querySelector('.soft').click()
        return true
    })()"#,
        "Wrong delete target or missing irreversible action warning",
    )?;
    check_view(
        app,
        "document.querySelectorAll('.track .more')[1].click(); true",
        "Song menu did not reopen",
    )?;
    check_view(
        app,
        "document.querySelector('.track-menu .delete-song').click(); true",
        "Missing second confirmation",
    )?;
    check_view(
        app,
        "document.querySelector('.shade:not(.modal-leave-active) .danger').click(); true",
        "Delete confirmation missing",
    )?;
    let until = Instant::now() + Duration::from_secs(2);
    let mut requests = vec![];
    loop {
        pump_messages();
        for event in rx.try_iter() {
            if let Event::Ui(value) = event {
                if value["cmd"] == "deleteTrack" {
                    requests.push(value);
                }
            }
        }
        if !requests.is_empty() {
            break;
        }
        ensure!(
            Instant::now() < until,
            "Confirmation did not send delete command"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        requests,
        vec![json!({"cmd":"deleteTrack","id":"nas:second","confirmed":true})]
    );
    check_view(
        app,
        "document.querySelector('.toggle-selection').click(); true",
        "Missing multi-select",
    )?;
    // The checkbox follows the filtered rows, the counter includes hidden selections.
    for (state, count, action) in [
        (
            "false",
            0,
            "document.querySelector('.select-track').click()",
        ),
        ("mixed", 1, "all.click()"),
        ("true", 2, "all.click()"),
        ("false", 0, "filter('Duet')"),
        ("false", 0, "all.click()"),
        ("true", 1, "filter('')"),
        ("mixed", 1, "all.click()"),
        ("true", 2, "filter('Second song')"),
        ("true", 2, "all.click()"),
        ("false", 1, "filter('no matching song')"),
        (
            "false",
            1,
            "if (!all.disabled) return false; filter('Second song')",
        ),
        ("false", 1, "all.click()"),
    ] {
        check_view(
            app,
            &format!(
                r#"(() => {{
          const all = document.querySelector('.select-all[role=checkbox]')
          const filter = value => {{
            const input = document.querySelector('.options input')
            input.value = value
            input.dispatchEvent(new Event('input', {{ bubbles: true }}))
          }}
          if (all.getAttribute('aria-checked') !== '{state}' ||
              !document.querySelector('.selection-tools').innerText.includes('已选 {count} 首') ||
              document.querySelector('.delete-selected').disabled !== ({count} === 0)) return false
          {action}
          return true
        }})()"#
            ),
            &format!("Expected {state} and {count} selected before {action}"),
        )?;
    }
    let panel = app.panel.as_ref().unwrap();
    panel.emit("patch", &json!({"deleteAccess":"adminOnly"}));
    check_view(
        app,
        r#"(() => {
          const button = document.querySelector('.delete-selected')
          const bar = button.closest('.options')
          return button.disabled && button.innerText.includes('仅管理员') && bar.scrollWidth <= bar.clientWidth
            && document.querySelectorAll('.select-track').length === 1
        })()"#,
        "Batch delete allowed a member or overflowed the compact toolbar",
    )?;
    panel.emit("patch", &json!({"deleteAccess":"allowed"}));
    for action in [".soft", ".danger"] {
        check_view(
            app,
            "document.querySelector('.delete-selected').click(); true",
            "Batch action missing",
        )?;
        check_view(
            app,
            &format!(
                r#"(() => {{
              const dialog = document.querySelector('.shade:not(.modal-leave-active) .dialog')
              const items = dialog.querySelectorAll('.delete-preview li')
              if (items.length !== 2 || !items[0].innerText.includes('Duet') ||
                !items[1].innerText.includes('Second song') || !dialog.innerText.includes('demo') ||
                !dialog.innerText.includes('无法撤销') || !dialog.querySelector('h2').innerText.includes('2')) return false
              dialog.querySelector('.actions {action}').click()
              return true
            }})()"#
            ),
            "Batch preview lost the account, warning, or a filtered-out song",
        )?;
        let until = Instant::now() + Duration::from_secs(2);
        loop {
            pump_messages();
            for event in rx.try_iter() {
                if let Event::Ui(value) = event {
                    if value["cmd"] == "deleteTracks" {
                        requests.push(value);
                    }
                }
            }
            if action == ".soft" || requests.len() > 1 {
                break;
            }
            ensure!(
                Instant::now() < until,
                "No batch command after confirmation"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        if action == ".soft" {
            ensure!(requests.len() == 1, "Cancel submitted a deletion");
        }
    }
    ensure!(
        requests[1..]
            == [
                json!({"cmd":"deleteTracks","scope":"test","ids":[track.id, second.id],"confirmed":true})
            ]
    );
    panel.emit("tracksDeleted", &json!([track.id, second.id]));
    check_view(
        app,
        "!document.querySelector('.selection-tools') && !document.querySelector('.track .song-title')",
        "Successful batch did not clear selection and remove the deleted rows",
    )?;
    check_selection_pages(app, rx)
}

fn check_selection_pages(app: &app::App, rx: &mpsc::Receiver<Event>) -> Result<()> {
    use serde_json::json;
    let panel = app.panel.as_ref().unwrap();
    let serial = |page: u64| -> Result<u64> {
        let until = Instant::now() + Duration::from_secs(2);
        loop {
            pump_messages();
            for event in rx.try_iter() {
                if let Event::Ui(v) = event {
                    if v["cmd"] == "list" && v["kind"] == "album" && v["page"] == page {
                        return Ok(v["serial"].as_u64().unwrap());
                    }
                }
            }
            ensure!(
                Instant::now() < until,
                "Missing album request for page {page}"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    // Reuse the album refresh after deletion. Only 101 of 102 tracks match the filter.
    let song = |i: usize| {
        json!({
            "id":format!("nas:{i}"), "scope":"test", "guid":i.to_string(),
            "title":if i == 101 { "Other".to_owned() } else { format!("Second song {i}") },
            "artist":if i.is_multiple_of(2) { "Even" } else { "Odd" }, "album":"Record"
        })
    };
    let first = (0..100).map(song).collect::<Vec<_>>();
    panel.emit(
        "remote",
        &json!({"kind":"album","serial":serial(1)?,"page":1,"items":first,"total":102}),
    );
    check_view(
        app,
        "document.querySelector('.toggle-selection').click(); true",
        "Missing paged selection",
    )?;
    check_view(
        app,
        "document.querySelector('.select-track').click(); document.querySelector('.select-all').click(); true",
        "Select all could not start",
    )?;
    panel.emit(
        "remoteError",
        &json!({"serial":serial(2)?,"message":"test"}),
    );
    check_view(
        app,
        r#"(() => {
        const all = document.querySelector('.select-all')
        if (all.getAttribute('aria-checked') !== 'mixed' || document.querySelectorAll('.track.chosen').length !== 1) return false
        all.click()
        return true
    })()"#,
        "Failed page changed the original selection",
    )?;
    let retry = serial(2)?;
    check_view(
        app,
        r#"(() => {
            if (!document.querySelector('.delete-selected').disabled) return false
            const input = document.querySelector('.options input')
            input.value = 'Second'
            input.dispatchEvent(new Event('input', { bubbles: true }))
            return true
        })()"#,
        "Batch actions should wait for the full selection",
    )?;
    check_view(
        app,
        r#"(() => {
            const all = document.querySelector('.select-all')
            if (all.querySelector('.spin') || !document.querySelector('.selection-tools').innerText.includes('已选 1 首')) return false
            all.click()
            return true
        })()"#,
        "Changing the filter did not cancel the pending selection",
    )?;
    panel.emit(
        "remote",
        &json!({"kind":"album","serial":retry,"page":2,"items":[song(100),song(101)],"total":102}),
    );
    check_view(
        app,
        r#"document.querySelector('.select-all').getAttribute('aria-checked') === 'true' &&
        document.querySelector('.selection-tools').innerText.includes('已选 101 首')"#,
        "Select all missed a page or selected an unmatched song",
    )?;
    check_range_selection(app, rx)
}

fn check_range_selection(app: &app::App, rx: &mpsc::Receiver<Event>) -> Result<()> {
    check_view(
        app,
        "document.querySelector('.select-all').click(); true",
        "Could not clear selection",
    )?;
    // Song numbers identify tracks across filtering and sorting. Each step checks
    // the previous click after React has rendered, before sending another click.
    for (chosen, action) in [
        ("", "click(7, '.song-title')"),
        ("7", "click(1, '.art')"),
        ("1,7", "click(4, null, true)"),
        ("1,2,3,4,7", "click(2, '.select-track', true)"),
        ("1,2,7", "click(0, '.artist button', true)"),
        ("0,1,7", "click(1, '.album button')"),
        ("0,7", "click(0, '.select-track', true)"),
        ("7", "click(7)"),
        ("", "filter('Even')"),
        ("", "click(1)"),
        ("2", "click(3, '.song-title', true)"),
        ("2,4,6", "filter('Second')"),
        ("2,4,6", "sort.click(); sort.click()"),
        ("6,4,2", "click(1, '.select-track')"),
        ("99,6,4,2", "click(4, '.tag', true)"),
        (
            "99,98,97,96,6,4,2",
            "rows[0].dispatchEvent(new MouseEvent('dblclick', { bubbles: true }))",
        ),
    ] {
        check_view(
            app,
            &format!(
                r#"(() => {{
            const rows = [...document.querySelectorAll('.track.picking')]
            const sort = document.querySelector('.captions .sort')
            const picked = rows.filter(row => row.classList.contains('chosen'))
              .map(row => row.querySelector('.song-title').title.split(' ').pop())
            if (picked.join(',') !== '{chosen}') return false
            const click = (i, part, shiftKey = false) => {{
              const target = part ? rows[i].querySelector(part) : rows[i]
              target.dispatchEvent(new MouseEvent('click', {{ bubbles: true, shiftKey }}))
            }}
            const filter = value => {{
              const input = document.querySelector('.options input')
              input.value = value
              input.dispatchEvent(new Event('input', {{ bubbles: true }}))
            }}
            {action}
            return true
        }})()"#
            ),
            &format!("Expected rows [{chosen}] before {action}"),
        )?;
    }
    pump_messages();
    for event in rx.try_iter() {
        if let Event::Ui(v) = event {
            ensure!(
                !matches!(v["cmd"].as_str(), Some("play" | "toggle" | "like" | "list")),
                "Selection triggered an unrelated song action"
            );
        }
    }
    Ok(())
}

fn check_restart(root: &std::path::Path, h: HWND, rx: &mpsc::Receiver<Event>) -> Result<()> {
    let cfg = model::Settings::read(root)?;
    ensure!(cfg.resume_id() == Some("demo"));
    {
        let mut direct = app::App::new(root.to_owned(), h, cfg.clone(), true)?;
        direct.boot(false)?;
        let key = direct.begin_saved_resume().unwrap();
        let mut s = Session::fixture(([127, 0, 0, 1], 0).into());
        s.user = "direct".into();
        direct.handle(Event::Login(key, Ok(s)))?;
        ensure!(direct.cfg.username == "direct" && direct.panel.is_none());
        direct.shutdown();
    }
    let mut app = app::App::new(root.to_owned(), h, cfg, true)?;
    app.boot(false)?;
    let start = |app: &mut app::App| -> Result<uuid::Uuid> {
        let mut attempt = None;
        app.restore_with(|root, id| {
            let login = login::tests::check_hidden_restore(root, id, rx)?;
            attempt = Some(login.key);
            Ok(login)
        });
        attempt.ok_or_else(|| anyhow::anyhow!("WebView2 failed to restore the saved test profile"))
    };
    let key = start(&mut app)?;
    app.handle(Event::Login(
        key,
        Err(anyhow::anyhow!("expired test session")),
    ))?;
    ensure!(app.cfg.username == "test" && app.panel.is_none());
    let key = start(&mut app)?;
    let mut session = Session::fixture(([127, 0, 0, 1], 0).into());
    session.user = "other".into();
    session.scope = "wrong account".into();
    app.handle(Event::Login(key, Ok(session)))?;
    ensure!(app.cfg.scope == "test" && app.cfg.username == "test");

    let key = start(&mut app)?;
    app.handle(Event::Action("mini"))?;
    let mut session = Session::fixture(([127, 0, 0, 1], 0).into());
    session.user = "restored".into();
    app.handle(Event::Login(key, Ok(session)))?;
    ensure!(app.cfg.username == "restored" && app.panel.is_none());
    app.shutdown();
    drop(app);
    let mut app = app::App::new(root.to_owned(), h, model::Settings::read(root)?, true)?;
    let outstanding = app.begin_saved_resume().unwrap();
    app.handle(Event::Ui(serde_json::json!({"cmd":"disconnect"})))?;
    let late = Session::fixture(([127, 0, 0, 1], 0).into());
    app.handle(Event::Login(outstanding, Ok(late)))?;
    ensure!(app.cfg.username == "restored" && !app.cfg.auto_connect);
    ensure!(model::Settings::read(root)?.resume_id().is_none());
    ensure!(!session_store::exists(
        &app.cfg.active_server().unwrap().store(root)
    ));
    ensure!(app.begin_saved_resume().is_none());
    app.restore_with(|_, _| panic!("Explicit disconnect was ignored"));
    app.shutdown();
    Ok(())
}

fn check_options_and_lyrics(app: &mut app::App, rx: &mpsc::Receiver<Event>) -> Result<()> {
    check_view(
        app,
        r#"
        (() => {
          const cover = document.querySelector('.now img')
          if (cover.naturalWidth !== 96) return false
          cover.src = 'data:image/webp;base64,AA=='
          cover.dispatchEvent(new Event('error'))
          return cover.getAttribute('src') === '/cover-fallback.svg'
        })()
    "#,
        "Missing or broken artwork must use the music icon",
    )?;
    check_view(
        app,
        "document.querySelector('.setting').click(); true",
        "Settings not found",
    )?;
    check_view(
        app,
        r#"
        (() => {
          const slider = document.querySelector('[aria-label="不透明度"]')
          slider.value = '73'
          return slider.dispatchEvent(new Event('input', { bubbles: true }))
        })()
    "#,
        "Opacity input did not run",
    )?;
    // Interleave a time event and a full, stale snapshot with the drag.
    app.handle(Event::Ui(serde_json::json!({"cmd":"ready"})))?;
    check_view(
        app,
        r#"
        (() => {
          const slider = document.querySelector('[aria-label="不透明度"]')
          return slider.value === '73' && document.querySelector('.opacity-value').innerText === '73%'
            && slider.dispatchEvent(new Event('change', { bubbles: true }))
        })()
    "#,
        "Opacity reset during playback",
    )?;
    receive_option(app, rx, "opacity")?;
    ensure!(app.cfg.opacity == 73);
    check_view(
        app,
        r#"(() => {
        const input = document.querySelector('.seek input')
        input.value = 7200
        input.dispatchEvent(new Event('input', { bubbles: true }))
        window.receive('time', {ms: 900, duration: 12000})
        return true
    })()"#,
        "Seek draft missing",
    )?;
    check_view(
        app,
        r#"(() => {
        const input = document.querySelector('.seek input')
        const ok = input.value === '7200' && document.querySelector('.seek span').textContent === '0:07' &&
          input.style.getPropertyValue('--v') === '60%'
        input.dispatchEvent(new PointerEvent('pointercancel', { bubbles: true }))
        return ok
    })()"#,
        "Clock update overwrote a pending seek",
    )?;
    app.handle(Event::Lyrics(
        app.cfg.last.clone(),
        model::parse_lrc("[00:00][00:06]sample\n[00:06]第二行"),
    ))?;
    check_view(
        app,
        r#"
        document.querySelector('.detail-toggle').click()
        window.receive('time', { lyricIndex: 1, lyricProgress: 375 })
        true
    "#,
        "Details did not open",
    )?;
    check_view(
        app,
        r#"
        (() => {
          const lines = document.querySelectorAll('.lyric')
          const live = document.querySelectorAll('.lyric.live')
          const style = getComputedStyle(live[0].querySelector('span'))
          return document.querySelector('.detail-toggle').ariaExpanded === 'true'
            && live.length === 1 && live[0] === lines[1] && style.backgroundClip === 'text'
            && live[0].querySelectorAll('span').length === 2
            && style.backgroundImage.includes('37.5%') && style.backgroundImage.includes('179, 154, 255')
        })()
    "#,
        "Repeated line or gradient did not follow the playback clock",
    )?;
    check_view(
        app,
        "window.dispatchEvent(new KeyboardEvent('keydown',{key:'k',ctrlKey:true})); true",
        "Search shortcut failed",
    )?;
    check_view(
        app,
        r#"document.querySelector('.detail-toggle').ariaExpanded === 'false' &&
        document.activeElement === document.querySelector('[aria-label="搜索音乐"]')"#,
        "Search shortcut did not close details and focus the input",
    )?;
    check_view(
        app,
        r#"
        document.querySelector('[aria-label="歌词随播放进度着色"]').click()
        true
    "#,
        "Lyric option not found",
    )?;
    receive_option(app, rx, "lyricProgress")?;
    ensure!(!app.cfg.lyric_progress);
    check_view(
        app,
        r#"
        document.querySelector('[aria-label="歌词随播放进度着色"]').getAttribute('aria-checked') === 'false'
          && document.querySelector('[aria-label="不透明度"]').value === '73'
    "#,
        "Synced settings not reflected in the UI",
    )
}

fn check_theme_color(app: &mut app::App, rx: &mpsc::Receiver<Event>) -> Result<()> {
    check_view(
        app,
        "document.querySelector('.color-entry').click(); true",
        "Missing color picker entry",
    )?;
    check_view(
        app,
        "document.querySelector('.color-presets [title=青碧]').click(); true",
        "Missing teal preset",
    )?;
    // Sync other settings while a preview is active.
    app.handle(Event::Ui(serde_json::json!({"cmd":"ready"})))?;
    ensure!(app.cfg.theme_color == model::ThemeColor::default());
    check_view(
        app,
        r#"document.querySelector('.hex-field input').value === '#08B6AB' &&
           getComputedStyle(document.querySelector('.shell')).getPropertyValue('--theme-color') === '#08B6AB' &&
           (document.querySelector('.theme-picker .primary').click(), true)"#,
        "Color preview lost during sync",
    )?;
    receive_option(app, rx, "themeColor")?;
    ensure!(app.cfg.theme_color == model::ThemeColor([8, 182, 171]));
    ensure!(app
        .handle(Event::Ui(
            serde_json::json!({"cmd":"options","themeColor":"not a color"})
        ))
        .is_err());
    ensure!(app.cfg.theme_color == model::ThemeColor([8, 182, 171]));
    Ok(())
}

fn receive_option(app: &mut app::App, rx: &mpsc::Receiver<Event>, key: &str) -> Result<()> {
    let until = Instant::now() + Duration::from_secs(3);
    while Instant::now() < until {
        pump_messages();
        while let Ok(event) = rx.try_recv() {
            let received =
                matches!(&event, Event::Ui(v) if v["cmd"] == "options" && v.get(key).is_some());
            app.handle(event)?;
            if received {
                return Ok(());
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    anyhow::bail!("Missing option event {key}")
}
fn pump_messages() {
    let mut msg = MSG::default();
    unsafe {
        while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
fn check_view(app: &app::App, script: &str, failure: &str) -> Result<()> {
    ensure!(view_matches(app, script, failure)?, "{failure}");
    Ok(())
}
fn view_matches(app: &app::App, script: &str, failure: &str) -> Result<bool> {
    let (tx, observed) = mpsc::channel();
    app.panel
        .as_ref()
        .unwrap()
        .view
        .evaluate_script_with_callback(script, move |value| {
            let _ = tx.send(value);
        })?;
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        pump_messages();
        if let Ok(value) = observed.try_recv() {
            return Ok(value == "true");
        }
        ensure!(
            Instant::now() < until,
            "Timeout while checking UI: {failure}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}
