//! The local app and the remote sign-in page never share an IPC bridge or profile.
use crate::{
    artwork::SharedPictures,
    fn_api, mini,
    model::{hash, WindowState},
    post, Event,
};
use anyhow::Result;
use raw_window_handle::{
    HandleError, HasWindowHandle, RawWindowHandle, Win32WindowHandle, WindowHandle,
};
use std::{borrow::Cow, num::NonZeroIsize, path::Path, ptr::null_mut};
use windows_sys::Win32::{Foundation::*, UI::WindowsAndMessaging::*};
use wry::{
    dpi::{PhysicalPosition, PhysicalSize},
    http::{header::CONTENT_TYPE, Response},
    NewWindowResponse, Rect, WebContext, WebView, WebViewBuilder,
};

struct Handle(HWND);
impl HasWindowHandle for Handle {
    fn window_handle(&self) -> std::result::Result<WindowHandle<'_>, HandleError> {
        let h = Win32WindowHandle::new(
            NonZeroIsize::new(self.0 as isize).ok_or(HandleError::Unavailable)?,
        );
        Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::Win32(h)) })
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.0);
        }
    }
}
pub struct Panel {
    pub view: WebView,
    _context: WebContext,
    h: Handle,
}
fn bounds(h: HWND) -> Rect {
    let mut r = RECT::default();
    unsafe {
        GetClientRect(h, &mut r);
    }
    Rect {
        position: PhysicalPosition::new(0, 0).into(),
        size: PhysicalSize::new(r.right.max(1) as u32, r.bottom.max(1) as u32).into(),
    }
}
pub const COAST: &[u8] = include_bytes!("../assets/coast.png");
fn asset(path: &str) -> Response<Cow<'static, [u8]>> {
    let (mime, bytes): (&str, &'static [u8]) = match path {
        "/" | "/index.html" => (
            "text/html; charset=utf-8",
            include_bytes!("../ui/index.html"),
        ),
        "/app.js" => (
            "text/javascript; charset=utf-8",
            include_bytes!("../dist/app.js"),
        ),
        "/app.css" => ("text/css; charset=utf-8", include_bytes!("../ui/app.css")),
        "/coast.png" => ("image/png", COAST),
        "/cover-fallback.svg" => (
            "image/svg+xml",
            include_bytes!("../assets/cover-fallback.svg"),
        ),
        "/rmusic.png" => ("image/png", include_bytes!("../assets/rmusic.png")),
        _ => {
            return Response::builder()
                .status(404)
                .body(Cow::Borrowed(&[][..]))
                .unwrap()
        }
    };
    Response::builder().header(CONTENT_TYPE,mime).header("Cache-Control","no-store")
        .header("Content-Security-Policy","default-src 'none'; script-src 'self'; img-src 'self' data:; style-src 'self' 'unsafe-inline'; base-uri 'none'; frame-src 'none'; form-action 'none'")
        .body(Cow::Borrowed(bytes)).unwrap()
}
impl Panel {
    pub fn app(
        root: &Path,
        hidden: bool,
        state: Option<WindowState>,
        pictures: SharedPictures,
        light: bool,
    ) -> Result<Self> {
        let h = Handle(mini::window("RMusic", 2, 1210, 815)?);
        mini::title_theme(h.0, light);
        let mut maximized = false;
        if let Some(s) = state.filter(|s| s.right > s.left && s.bottom > s.top) {
            // Let Windows map workspace coordinates back to the available displays
            // before sizing the child WebView. Never restore a minimized window.
            let placement = WINDOWPLACEMENT {
                length: size_of::<WINDOWPLACEMENT>() as u32,
                showCmd: SW_HIDE as u32,
                ptMinPosition: POINT { x: -1, y: -1 },
                ptMaxPosition: POINT { x: -1, y: -1 },
                rcNormalPosition: RECT {
                    left: s.left,
                    top: s.top,
                    right: s.right,
                    bottom: s.bottom,
                },
                ..Default::default()
            };
            maximized = unsafe { SetWindowPlacement(h.0, &placement) != 0 } && s.maximized;
        }
        let mut ctx = WebContext::new(Some(root.join("ui-profile")));
        let view = WebViewBuilder::new_with_web_context(&mut ctx)
            .with_bounds(bounds(h.0))
            .with_background_color(if light {
                (246, 247, 251, 255)
            } else {
                (19, 20, 25, 255)
            })
            .with_devtools(cfg!(debug_assertions))
            .with_custom_protocol("rmusic".into(), move |_, req| {
                let path = req.uri().path();
                if path.starts_with("/cover/") {
                    let pic = pictures.lock().unwrap().by_url(path);
                    if let Some(pic) = pic {
                        return Response::builder()
                            .header(CONTENT_TYPE, pic.mime)
                            .header("Cache-Control", "private, max-age=3600, immutable")
                            .header("X-Content-Type-Options", "nosniff")
                            .body(Cow::Owned(pic.data.to_vec()))
                            .unwrap();
                    }
                }
                asset(path)
            })
            .with_drag_drop_handler(|event| {
                if let wry::DragDropEvent::Drop { paths, .. } = event {
                    post(Event::Import(paths));
                }
                true
            })
            .with_navigation_handler(|url| {
                matches!(
                    url.as_str(),
                    "http://rmusic.localhost/" | "rmusic://localhost/" | "about:blank"
                )
            })
            .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
            .with_ipc_handler(|req| {
                if req.body().len() < 4 * 1024 * 1024 {
                    if let Ok(v) = serde_json::from_str(req.body()) {
                        post(Event::Ui(v))
                    }
                }
            })
            .with_url("rmusic://localhost/")
            .build_as_child(&h)?;
        let win = Self {
            h,
            view,
            _context: ctx,
        };
        if !hidden {
            if maximized {
                win.show_with(SW_SHOWMAXIMIZED)
            } else {
                win.show()
            }
        }
        Ok(win)
    }
    pub fn theme(&self, light: bool) {
        mini::title_theme(self.h.0, light);
        self.emit("light", &light);
    }
    pub fn placement(&self) -> Option<WindowState> {
        let mut p = WINDOWPLACEMENT {
            length: size_of::<WINDOWPLACEMENT>() as u32,
            ..Default::default()
        };
        unsafe {
            if IsIconic(self.h.0) != 0 || GetWindowPlacement(self.h.0, &mut p) == 0 {
                return None;
            }
        }
        let r = p.rcNormalPosition;
        (r.right > r.left && r.bottom > r.top).then_some(WindowState {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
            maximized: p.showCmd == SW_SHOWMAXIMIZED as u32,
        })
    }
    #[cfg(test)]
    pub fn move_hidden(&self) -> WindowState {
        unsafe {
            assert_eq!(IsWindowVisible(self.h.0), 0);
            assert_ne!(
                SetWindowPos(
                    self.h.0,
                    null_mut(),
                    47,
                    53,
                    1370,
                    950,
                    SWP_NOZORDER | SWP_NOACTIVATE
                ),
                0
            );
        }
        self.placement().unwrap()
    }
    pub fn login(root: &Path, id: &str, switch_account: bool) -> Result<Self> {
        let h = Handle(mini::window(
            crate::i18n::tr(
                "飞牛音乐 · 请在官方页面登录，验证成功后窗口会自动关闭",
                "fnOS Music · Sign in on the official page. This window closes after verification.",
            ),
            3,
            970,
            740,
        )?);
        let mut ctx = WebContext::new(Some(
            root.join("fn-profiles")
                .join(hash(&id.to_ascii_lowercase())),
        ));
        let view = WebViewBuilder::new_with_web_context(&mut ctx)
            .with_bounds(bounds(h.0))
            // A deliberate account switch must not silently reuse the previous user's cookies.
            .with_incognito(switch_account)
            .with_navigation_handler(|s| fn_api::navigation(&s))
            .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
            .with_devtools(false)
            .build_as_child(&h)?;
        Ok(Self {
            h,
            view,
            _context: ctx,
        })
    }
    pub fn set_title(&self, title: &str) {
        unsafe {
            SetWindowTextW(self.h.0, crate::model::wide(title).as_ptr());
        }
    }
    #[cfg(test)]
    pub fn login_fixture(root: &Path) -> Result<Self> {
        use wry::WebViewBuilderExtWindows;
        let h = Handle(mini::window("RMusic sign-in test", 3, 600, 640)?);
        let mut ctx = WebContext::new(Some(root.join("login-test")));
        // WebView2 maps this private protocol to an HTTPS origin. Every request,
        // including fetch(), is served locally without contacting a music server.
        let view = WebViewBuilder::new_with_web_context(&mut ctx)
            .with_bounds(bounds(h.0))
            .with_https_scheme(true)
            .with_custom_protocol("rmusictest".into(), |_, req| {
                let (mime, data): (&str, &[u8]) = if req.uri().path() == "/music/login" {
                    (
                        "text/html",
                        br#"<script>
                        document.cookie = "mode=relay; Max-Age=600; Path=/";
                        document.cookie = "music-token=sample%2Bvalue; Path=/; SameSite=Strict; Max-Age=600";
                        history.replaceState({}, "", "/music/");
                        fetch("/music/api/v1/user/me");
                    </script>"#,
                    )
                } else if req.uri().path() == "/music/" {
                    // The second view can only use cookies retained by this test profile.
                    ("text/html", br#"<script>fetch('/music/api/v1/user/me')</script>"#)
                } else {
                    ("application/json", br#"{"code":0,"data":{"guid":"fake"}}"#)
                };
                Response::builder()
                    .header(CONTENT_TYPE, mime)
                    .body(Cow::Borrowed(data))
                    .unwrap()
            })
            .with_navigation_handler(|s| fn_api::navigation(&s))
            .with_devtools(false)
            .build_as_child(&h)?;
        Ok(Self {
            h,
            view,
            _context: ctx,
        })
    }
    pub fn resize(&self) {
        if unsafe { IsIconic(self.h.0) } == 0 {
            let _ = self.view.set_bounds(bounds(self.h.0));
        }
    }
    pub fn show(&self) {
        self.show_with(if unsafe { IsIconic(self.h.0) } != 0 {
            SW_RESTORE
        } else {
            SW_SHOW
        })
    }
    fn show_with(&self, cmd: SHOW_WINDOW_CMD) {
        unsafe {
            ShowWindow(self.h.0, cmd);
            SetForegroundWindow(self.h.0);
        }
        let _ = self.view.focus();
    }
    pub fn emit(&self, key: &str, value: &impl serde::Serialize) {
        if let Ok(json) = serde_json::to_string(value) {
            let _ = self
                .view
                .evaluate_script(&format!("window.receive?.('{key}',{json})"));
        }
    }
    pub fn visible(&self) -> bool {
        unsafe { IsIconic(self.h.0) == 0 && IsWindowVisible(self.h.0) != 0 }
    }
    pub fn sent_to_back(&self) {
        unsafe {
            SetWindowPos(
                self.h.0,
                null_mut(),
                0,
                0,
                0,
                0,
                SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE | SWP_NOZORDER | SWP_HIDEWINDOW,
            );
        }
    }
}
