//! Sign-in lives in the isolated music WebView. Only Rust receives the two music
//! cookies, and the server still has to confirm the account before we connect.
use crate::{fn_api, panel::Panel, post, Event};
use anyhow::{anyhow, ensure, Result};
use std::{
    cell::Cell,
    path::Path,
    rc::Rc,
    time::{Duration, Instant},
};
use url::Url;
use uuid::Uuid;
use webview2_com::{
    take_pwstr, GetCookiesCompletedHandler,
    Microsoft::Web::WebView2::Win32::{
        ICoreWebView2, ICoreWebView2CookieList, ICoreWebView2WebResourceResponseReceivedEventArgs,
        ICoreWebView2_2,
    },
    WebResourceResponseReceivedEventHandler,
};
use windows::core::{w, Interface, HSTRING, PWSTR};
use wry::WebViewExtWindows;

pub struct Credentials {
    origin: String,
    token: String,
    relay: bool,
}

impl Credentials {
    pub fn verify(self, id: &str) -> Result<fn_api::Session> {
        fn_api::Session::connect(self.origin, &self.token, self.relay, id)
    }

    fn from_pairs<'a>(
        origin: String,
        cookies: impl Iterator<Item = (&'a str, &'a str)>,
    ) -> Option<Self> {
        let mut token = None;
        let mut relay = false;
        for (name, value) in cookies {
            match name {
                "music-token" if !value.is_empty() && token.is_none() => token = Some(value),
                "mode" if value == "relay" => relay = true,
                _ => {}
            }
        }
        Some(Self {
            origin,
            token: token?.into(),
            relay,
        })
    }

    fn from_list(
        origin: String,
        list: &ICoreWebView2CookieList,
    ) -> windows::core::Result<Option<Self>> {
        // Read just name/value. An unavailable optional attribute (e.g. expiry)
        // must not cause a valid session cookie to be discarded.
        let mut pairs = Vec::new();
        unsafe {
            let mut count = 0;
            list.Count(&mut count)?;
            for i in 0..count {
                let cookie = list.GetValueAtIndex(i)?;
                let mut field = PWSTR::null();
                cookie.Name(&mut field)?;
                let name = take_pwstr(field);
                if matches!(name.as_str(), "music-token" | "mode") {
                    cookie.Value(&mut field)?;
                    pairs.push((name, take_pwstr(field)));
                }
            }
        }
        Ok(Self::from_pairs(
            origin,
            pairs.iter().map(|(k, v)| (k.as_str(), v.as_str())),
        ))
    }
}

fn library_origin(page: &str, request: &str) -> Option<String> {
    let origin = fn_api::music_origin(page)?;
    let url = Url::parse(request).ok()?;
    (fn_api::valid_host(&url)
        && url.origin().ascii_serialization() == origin
        && matches!(
            url.path(),
            "/music/api/v1/user/me"
                | "/music/api/v1/playlist/list"
                | "/music/api/v1/shared-library/list"
                | "/music/api/v1/track/list"
                | "/music/api/v1/play-history/list"
                | "/music/api/v1/favorite-track/list"
        ))
    .then_some(origin)
}

fn on_response(
    key: Uuid,
    reading: &Rc<Cell<bool>>,
    view: ICoreWebView2,
    event: ICoreWebView2WebResourceResponseReceivedEventArgs,
) -> windows::core::Result<()> {
    unsafe {
        let request = event.Request()?;
        let mut field = PWSTR::null();
        request.Uri(&mut field)?;
        let uri = take_pwstr(field);
        if !uri.contains("/music/api/v1/") {
            return Ok(());
        }
        view.Source(&mut field)?;
        let Some(origin) = library_origin(&take_pwstr(field), &uri) else {
            return Ok(());
        };
        let mut status = 0;
        event.Response()?.StatusCode(&mut status)?;
        request.Method(&mut field)?;
        if take_pwstr(field) != "GET" || status != 200 {
            return Ok(());
        }
        // Only use the cookies committed to a same-origin library read.
        // No sign-in forms, response bodies or other headers are inspected.
        let mut value = PWSTR::null();
        if request
            .Headers()
            .and_then(|h| h.GetHeader(w!("Cookie"), &mut value))
            .is_ok()
        {
            let header = take_pwstr(value);
            let pairs = header.split(';').filter_map(|s| s.trim().split_once('='));
            if let Some(c) = Credentials::from_pairs(origin.clone(), pairs) {
                post(Event::LoginReady(key, c));
                return Ok(());
            }
        }
        query_cookies(&view.cast()?, key, origin, reading)
    }
}

// Query asynchronously. A nested message loop here would block subsequent WebView2 callbacks.
fn query_cookies(
    browser: &ICoreWebView2_2,
    key: Uuid,
    origin: String,
    reading: &Rc<Cell<bool>>,
) -> windows::core::Result<()> {
    if reading.get() {
        return Ok(());
    }
    let url = HSTRING::from(format!("{origin}/music/api/v1/user/me"));
    let pending = reading.clone();
    let complete = GetCookiesCompletedHandler::create(Box::new(move |status, list| {
        pending.set(false);
        if let (Ok(()), Some(list)) = (status, list) {
            if let Some(c) = Credentials::from_list(origin, &list)? {
                post(Event::LoginReady(key, c));
            }
        }
        Ok(())
    }));
    unsafe {
        browser.CookieManager()?.GetCookies(&url, &complete)?;
    }
    reading.set(true);
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LoginMode {
    Restore,
    SignIn,
    SwitchAccount,
}

pub struct Login {
    pub panel: Panel,
    pub id: String,
    pub key: Uuid,
    browser: ICoreWebView2_2,
    listener: Option<i64>,
    reading: Rc<Cell<bool>>,
    restore_started: Option<Instant>,
    auth_page_since: Option<Instant>,
    waiting_since: Option<Instant>,
    checking_since: Option<Instant>,
}

impl Login {
    pub fn open(root: &Path, id: String, mode: LoginMode) -> Result<Self> {
        let url = fn_api::login_url(&id)?;
        let panel = Panel::login(root, &id, mode == LoginMode::SwitchAccount)?;
        Self::start(panel, id, &url, mode == LoginMode::Restore)
    }

    fn start(panel: Panel, id: String, url: &str, restore: bool) -> Result<Self> {
        let mut login = Self::attach(panel, id)?;
        login.panel.view.load_url(url)?;
        if restore {
            login.restore_started = Some(Instant::now());
        } else {
            login.panel.show();
        }
        Ok(login)
    }

    pub fn restoring(&self) -> bool {
        self.restore_started.is_some()
    }

    pub fn show(&mut self) {
        self.restore_started = None;
        self.panel.show();
    }

    fn attach(panel: Panel, id: String) -> Result<Self> {
        let browser = panel.view.webview().cast::<ICoreWebView2_2>()?;
        let key = Uuid::new_v4();
        let mut listener = 0;
        let reading = Rc::<Cell<bool>>::default();
        let probe = reading.clone();
        unsafe {
            browser.add_WebResourceResponseReceived(
                &WebResourceResponseReceivedEventHandler::create(Box::new(move |view, event| {
                    if let (Some(view), Some(event)) = (view, event) {
                        // Keep the periodic check available if a response cannot be inspected.
                        let _ = on_response(key, &probe, view, event);
                    }
                    Ok(())
                })),
                &mut listener,
            )?;
        }
        Ok(Self {
            panel,
            id,
            key,
            browser,
            listener: Some(listener),
            reading,
            restore_started: None,
            auth_page_since: None,
            waiting_since: None,
            checking_since: None,
        })
    }

    fn stop_listening(&mut self) {
        if let Some(listener) = self.listener.take() {
            unsafe {
                let _ = self.browser.remove_WebResourceResponseReceived(listener);
            }
        }
    }

    pub fn checking(&self) -> bool {
        self.checking_since.is_some()
    }

    pub fn begin_check(&mut self, credentials: &Credentials) -> bool {
        if self.checking()
            || self
                .panel
                .view
                .url()
                .ok()
                .and_then(|u| fn_api::music_origin(&u))
                .as_ref()
                != Some(&credentials.origin)
        {
            return false;
        }
        self.stop_listening();
        self.checking_since = Some(Instant::now());
        self.panel.set_title(crate::i18n::tr(
            "飞牛音乐 · 已收到登录信息，正在验证账号…",
            "fnOS Music · Verifying account…",
        ));
        true
    }

    pub fn poll(&mut self) -> Result<()> {
        if let Some(since) = self.checking_since {
            ensure!(
                since.elapsed() < Duration::from_secs(20),
                crate::i18n::tr(
                    "飞牛音乐账号验证超时，请检查远程连接后重试",
                    "fnOS Music verification timed out. Check the connection and try again."
                )
            );
            return Ok(());
        }
        // Silent startup must also finish when FN Connect stays on a redirect,
        // a network error page or a screen that needs user interaction.
        if let Some(started) = self.restore_started {
            ensure!(
                started.elapsed() < Duration::from_secs(20),
                crate::i18n::tr(
                    "自动连接飞牛超时，请检查网络或手动连接",
                    "Reconnecting to fnOS timed out. Check your network or connect manually."
                )
            );
        }
        let page = self.panel.view.url()?;
        let Some(origin) = fn_api::music_origin(&page) else {
            self.auth_page_since = None;
            self.waiting_since = None;
            return Ok(());
        };
        // Give the user unlimited time on the actual sign-in / authorization pages.
        let url = Url::parse(&page)?;
        let section = url.path().split('/').nth(2).unwrap_or("");
        if matches!(section, "login" | "client-login" | "oauth" | "init") {
            if self.restoring() {
                // Time spent resolving an external route isn't time spent on a sign-in page.
                let started = self.auth_page_since.get_or_insert_with(Instant::now);
                ensure!(
                    started.elapsed() < Duration::from_secs(6),
                    crate::i18n::tr(
                        "飞牛需要重新授权，请点击连接飞牛 ID",
                        "Sign in to fnOS again to renew authorization."
                    )
                );
            }
            self.waiting_since = None;
            return Ok(());
        }
        self.auth_page_since = None;
        let since = self.waiting_since.get_or_insert_with(Instant::now);
        ensure!(
            since.elapsed() < Duration::from_secs(30),
            crate::i18n::tr(
                "飞牛音乐已打开，但未检测到登录会话，请重新连接飞牛 ID",
                "No session detected. Connect to fnOS again."
            )
        );
        query_cookies(&self.browser, self.key, origin, &self.reading).map_err(|_| {
            anyhow!(crate::i18n::tr(
                "无法确认飞牛音乐登录状态，请重新连接",
                "Cannot verify sign-in. Reconnect to fnOS."
            ))
        })
    }
}

impl Drop for Login {
    fn drop(&mut self) {
        self.stop_listening();
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn only_accept_same_origin_music_reads() {
        let page = "https://demo.fnos.net/music/";
        assert!(
            library_origin(page, "https://demo.fnos.net/music/api/v1/track/list?page=1").is_some()
        );
        for uri in [
            "https://other.fnos.net/music/api/v1/user/me",
            "https://demo.fnos.net.evil.test/music/api/v1/user/me",
            "http://demo.fnos.net/music/api/v1/user/me",
            "https://demo.fnos.net/music/api/v1/user/password-login",
            "https://demo.fnos.net/music/api/v1/user/me/other",
        ] {
            assert!(library_origin(page, uri).is_none());
        }
    }

    #[test]
    fn music_session_is_required_and_preserves_encoding() {
        let read = |s: &str| {
            Credentials::from_pairs(
                "https://demo.fnos.net".into(),
                s.split(';').filter_map(|s| s.trim().split_once('=')),
            )
        };
        assert!(read("mode=relay; other=hello; music-token=").is_none());
        let c = read("mode=relay; music-token=sample%2Bvalue==; other=ignored").unwrap();
        assert_eq!(c.token, "sample%2Bvalue==");
        assert!(c.relay);
        assert!(!read("music-token=sample").unwrap().relay);
    }

    fn receive(rx: &std::sync::mpsc::Receiver<Event>, attempt: Uuid) -> Result<Credentials> {
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        let until = Instant::now() + Duration::from_secs(6);
        while Instant::now() < until {
            let mut msg = MSG::default();
            unsafe {
                while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            while let Ok(e) = rx.try_recv() {
                if let Event::LoginReady(key, c) = e {
                    ensure!(key == attempt && c.token == "sample%2Bvalue" && c.relay);
                    return Ok(c);
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        anyhow::bail!("No sign-in event in hidden fixture")
    }
    pub fn check_switch_profile(root: &Path) -> Result<()> {
        use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_13;
        // Check the actual sign-in WebView without loading a URL or showing a window.
        for switching in [false, true] {
            let panel = Panel::login(root, "demo", switching)?;
            ensure!(!panel.visible());
            let browser = panel.view.webview().cast::<ICoreWebView2_13>()?;
            let mut private = windows::core::BOOL::default();
            unsafe { browser.Profile()?.IsInPrivateModeEnabled(&mut private)? };
            ensure!(private.as_bool() == switching, "Wrong fnOS sign-in profile");
        }
        Ok(())
    }

    pub fn check_hidden_restore(
        root: &Path,
        id: String,
        rx: &std::sync::mpsc::Receiver<Event>,
    ) -> Result<Login> {
        ensure!(id == "demo");
        let mut login = Login::start(
            Panel::login_fixture(root)?,
            id,
            "https://rmusictest.fnos.net/music/",
            true,
        )?;
        ensure!(login.restoring() && !login.panel.visible());
        let web = receive(rx, login.key)?;
        login.restore_started = Some(Instant::now() - Duration::from_secs(21));
        ensure!(login.poll().is_err(), "Background restore did not time out");
        login.restore_started = Some(Instant::now());
        ensure!(login.begin_check(&web));
        Ok(login)
    }
    pub fn check_hidden_login(root: &Path, rx: &std::sync::mpsc::Receiver<Event>) -> Result<Login> {
        let mut login = Login::attach(Panel::login_fixture(root)?, "demo".into())?;
        login
            .panel
            .view
            .load_url("https://rmusictest.fnos.net/music/login")?;
        ensure!(!login.panel.visible());
        let web = receive(rx, login.key)?;
        eprintln!("Music request observed");
        login.poll()?;
        let poll = receive(rx, login.key)?;
        login.waiting_since = Some(Instant::now() - Duration::from_secs(31));
        ensure!(login.poll().is_err());
        ensure!(login.begin_check(&web));
        ensure!(!login.begin_check(&poll));
        let started = login
            .checking_since
            .replace(Instant::now() - Duration::from_secs(21));
        ensure!(login.poll().is_err());
        login.checking_since = started;
        Ok(login)
    }
}
