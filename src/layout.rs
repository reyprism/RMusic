//! Best-effort taskbar geometry. A single UIA batch obtains rectangles and
//! control types. No text, window names or application contents are requested.
use std::{
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::HWND,
    System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_MULTITHREADED,
    },
    UI::Accessibility::*,
};
use windows_sys::Win32::{
    Foundation::{HWND as RawWindow, LPARAM, RECT},
    Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED},
    System::Threading::GetCurrentProcessId,
    UI::WindowsAndMessaging::*,
};

pub(crate) unsafe fn cloaked(h: RawWindow) -> bool {
    let mut hidden = 0u32;
    DwmGetWindowAttribute(h, DWMWA_CLOAKED as u32, (&mut hidden as *mut u32).cast(), 4) >= 0
        && hidden != 0
}

// An owned toolbar can extend below the screen (SodaMusic uses a 64 px
// window for 40 px of content). Do not treat menus above the bar, an
// off-screen window or a whole desktop surface as a reserved span.
fn widget_span(bar: RECT, r: RECT) -> Option<(i32, i32)> {
    let h = bar.bottom - bar.top;
    let w = r.right - r.left;
    let overlap = bar.bottom.min(r.bottom) - bar.top.max(r.top);
    if h <= 0
        || w < 12
        || w >= (bar.right - bar.left) * 9 / 10
        || r.right <= bar.left
        || r.left >= bar.right
        || r.bottom - r.top > 2 * h
        || overlap < h / 2
    {
        return None;
    }
    Some((r.left.max(bar.left) - 6, r.right.min(bar.right) + 6))
}

struct Widgets<'a> {
    bar: RawWindow,
    bounds: RECT,
    explorer: u32,
    saw_bar: bool,
    spans: &'a mut Vec<(i32, i32)>,
}

unsafe extern "system" fn visit_widget(h: RawWindow, data: LPARAM) -> i32 {
    let list = &mut *(data as *mut Widgets<'_>);
    if h == list.bar {
        list.saw_bar = true;
        return 1;
    }
    if IsWindowVisible(h) == 0 || IsIconic(h) != 0 {
        return 1;
    }
    let mut pid = 0;
    GetWindowThreadProcessId(h, &mut pid);
    if pid == list.explorer || pid == GetCurrentProcessId() {
        return 1;
    }
    let mut r = RECT::default();
    if GetWindowRect(h, &mut r) == 0 {
        return 1;
    }
    let Some(span) = widget_span(list.bounds, r) else {
        return 1;
    };
    let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
    let floating_tool = ex & (WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE)
        == (WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE);
    if (GetWindow(h, GW_OWNER) == list.bar || IsChild(list.bar, h) != 0 || floating_tool)
        && !cloaked(h)
    {
        list.spans.push(span);
    }
    1
}

unsafe fn add_widgets(bar: RawWindow, spans: &mut Vec<(i32, i32)>) -> bool {
    let mut bounds = RECT::default();
    let mut explorer = 0;
    if GetWindowRect(bar, &mut bounds) == 0 || GetWindowThreadProcessId(bar, &mut explorer) == 0 {
        return false;
    }
    let mut list = Widgets {
        bar,
        bounds,
        explorer,
        saw_bar: false,
        spans,
    };
    let data = &mut list as *mut Widgets<'_> as LPARAM;
    EnumWindows(Some(visit_widget), data);
    EnumChildWindows(bar, Some(visit_widget), data);
    list.saw_bar
}

#[derive(Default)]
struct Bounds {
    for_bar: usize,
    at: Option<Instant>,
    started: Option<Instant>,
    spans: Vec<(i32, i32)>,
}
static BOUNDS: OnceLock<Mutex<Bounds>> = OnceLock::new();
unsafe fn read(bar: usize) -> windows::core::Result<Vec<(i32, i32)>> {
    let api: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
    let request = api.CreateCacheRequest()?;
    request.AddProperty(UIA_ControlTypePropertyId)?;
    request.AddProperty(UIA_BoundingRectanglePropertyId)?;
    let root = api.ElementFromHandle(HWND(bar as _))?;
    let nodes =
        root.FindAllBuildCache(TreeScope_Descendants, &api.CreateTrueCondition()?, &request)?;
    let mut occupied = vec![];
    for i in 0..nodes.Length()?.min(512) {
        let Ok(el) = nodes.GetElement(i) else {
            continue;
        };
        let (Ok(kind), Ok(r)) = (el.CachedControlType(), el.CachedBoundingRectangle()) else {
            continue;
        };
        if [
            UIA_ButtonControlTypeId,
            UIA_CheckBoxControlTypeId,
            UIA_ListItemControlTypeId,
            UIA_MenuItemControlTypeId,
            UIA_SplitButtonControlTypeId,
            UIA_EditControlTypeId,
        ]
        .contains(&kind)
            && r.right - r.left > 4
            && r.bottom - r.top > 4
            && r.right - r.left < 600
        {
            occupied.push((r.left - 6, r.right + 6));
        }
    }
    if !occupied.is_empty() && !add_widgets(bar as RawWindow, &mut occupied) {
        // During some shell flyouts the whole owner group disappears from
        // desktop enumeration. Don't mistake a partial scan for free space.
        return Ok(vec![]);
    }
    occupied.sort_unstable();
    occupied.dedup();
    Ok(occupied)
}
fn available(
    left: i32,
    right: i32,
    width: i32,
    leading: bool,
    occupied: &[(i32, i32)],
) -> Option<i32> {
    let mut from = left;
    let mut result = None;
    for &(x, y) in occupied.iter().chain(std::iter::once(&(right, right))) {
        if y <= from {
            continue;
        }
        if x.min(right) - from >= width {
            if leading {
                return Some(from);
            }
            result = Some(x.min(right) - width)
        }
        from = from.max(y);
        if from >= right {
            break;
        }
    }
    result
}
fn fit(
    left: i32,
    right: i32,
    widths: &[i32],
    leading: bool,
    spans: &[(i32, i32)],
) -> Option<(i32, i32)> {
    widths
        .iter()
        .find_map(|&width| available(left, right, width, leading, spans).map(|x| (x, width)))
}
pub fn invalidate() {
    if let Some(mut b) = BOUNDS.get().and_then(|state| state.lock().ok()) {
        b.at = None;
    }
}
pub enum Space {
    Measuring,
    Above,
    Inside(i32, i32),
}

pub fn position(bar: usize, left: i32, right: i32, widths: &[i32], leading: bool) -> Space {
    let state = BOUNDS.get_or_init(|| Mutex::new(Bounds::default()));
    let Ok(mut b) = state.lock() else {
        return Space::Above;
    };
    if b.started.is_none()
        && (b.for_bar != bar || b.at.is_none_or(|t| t.elapsed() >= Duration::from_secs(9)))
    {
        b.started = Some(Instant::now());
        std::thread::spawn(move || {
            let spans = unsafe {
                if CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() {
                    let v = read(bar).unwrap_or_default();
                    CoUninitialize();
                    v
                } else {
                    vec![]
                }
            };
            if let Ok(mut b) = state.lock() {
                b.started = None;
                b.at = Some(Instant::now());
                if b.for_bar != bar || (!spans.is_empty() && b.spans != spans) {
                    b.for_bar = bar;
                    b.spans = spans;
                    crate::post(crate::Event::Timer(1))
                }
            }
        });
    }
    if b.for_bar != bar {
        // Don't flash an unowned window above the taskbar during the first
        // scan. The next periodic placement can still rescue a stalled UIA.
        if b.started
            .is_some_and(|t| t.elapsed() < Duration::from_millis(600))
        {
            return Space::Measuring;
        }
        return Space::Above;
    }
    if b.spans.is_empty() {
        return Space::Above;
    }
    fit(left, right, widths, leading, &b.spans).map_or(Space::Above, |(x, w)| Space::Inside(x, w))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn avoids_start_and_pinned_apps() {
        let used = [(0, 48), (45, 86), (500, 770), (970, 1000)];
        assert_eq!(available(12, 1000, 380, true, &used), Some(86));
        assert_eq!(available(12, 1000, 380, false, &used), Some(120));
        assert_eq!(available(12, 1000, 425, true, &used), None);
        assert_eq!(available(-1910, -300, 380, false, &[]), Some(-680));
    }
    #[test]
    fn avoid_other_taskbar_players() {
        let bar = RECT {
            left: 0,
            top: 1392,
            right: 3440,
            bottom: 1440,
        };
        let player = RECT {
            left: 2673,
            top: 1396,
            right: 3061,
            bottom: 1460,
        };
        let span = widget_span(bar, player).unwrap();
        let result = fit(
            12,
            3063,
            &[364, 262, 180, 100],
            false,
            &[(1252, 2189), span],
        );
        assert_eq!(result, Some((2303, 364)));
        assert_eq!(
            widget_span(
                bar,
                RECT {
                    top: 900,
                    bottom: 1392,
                    ..player
                }
            ),
            None
        );
        assert_eq!(widget_span(bar, bar), None);
        assert_eq!(
            widget_span(
                bar,
                RECT {
                    left: -500,
                    right: -112,
                    ..player
                }
            ),
            None
        );
        assert_eq!(
            widget_span(
                bar,
                RECT {
                    top: 0,
                    bottom: 1440,
                    ..player
                }
            ),
            None
        );
    }
    #[test]
    fn shrink_before_leaving_the_taskbar() {
        let widths = [364, 262, 110];
        let used = [(0, 80), (200, 500)];
        assert_eq!(fit(0, 920, &widths, false, &used), Some((556, 364)));
        assert_eq!(fit(0, 800, &widths, false, &used), Some((538, 262)));
        assert_eq!(fit(0, 600, &widths, false, &used), Some((90, 110)));
        assert_eq!(fit(0, 600, &widths, true, &[(100, 500)]), None);
    }
    #[test]
    #[ignore = "read only, requires an interactive Windows desktop"]
    fn explorer_geometry() {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
            let h = windows_sys::Win32::UI::WindowsAndMessaging::FindWindowW(
                crate::model::wide("Shell_TrayWnd").as_ptr(),
                std::ptr::null(),
            );
            let r = read(h as usize).unwrap();
            eprintln!("{} interactive taskbar bounds", r.len());
            CoUninitialize();
            assert!(!r.is_empty());
        }
    }
}
