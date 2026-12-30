//! Only the strip's HWND and its GDI resources live on this thread. Its
//! input queue can be attached to Explorer's, so never wait for an app
//! response, call UI Automation, decode artwork or run a menu here.
use super::*;
use std::{
    cell::Cell,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    sync::{Arc, Mutex},
    thread::{self, JoinHandle},
    time::Duration,
};
use windows_sys::Win32::System::Threading::{CreateEventW, SetEvent, INFINITE};

#[derive(Default)]
struct Pending {
    // None = no layout update, Some(None) = release the display HWND.
    layout: Option<Option<Placement>>,
    rebuild: bool,
    frame: Option<(Face, bool, u8)>,
    cover: Option<Option<Cover>>,
    stop: bool,
    #[cfg(test)]
    inspect: Option<std::sync::mpsc::Sender<Result<(usize, u8, Face)>>>,
}

struct Inbox {
    signal: OwnedHandle,
    latest: Mutex<Pending>,
}

impl Inbox {
    fn send(&self, change: impl FnOnce(&mut Pending)) {
        change(&mut self.latest.lock().unwrap());
        // Auto-reset event: repeated updates coalesce even while the native
        // window is being recreated. No HWND or thread message can go stale.
        unsafe {
            SetEvent(self.signal.as_raw_handle());
        }
    }
}

pub struct Mini {
    inbox: Arc<Inbox>,
    thread: Option<JoinHandle<()>>,
    testing: bool,
    visible: bool,
    last_position: Option<(i32, i32)>,
}

impl Mini {
    pub fn start(testing: bool) -> Result<Self> {
        let signal = unsafe { CreateEventW(null(), 0, 0, null()) };
        ensure!(
            !signal.is_null(),
            crate::i18n::tr(
                "无法创建迷你播放器事件",
                "Cannot create the mini player event"
            )
        );
        let inbox = Arc::new(Inbox {
            signal: unsafe { OwnedHandle::from_raw_handle(signal) },
            latest: Mutex::default(),
        });
        let receiver = inbox.clone();
        let thread = thread::Builder::new()
            .name("RMusic Mini".into())
            .spawn(move || unsafe { run(&receiver, !testing) })?;
        Ok(Self {
            inbox,
            thread: Some(thread),
            testing,
            visible: false,
            last_position: None,
        })
    }

    pub fn place(&mut self, cfg: &Settings, enabled: bool, rebuild: bool) {
        let layout = if !enabled {
            None
        } else if self.testing {
            Some(Placement {
                x: 0,
                y: 0,
                w: WIDTH,
                h: 42,
                owner: 0,
                top: false,
            })
        } else {
            unsafe { placement(cfg) }
        };
        if let Some(p) = layout {
            self.last_position = Some((p.x, p.y));
        }
        if !rebuild && !self.visible && layout.is_none() && !self.testing {
            return;
        }
        self.visible = layout.is_some() && !self.testing;
        self.inbox.send(|p| {
            p.layout = Some(layout);
            p.rebuild |= rebuild;
        });
    }

    pub fn visible(&self) -> bool {
        self.visible
    }
    pub fn position(&self) -> Option<(i32, i32)> {
        self.last_position
    }

    pub fn update(&self, face: Face, locked: bool, opacity: u8) {
        self.inbox.send(|p| p.frame = Some((face, locked, opacity)));
    }

    pub fn set_cover(&self, cover: Option<Cover>) {
        self.inbox.send(|p| p.cover = Some(cover));
    }

    #[cfg(test)]
    pub fn test_frame(&self) -> Result<(HWND, u8, Face)> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.inbox.send(|p| p.inspect = Some(tx));
        let (h, alpha, face) = rx.recv_timeout(Duration::from_secs(3))??;
        Ok((h as HWND, alpha, face))
    }
}

impl Drop for Mini {
    fn drop(&mut self) {
        self.inbox.send(|p| p.stop = true);
        if let Some(thread) = self.thread.take() {
            // The thread only posts back to the host. Release all GDI objects
            // before main shuts down GDI+.
            let _ = thread.join();
        }
    }
}

thread_local! { static ACTIVE: Cell<HWND> = const { Cell::new(null_mut()) }; }

pub(super) fn window_destroyed(h: HWND) {
    let unexpected = ACTIVE.get() == h;
    if unexpected {
        ACTIVE.set(null_mut());
    }
    VIEW.with(|v| {
        let mut v = v.borrow_mut();
        v.drag = None;
        v.hover = 0;
        v.hover_tick = None;
        v.zoom = 0.;
        v.redraw_pending = false;
    });
    if unexpected {
        post(Event::TaskbarChanged);
    }
}

unsafe fn release() {
    let h = ACTIVE.replace(null_mut());
    if !h.is_null() {
        DestroyWindow(h);
    }
}

#[derive(Default)]
struct Display {
    // Remember the requested owner. GW_OWNER can temporarily return NULL
    // while Explorer promotes the taskbar for Quick Settings.
    owner: usize,
    retry: Option<Instant>,
}

impl Display {
    unsafe fn create(&mut self, p: Placement) -> Result<HWND> {
        let make = |owner| {
            create_window(
                crate::i18n::tr("RMusic · 迷你播放器", "RMusic · Mini player"),
                1,
                (p.x, p.y, p.w, p.h),
                owner,
            )
        };
        self.owner = p.owner;
        self.retry = None;
        let owner = p.owner as HWND;
        if !owner.is_null() {
            if IsWindow(owner) != 0 {
                if let Ok(h) = make(owner) {
                    return Ok(h);
                }
            }
            // Explorer may be rebuilding. Keep a usable overlay and retry
            // from the normal layout pass, without a topmost polling loop.
            self.retry = Some(Instant::now() + Duration::from_secs(5));
        }
        make(null_mut())
    }

    unsafe fn position(
        &mut self,
        layout: Option<Placement>,
        rebuild: bool,
        show: bool,
    ) -> Result<()> {
        let Some(p) = layout else {
            release();
            return Ok(());
        };
        if !rebuild && VIEW.with(|v| v.borrow().drag.is_some()) {
            return Ok(());
        }
        let mut h = ACTIVE.get();
        if rebuild || self.owner != p.owner || self.retry.is_some_and(|t| Instant::now() >= t) {
            release();
            h = null_mut();
        }
        let new = h.is_null();
        if new {
            h = self.create(p)?;
            ACTIVE.set(h);
        }
        // Only an actual taskbar slot supplies its own backdrop. A strip
        // placed above a full taskbar needs the same contrast as floating.
        VIEW.with(|v| v.borrow_mut().floating = p.owner == 0);
        let r = rect(h);
        let resize = r.right - r.left != p.w || r.bottom - r.top != p.h;
        let reorder =
            new || ((GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST) != 0) != p.top;
        let reveal = show && IsWindowVisible(h) == 0;
        if new || reveal {
            // Prepare the first frame before exposing the HWND.
            paint(h)?;
        }
        if new || resize || reveal || reorder || r.left != p.x || r.top != p.y {
            let flags = SWP_NOACTIVATE
                | SWP_NOOWNERZORDER
                | if reveal { SWP_SHOWWINDOW } else { 0 }
                | if reorder { 0 } else { SWP_NOZORDER };
            ensure!(
                SetWindowPos(
                    h,
                    if p.top { HWND_TOPMOST } else { HWND_NOTOPMOST },
                    p.x,
                    p.y,
                    p.w,
                    p.h,
                    flags
                ) != 0,
                crate::i18n::tr("无法移动迷你播放器", "Cannot move the mini player")
            );
            if resize {
                VIEW.with(|v| v.borrow_mut().redraw(h));
            }
        }
        Ok(())
    }

    unsafe fn apply(&mut self, next: Pending, show: bool) {
        let dirty = VIEW.with(|v| {
            let mut v = v.borrow_mut();
            let mut changed = false;
            if let Some((face, locked, opacity)) = next.frame {
                v.locked = locked;
                changed = v.face != face || v.opacity != opacity;
                v.face = face;
                v.opacity = opacity;
            }
            if let Some(img) = next.cover {
                v.img = img;
                changed = true;
            }
            changed
        });
        if let Some(layout) = next.layout {
            if let Err(err) = self.position(layout, next.rebuild, show) {
                release();
                post(Event::Info(err.to_string()));
            }
        }
        let h = ACTIVE.get();
        if dirty && !h.is_null() && show {
            VIEW.with(|v| v.borrow_mut().redraw(h));
        }
        #[cfg(test)]
        if let Some(reply) = next.inspect {
            let result = (|| {
                ensure!(
                    !h.is_null() && IsWindowVisible(h) == 0,
                    "Expected hidden Mini"
                );
                Ok((
                    h as usize,
                    paint(h)?,
                    VIEW.with(|v| v.borrow().face.clone()),
                ))
            })();
            let _ = reply.send(result);
        }
    }
}

unsafe fn run(inbox: &Inbox, show: bool) {
    let mut display = Display::default();
    let signal = inbox.signal.as_raw_handle();
    let mut msg = MSG::default();
    'pump: loop {
        match MsgWaitForMultipleObjectsEx(1, &signal, INFINITE, QS_ALLINPUT, MWMO_INPUTAVAILABLE) {
            WAIT_OBJECT_0 => {
                let next = std::mem::take(&mut *inbox.latest.lock().unwrap());
                if next.stop {
                    break;
                }
                display.apply(next, show);
            }
            WAIT_FAILED => {
                post(Event::Info(
                    crate::i18n::tr("迷你播放器消息循环异常", "Mini player event loop failed")
                        .into(),
                ));
                break;
            }
            _ => {}
        }
        // Bound each batch so input cannot starve a new layout or shutdown.
        for _ in 0..64 {
            if PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) == 0 {
                break;
            }
            if msg.message == WM_QUIT {
                break 'pump;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    release();
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::Graphics::GdiPlus as gp;

    // All real HWNDs in these tests remain hidden, including the drawing
    // thread's window. No instance mutex, WebView, hotkey or tray icon.
    struct Graphics(usize);
    impl Graphics {
        fn start() -> Self {
            let mut token = 0;
            let input = gp::GdiplusStartupInput {
                GdiplusVersion: 1,
                ..Default::default()
            };
            assert_eq!(
                unsafe { gp::GdiplusStartup(&mut token, &input, null_mut()) },
                0
            );
            Self(token)
        }
    }
    impl Drop for Graphics {
        fn drop(&mut self) {
            unsafe {
                gp::GdiplusShutdown(self.0);
            }
        }
    }

    fn arrange(worker: &Mini, p: Placement, rebuild: bool) -> Result<HWND> {
        worker.inbox.send(|s| {
            s.layout = Some(Some(p));
            s.rebuild = rebuild;
        });
        let (hwnd, alpha, face) = worker.test_frame()?;
        ensure!(alpha == 204 && face.name == "last" && face.progress == Some(999));
        Ok(hwnd)
    }

    fn hidden_worker() -> Result<Mini> {
        let mini = Mini::start(true)?;
        mini.set_cover(Cover::decode(crate::panel::COAST));
        for progress in 0..1000 {
            mini.update(
                Face {
                    name: if progress == 999 {
                        "last".into()
                    } else {
                        "old".into()
                    },
                    progress: Some(progress),
                    ..Default::default()
                },
                true,
                80,
            );
        }
        Ok(mini)
    }

    #[test]
    fn owner_switches_reuse_frames_and_release_every_handle() -> Result<()> {
        let _graphics = Graphics::start();
        unsafe {
            let owner = || {
                CreateWindowExW(
                    WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                    wide("STATIC").as_ptr(),
                    null(),
                    WS_POPUP,
                    0,
                    0,
                    1200,
                    48,
                    null_mut(),
                    null_mut(),
                    GetModuleHandleW(null()),
                    null(),
                )
            };
            let first = owner();
            let second = owner();
            ensure!(!first.is_null() && !second.is_null());
            let mini = hidden_worker()?;
            let mut layout = Placement {
                x: 5,
                y: 3,
                w: WIDTH,
                h: 42,
                top: true,
                owner: first as usize,
            };
            let a = arrange(&mini, layout, false)?;
            ensure!(GetWindow(a, GW_OWNER) == first && IsChild(first, a) == 0);
            ensure!(
                GetWindowThreadProcessId(a, null_mut())
                    != GetWindowThreadProcessId(first, null_mut())
            );
            ensure!(GetWindowLongW(a, GWL_STYLE) as u32 & WS_CHILD == 0);
            ensure!(GetWindowLongW(a, GWL_EXSTYLE) as u32 & WS_EX_NOACTIVATE != 0);
            layout.x = 100;
            layout.w = COMPACT;
            ensure!(arrange(&mini, layout, false)? == a && rect(a).left == 100);
            layout.owner = second as usize;
            let b = arrange(&mini, layout, false)?;
            ensure!(IsWindow(a) == 0 && GetWindow(b, GW_OWNER) == second);
            let rebuilt = arrange(&mini, layout, true)?;
            ensure!(IsWindow(b) == 0 && rebuilt != b && GetWindow(rebuilt, GW_OWNER) == second);
            layout.owner = 0;
            layout.top = false;
            let desktop = arrange(&mini, layout, false)?;
            ensure!(IsWindow(rebuilt) == 0 && GetWindow(desktop, GW_OWNER).is_null());
            ensure!(GetWindowLongW(desktop, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST == 0);
            DestroyWindow(first);
            // A stale taskbar handle must fall back to a standalone window.
            layout.owner = first as usize;
            layout.top = true;
            let fallback = arrange(&mini, layout, false)?;
            ensure!(IsWindow(desktop) == 0 && GetWindow(fallback, GW_OWNER).is_null());
            ensure!(arrange(&mini, layout, false)? == fallback);
            layout.owner = second as usize;
            let restored = arrange(&mini, layout, false)?;
            ensure!(IsWindow(fallback) == 0 && GetWindow(restored, GW_OWNER) == second);
            mini.inbox.send(|s| s.layout = Some(None));
            ensure!(mini.test_frame().is_err() && IsWindow(restored) == 0);
            let last = arrange(&mini, layout, false)?;
            drop(mini);
            ensure!(IsWindow(last) == 0 && IsWindow(second) != 0);
            DestroyWindow(second);
        }
        Ok(())
    }

    #[test]
    #[ignore = "Windows integration: attach a hidden strip to the existing Explorer taskbar"]
    fn explorer_owner_without_activation() -> Result<()> {
        let _graphics = Graphics::start();
        unsafe {
            let bar = FindWindowW(wide("Shell_TrayWnd").as_ptr(), null());
            ensure!(!bar.is_null());
            let r = rect(bar);
            let mini = hidden_worker()?;
            let p = Placement {
                x: r.left + 16,
                y: r.top + 2,
                w: WIDTH,
                h: 42,
                owner: bar as usize,
                top: true,
            };
            let h = arrange(&mini, p, false)?;
            ensure!(GetWindow(h, GW_OWNER) == bar && IsChild(bar, h) == 0);
            ensure!(GetForegroundWindow() != h && IsWindowVisible(h) == 0);
            ensure!(arrange(&mini, p, false)? == h);
            drop(mini);
            ensure!(IsWindow(h) == 0 && IsWindow(bar) != 0);
        }
        Ok(())
    }
}
