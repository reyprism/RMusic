#![windows_subsystem = "windows"]
mod app;
mod artwork;
mod audio;
mod cache;
mod fn_api;
mod i18n;
mod layout;
mod login;
mod mini;
mod model;
mod navidrome;
mod panel;
mod provider;
mod queue;
mod relay;
mod session_store;
mod shell;
mod shortcuts;
#[cfg(test)]
mod smoke;
mod update;
use crate::{fn_api::Session, model::Track};
use serde_json::Value;
use std::sync::{mpsc, OnceLock};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
enum Event {
    Action(&'static str),
    Hotkey(usize),
    Close(isize),
    Resize(isize),
    WindowMoved,
    TaskbarCreated,
    TaskbarChanged,
    Timer(usize),
    Moved {
        cursor: windows_sys::Win32::Foundation::POINT,
        left: i32,
        top: i32,
    },
    Ui(Value),
    Scanned(u64, Vec<Track>, usize),
    Import(Vec<std::path::PathBuf>),
    LoginReady(uuid::Uuid, login::Credentials),
    Login(uuid::Uuid, anyhow::Result<Session>),
    NavLogin(uuid::Uuid, anyhow::Result<navidrome::Navidrome>),
    UpdateChecked(anyhow::Result<Option<update::Release>>, bool),
    UpdateDownloaded(anyhow::Result<update::Prepared>),
    Remote(
        String,
        String,
        String,
        u64,
        u64,
        anyhow::Result<provider::Page>,
    ),
    Write(String, Value, anyhow::Result<()>),
    TracksDeleted(Vec<String>, anyhow::Result<()>),
    Cover(u64, String, Vec<u8>),
    Artwork(u64, Option<artwork::Cover>, Option<audio::Thumbnail>),
    Lyrics(String, Vec<(u64, String)>),
    Info(String),
    Cache,
    State,
    Failed,
    Ended,
}
static BUS: OnceLock<(usize, mpsc::Sender<Event>)> = OnceLock::new();
fn post(msg: Event) {
    if let Some((h, tx)) = BUS.get() {
        if tx.send(msg).is_ok() {
            unsafe {
                PostMessageW(*h as HWND, shell::WAKE, 0, 0);
            }
        }
    }
}
use model::wide;
use std::ptr::{null, null_mut};
use windows::Win32::System::Ole::{OleInitialize, OleUninitialize};
use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_SINGLETHREADED};
use windows_sys::Win32::{
    Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS},
    Graphics::GdiPlus as gp,
    System::Threading::CreateMutexW,
    UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2},
};

unsafe fn run() -> anyhow::Result<()> {
    i18n::Language::System.apply();
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    let lock = CreateMutexW(null(), 0, wide(r"Local\RMusic.Player.1").as_ptr());
    anyhow::ensure!(
        !lock.is_null(),
        crate::i18n::tr("无法创建单实例锁", "Cannot create the single-instance lock")
    );
    if GetLastError() == ERROR_ALREADY_EXISTS {
        let h = FindWindowW(wide(shell::CLASS).as_ptr(), null());
        if !h.is_null() {
            PostMessageW(h, shell::OPEN, 0, 0);
        }
        CloseHandle(lock);
        return Ok(());
    }
    RoInitialize(RO_INIT_SINGLETHREADED)?;
    // WebView2's native file drop target uses OLE on this message loop.
    OleInitialize(None)?;
    let mut token = 0;
    let input = gp::GdiplusStartupInput {
        GdiplusVersion: 1,
        SuppressExternalCodecs: 1,
        ..Default::default()
    };
    anyhow::ensure!(
        gp::GdiplusStartup(&mut token, &input, null_mut()) == 0,
        crate::i18n::tr("无法启动 GDI+", "Cannot start GDI+")
    );
    let root = model::home();
    let cfg = model::Settings::read(&root)?;
    cfg.language.apply();
    let full = std::env::args().any(|a| a == "--full")
        || (!std::env::args().any(|a| a == "--mini") && !root.join("settings.json").exists());
    let host = shell::window()?;
    let (tx, rx) = mpsc::channel();
    let _ = BUS.set((host as usize, tx));
    shell::tray(host, true);
    let mut taskbar_events = shell::TaskbarEvents::listen();
    let mut pending = None;
    let result = (|| -> anyhow::Result<()> {
        let mut app = app::App::new(root, host, cfg, false)?;
        app.boot(full)?;
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
            while let Ok(event) = rx.try_recv() {
                if matches!(event, Event::TaskbarCreated) {
                    shell::tray(host, true);
                    taskbar_events = shell::TaskbarEvents::listen();
                }
                if let Err(e) = app.handle(event) {
                    app.tell(e.to_string())
                }
                if app.upgrade.is_some() {
                    break;
                }
            }
            if app.upgrade.is_some() {
                break;
            }
        }
        app.shutdown();
        pending = app.upgrade.take();
        Ok(())
    })();
    drop(taskbar_events);
    shell::tray(host, false);
    DestroyWindow(host);
    gp::GdiplusShutdown(token);
    OleUninitialize();
    RoUninitialize();
    CloseHandle(lock);
    if let Some(upgrade) = pending {
        if let Err(error) = upgrade.restart() {
            let _ = std::process::Command::new(std::env::current_exe()?)
                .arg("--full")
                .spawn();
            anyhow::bail!(crate::tr_format!(
                "更新失败，请检查目录写入权限或手动更新。\n{error}",
                "Update failed. Check folder permissions or update manually.\n{error}"
            ));
        }
    }
    result
}
fn main() {
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--version")
    {
        println!("RMusic {}", update::VERSION);
        return;
    }
    if let Err(e) = unsafe { run() } {
        unsafe {
            MessageBoxW(
                null_mut(),
                wide(&crate::tr_format!("启动失败\n{e}", "Startup failed\n{e}")).as_ptr(),
                wide("RMusic").as_ptr(),
                MB_OK | MB_ICONERROR,
            );
        }
    }
}
