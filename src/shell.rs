//! A hidden, unowned top-level window on the application thread. Explorer
//! broadcasts TaskbarCreated to top-level windows, not HWND_MESSAGE windows.
use crate::{mini::app_icon, model::wide, post, Event};
use anyhow::{ensure, Result};
use std::{
    ptr::{null, null_mut},
    sync::OnceLock,
};
use windows_sys::Win32::{
    Foundation::*,
    System::{
        LibraryLoader::GetModuleHandleW,
        RemoteDesktop::{
            WTSRegisterSessionNotification, WTSUnRegisterSessionNotification,
            NOTIFY_FOR_THIS_SESSION,
        },
    },
    UI::{
        Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK},
        Shell::*,
        WindowsAndMessaging::*,
    },
};

// Preserve the previous single-instance protocol across upgrades.
pub const CLASS: &str = if cfg!(test) {
    "RMusicTestHost"
} else {
    "RMusic1"
};
pub const WAKE: u32 = WM_APP + 90;
pub const OPEN: u32 = WM_APP + 91;
const TRAY: u32 = WM_APP + 92;
const TRAY_RETRY: usize = 8;
static TASKBAR_CREATED: OnceLock<u32> = OnceLock::new();

const SESSION_RETRY: usize = 7;

pub unsafe fn window() -> Result<HWND> {
    let instance = GetModuleHandleW(null());
    let class = wide(CLASS);
    let icon = app_icon(GetSystemMetrics(SM_CXSMICON));
    TASKBAR_CREATED.get_or_init(|| RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()));
    RegisterClassW(&WNDCLASSW {
        hInstance: instance,
        lpszClassName: class.as_ptr(),
        lpfnWndProc: Some(proc),
        hIcon: icon,
        ..Default::default()
    });
    let h = CreateWindowExW(
        WS_EX_TOOLWINDOW,
        class.as_ptr(),
        wide("RMusic").as_ptr(),
        WS_POPUP,
        0,
        0,
        0,
        0,
        null_mut(),
        null_mut(),
        instance,
        null(),
    );
    ensure!(
        !h.is_null(),
        crate::i18n::tr(
            "无法创建 RMusic 后台窗口",
            "Cannot create the RMusic background window"
        )
    );
    SendMessageW(h, WM_SETICON, ICON_SMALL as usize, icon as isize);
    if WTSRegisterSessionNotification(h, NOTIFY_FOR_THIS_SESSION) == 0 {
        SetTimer(h, SESSION_RETRY, 15000, None);
    }
    Ok(h)
}

unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // Sent broadcasts and messages dispatched by a nested menu loop can
    // bypass the outer GetMessage loop. Queue all work from this procedure.
    if msg != 0 && TASKBAR_CREATED.get() == Some(&msg) {
        post(Event::TaskbarCreated);
        return 0;
    }
    match msg {
        WAKE => {}
        OPEN => post(Event::Action("open")),
        WM_HOTKEY => post(Event::Hotkey(w.wrapping_sub(1))),
        TRAY => match l as u32 {
            WM_LBUTTONDBLCLK => post(Event::Action("open")),
            WM_LBUTTONUP => post(Event::Action("restore")),
            WM_RBUTTONUP => post(Event::Action("menu")),
            _ => {}
        },
        WM_WTSSESSION_CHANGE if w == WTS_SESSION_LOCK as usize => {
            post(Event::Action("sessionLock"))
        }
        WM_TIMER if w == SESSION_RETRY => {
            if WTSRegisterSessionNotification(h, NOTIFY_FOR_THIS_SESSION) != 0 {
                KillTimer(h, SESSION_RETRY);
            }
        }
        WM_TIMER if w == TRAY_RETRY => tray(h, true),
        WM_TIMER => post(Event::Timer(w)),
        WM_SETTINGCHANGE => post(Event::Action("theme")),
        WM_DISPLAYCHANGE | WM_DPICHANGED => post(Event::TaskbarChanged),
        WM_CLOSE => post(Event::Action("quit")),
        WM_DESTROY => {
            KillTimer(h, SESSION_RETRY);
            KillTimer(h, TRAY_RETRY);
            WTSUnRegisterSessionNotification(h);
        }
        _ => return DefWindowProcW(h, msg, w, l),
    }
    0
}

pub unsafe fn tray(h: HWND, add: bool) {
    let icon = app_icon(GetSystemMetrics(SM_CXSMICON));
    let mut d = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: h,
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: TRAY,
        hIcon: icon,
        ..Default::default()
    };
    let title = wide(crate::i18n::tr(
        "RMusic · 双击打开曲库，右键菜单",
        "RMusic · Double-click for library, right-click for menu",
    ));
    d.szTip[..title.len()].copy_from_slice(&title);
    KillTimer(h, TRAY_RETRY);
    if !add {
        Shell_NotifyIconW(NIM_DELETE, &d);
    } else if Shell_NotifyIconW(NIM_ADD, &d) == 0 && Shell_NotifyIconW(NIM_MODIFY, &d) == 0 {
        SetTimer(h, TRAY_RETRY, 3000, None);
    }
}
pub unsafe fn menu(
    h: HWND,
    mini_enabled: bool,
    can_delete: bool,
    delete_label: &str,
) -> Option<&'static str> {
    let m = CreatePopupMenu();
    let mut p = POINT::default();
    GetCursorPos(&mut p);
    for (id, label) in [
        (1, crate::i18n::tr("打开完整播放器", "Open full player")),
        (2, crate::i18n::tr("显示迷你播放器", "Show mini player")),
        (3, crate::i18n::tr("播放 / 暂停", "Play / pause")),
        (4, crate::i18n::tr("上一首", "Previous")),
        (5, crate::i18n::tr("下一首", "Next")),
        (13, delete_label),
        (14, ""),
        (6, crate::i18n::tr("靠任务栏左侧", "Dock to taskbar left")),
        (7, crate::i18n::tr("靠任务栏右侧", "Dock to taskbar right")),
        (8, crate::i18n::tr("桌面悬浮", "Float on desktop")),
        (
            9,
            crate::i18n::tr("锁定 / 解锁位置", "Lock / unlock position"),
        ),
        (10, crate::i18n::tr("切换悬浮置顶", "Toggle always on top")),
        (0, ""),
        (11, crate::i18n::tr("隐藏至托盘", "Hide to tray")),
        (12, crate::i18n::tr("退出 RMusic", "Quit RMusic")),
    ] {
        if !mini_enabled && matches!(id, 2 | 6..=10 | 14) {
            continue;
        }
        AppendMenuW(
            m,
            if matches!(id, 0 | 14) {
                MF_SEPARATOR
            } else if id == 13 && !can_delete {
                MF_GRAYED
            } else {
                MF_STRING
            },
            id,
            wide(label).as_ptr(),
        );
    }
    SetForegroundWindow(h);
    let id = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, 0, h, null());
    PostMessageW(h, WM_NULL, 0, 0);
    DestroyMenu(m);
    let names = [
        "",
        "open",
        "mini",
        "toggle",
        "prev",
        "next",
        "left",
        "right",
        "float",
        "lock",
        "pin",
        "hide",
        "quit",
        "deleteTrack",
    ];
    names.get(id as usize).copied().filter(|s| !s.is_empty())
}
// Observe changes out of process. The callback only schedules work on our UI thread.
pub struct TaskbarEvents(Vec<HWINEVENTHOOK>);
impl TaskbarEvents {
    pub unsafe fn listen() -> Self {
        unsafe extern "system" fn changed(
            _: HWINEVENTHOOK,
            event: u32,
            h: HWND,
            _: i32,
            _: i32,
            _: u32,
            _: u32,
        ) {
            if event != EVENT_SYSTEM_FOREGROUND && !h.is_null() && h != GetDesktopWindow() {
                let root = GetAncestor(h, GA_ROOT);
                // Taskbar auto-hide is usually a move, not a hide. Ignore
                // animations of individual controls inside Explorer windows.
                if event == EVENT_OBJECT_LOCATIONCHANGE && h != root {
                    return;
                }
                let mut name = [0u16; 64];
                let n = GetClassNameW(root, name.as_mut_ptr(), name.len() as i32);
                if !matches!(
                    String::from_utf16_lossy(&name[..n as usize]).as_str(),
                    "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
                ) {
                    return;
                }
            }
            post(Event::TaskbarChanged);
        }
        let mut hooks = Vec::new();
        let mut watch = |first, last, process| {
            let hook = SetWinEventHook(
                first,
                last,
                null_mut(),
                Some(changed),
                process,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            );
            if !hook.is_null() {
                hooks.push(hook);
            }
        };
        watch(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, 0);
        let mut explorer = 0;
        GetWindowThreadProcessId(
            FindWindowW(wide("Shell_TrayWnd").as_ptr(), null()),
            &mut explorer,
        );
        if explorer != 0 {
            watch(EVENT_OBJECT_SHOW, EVENT_OBJECT_FOCUS, explorer);
            watch(
                EVENT_OBJECT_LOCATIONCHANGE,
                EVENT_OBJECT_LOCATIONCHANGE,
                explorer,
            );
        }
        Self(hooks)
    }
}
impl Drop for TaskbarEvents {
    fn drop(&mut self) {
        for &hook in &self.0 {
            unsafe {
                UnhookWinEvent(hook);
            }
        }
    }
}
