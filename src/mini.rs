//! A small non-activating Win32 tool window. No Explorer injection or subclassing.
use crate::artwork::{self, Cover};
use crate::model::{wide, Settings, ThemeColor};
use crate::{post, Event};
use anyhow::{ensure, Result};
use std::{
    cell::RefCell,
    collections::{hash_map::Entry, HashMap},
    ptr::{null, null_mut},
    time::Instant,
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::{
        LibraryLoader::GetModuleHandleW,
        Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION},
    },
    UI::{
        HiDpi::*,
        Input::KeyboardAndMouse::{ReleaseCapture, SetCapture},
        WindowsAndMessaging::*,
    },
};
mod worker;
pub use worker::Mini;

const REDRAW: u32 = WM_APP + 93;
pub const WIDTH: i32 = 364;
const COMPACT: i32 = 262;
const NARROW: i32 = 180;
const SMALL: i32 = 100;
const HOVER_TIMER: usize = 6;
pub fn title_theme(hwnd: HWND, light: bool) {
    use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
    let dark = (!light) as i32;
    unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
            (&dark as *const i32).cast(),
            4,
        );
    }
}

// Drawing and hit testing use exactly the same logical bounds at every DPI.
#[derive(Clone, Copy)]
struct Strip {
    width: i32,
    cover_x: i32,
    cover_size: i32,
    label_x: i32,
    // action, left, width
    controls: &'static [(i32, i32, i32)],
}
impl Strip {
    fn fit(w: i32, h: i32) -> Self {
        let logical = w * 42 / h.max(1);
        if logical <= (NARROW + SMALL) / 2 {
            return Self {
                width: SMALL,
                cover_x: 4,
                cover_size: 20,
                label_x: 28,
                controls: &[(5, 76, 24)],
            };
        }
        let (width, controls): (_, &[_]) = if logical > (WIDTH + COMPACT) / 2 {
            (
                WIDTH,
                &[(4, 191, 41), (5, 232, 50), (6, 283, 41), (7, 325, 34)],
            )
        } else if logical > (COMPACT + NARROW) / 2 {
            (COMPACT, &[(4, 150, 32), (5, 182, 42), (6, 224, 32)])
        } else {
            (NARROW, &[(5, 140, 38)])
        };
        Self {
            width,
            cover_x: 8,
            cover_size: 32,
            label_x: 49,
            controls,
        }
    }
    fn target(self, x: i32) -> i32 {
        match x {
            ..0 => 0,
            _ if x < self.cover_x - 2 => 1,
            _ if x < self.cover_x + self.cover_size + 3 => 2,
            _ if x < self.controls[0].1 => 3,
            _ => self
                .controls
                .iter()
                .find(|&&(_, start, len)| (start..start + len).contains(&x))
                .map_or(0, |v| v.0),
        }
    }
}
pub unsafe fn app_icon(size: i32) -> HICON {
    let h = LoadImageW(
        GetModuleHandleW(null()),
        32512usize as _,
        IMAGE_ICON,
        size,
        size,
        LR_SHARED,
    );
    if h.is_null() {
        LoadIconW(null_mut(), IDI_APPLICATION)
    } else {
        h
    }
}
#[derive(Default, Clone, PartialEq)]
pub struct Face {
    pub name: String,
    pub line: String,
    pub progress: Option<u16>,
    pub running: bool,
    pub liked: bool,
    pub volume: Option<u8>,
    pub light: bool,
    pub theme_color: ThemeColor,
}
impl Face {
    fn accent_bgr(&self) -> [u8; 3] {
        if self.theme_color == ThemeColor::default() {
            return if self.light {
                [163, 44, 104]
            } else {
                [255, 164, 197]
            };
        }
        // Match the desktop foreground tones even if Explorer and the app
        // use opposite light/dark modes. The DIB expects blue first.
        let [r, g, b] = self.theme_color.0.map(f32::from);
        let luma = 0.299 * r + 0.587 * g + 0.114 * b;
        let (base, scale) = if self.light {
            (0., 86. / luma.max(86.))
        } else {
            (255., 75. / (255. - luma).max(75.))
        };
        [b, g, r].map(|v| (base + (v - base) * scale).round() as u8)
    }
}
#[derive(Default)]
struct View {
    face: Face,
    img: Option<Cover>,
    floating: bool,
    hover: i32,
    zoom: f32,
    hover_tick: Option<Instant>,
    drag: Option<(POINT, POINT)>,
    locked: bool,
    opacity: u8,
    redraw_pending: bool,
}
thread_local! {static VIEW:RefCell<View>=RefCell::new(View::default());}
#[derive(Default)]
struct Fonts(Vec<(&'static str, i32, HFONT)>);
thread_local! { static FONTS: RefCell<Fonts> = RefCell::new(Fonts::default()); }
impl Fonts {
    unsafe fn get(&mut self, dc: HDC, name: &'static str, size: i32) -> HFONT {
        if let Some(entry) = self.0.iter().find(|p| p.0 == name && p.1 == size) {
            return entry.2;
        }
        let create = |face| {
            CreateFontW(
                -size,
                0,
                0,
                0,
                400,
                0,
                0,
                0,
                DEFAULT_CHARSET.into(),
                0,
                0,
                ANTIALIASED_QUALITY.into(),
                0,
                wide(face).as_ptr(),
            )
        };
        let mut font = create(name);
        if name == "Segoe Fluent Icons" {
            let old = SelectObject(dc, font);
            let mut face = [0u16; 64];
            GetTextFaceW(dc, face.len() as i32, face.as_mut_ptr());
            SelectObject(dc, old);
            if !face.starts_with(&wide(name)) {
                DeleteObject(font);
                font = create("Segoe MDL2 Assets");
            }
        }
        if self.0.len() == 24 {
            DeleteObject(self.0.remove(0).2);
        }
        self.0.push((name, size, font));
        font
    }
}
impl Drop for Fonts {
    fn drop(&mut self) {
        for (_, _, font) in self.0.drain(..) {
            unsafe {
                DeleteObject(font);
            }
        }
    }
}
pub fn window(title: &str, kind: usize, w: i32, h: i32) -> Result<HWND> {
    create_window(
        title,
        kind,
        (CW_USEDEFAULT, CW_USEDEFAULT, w, h),
        null_mut(),
    )
}

fn create_window(
    title: &str,
    kind: usize,
    bounds: (i32, i32, i32, i32),
    owner: HWND,
) -> Result<HWND> {
    unsafe {
        let (x, y, w, h) = bounds;
        let inst = GetModuleHandleW(null());
        let name = if kind == 1 {
            wide("RMusicMini")
        } else {
            wide(&format!("RMusic{kind}"))
        };
        let wc = WNDCLASSW {
            lpfnWndProc: Some(proc),
            lpszClassName: name.as_ptr(),
            hInstance: inst,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hIcon: app_icon(GetSystemMetrics(SM_CXICON)),
            ..Default::default()
        };
        RegisterClassW(&wc);
        let (style, extra) = if kind == 1 {
            (
                WS_POPUP,
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED,
            )
        } else {
            (WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN, WS_EX_APPWINDOW)
        };
        let hwnd = CreateWindowExW(
            extra,
            name.as_ptr(),
            wide(title).as_ptr(),
            style,
            x,
            y,
            w,
            h,
            owner,
            null_mut(),
            inst,
            null(),
        );
        ensure!(
            !hwnd.is_null(),
            crate::i18n::tr("无法创建 Windows 窗口", "Cannot create the Windows window")
        );
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, kind as isize);
        SendMessageW(
            hwnd,
            WM_SETICON,
            ICON_SMALL as usize,
            app_icon(GetSystemMetrics(SM_CXSMICON)) as isize,
        );
        Ok(hwnd)
    }
}
pub unsafe fn rect(h: HWND) -> RECT {
    let mut r = RECT::default();
    GetWindowRect(h, &mut r);
    r
}
unsafe fn taskbar(mon: HMONITOR) -> Option<(HWND, RECT)> {
    for class in ["Shell_TrayWnd", "Shell_SecondaryTrayWnd"] {
        let mut h = null_mut();
        loop {
            h = FindWindowExW(null_mut(), h, wide(class).as_ptr(), null());
            if h.is_null() {
                break;
            }
            if MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) == mon {
                let mut r = rect(h);
                let notify = FindWindowExW(h, null_mut(), wide("TrayNotifyWnd").as_ptr(), null());
                let nx = if notify.is_null() {
                    0
                } else {
                    rect(notify).left
                };
                r.right = if nx > r.left + 200 && nx < r.right {
                    nx - 10
                } else {
                    r.right - if class == "Shell_TrayWnd" { 345 } else { 132 }
                };
                return Some((h, r));
            }
        }
    }
    None
}
fn anchored(mode: &str, bar: RECT, w: i32, h: i32) -> (i32, i32) {
    (
        if mode == "left" {
            bar.left + 12
        } else {
            bar.right - w
        },
        bar.top + (bar.bottom - bar.top - h) / 2,
    )
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Placement {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    // Only attach when the strip is actually inside the taskbar.
    owner: usize,
    top: bool,
}

fn shell_surface(class: &str, process: &str) -> bool {
    matches!(
        class,
        "Progman"
            | "WorkerW"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "ControlCenterWindow"
            | "XamlExplorerHostIslandWindow"
            | "TopLevelWindowForOverflowXamlIsland"
            | "NotifyIconOverflowWindow"
            | "ForegroundStaging"
    ) || [
        "ShellHost.exe",
        "ShellExperienceHost.exe",
        "StartMenuExperienceHost.exe",
        "SearchHost.exe",
    ]
    .iter()
    .any(|name| process.eq_ignore_ascii_case(name))
}

// Only look up a process for a potential full-screen window. The CoreWindow
// class is shared by system flyouts and legitimate full-screen UWP apps.
unsafe fn foreground_exe(h: HWND) -> String {
    let mut id = 0;
    GetWindowThreadProcessId(h, &mut id);
    let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id);
    if process.is_null() {
        return String::new();
    }
    let mut path = [0u16; 512];
    let mut n = path.len() as u32;
    let ok = QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut n);
    CloseHandle(process);
    if ok == 0 {
        return String::new();
    }
    let file = path[..n as usize]
        .rsplit(|&ch| ch == b'\\' as u16)
        .next()
        .unwrap_or_default();
    String::from_utf16_lossy(file)
}

fn covers(a: RECT, screen: RECT) -> bool {
    a.left <= screen.left
        && a.top <= screen.top
        && a.right >= screen.right
        && a.bottom >= screen.bottom
}

unsafe fn fullscreen(screen: RECT) -> bool {
    let fg = GetForegroundWindow();
    if fg.is_null()
        || fg == GetShellWindow()
        || IsWindowVisible(fg) == 0
        || IsIconic(fg) != 0
        || IsZoomed(fg) != 0
        || !covers(rect(fg), screen)
        || crate::layout::cloaked(fg)
    {
        return false;
    }
    let mut name = [0u16; 96];
    let n = GetClassNameW(fg, name.as_mut_ptr(), name.len() as i32);
    let class = String::from_utf16_lossy(&name[..n as usize]);
    !shell_surface(&class, &foreground_exe(fg))
}

// Geometry, foreground queries and UIA refreshes stay off the owner-linked
// input queue. The drawing thread receives only the resulting coordinates.
unsafe fn placement(s: &Settings) -> Option<Placement> {
    let mon = MonitorFromPoint(POINT { x: s.x, y: s.y }, MONITOR_DEFAULTTONEAREST);
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    GetMonitorInfoW(mon, &mut info);
    let r = info.rcMonitor;
    let work = info.rcWork;
    if s.auto_hide && fullscreen(r) {
        return None;
    }
    let mut dpi = 96;
    let mut dy = 96;
    let _ = GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dpi, &mut dy);
    let scale = |v: i32| v * dpi.clamp(72, 480) as i32 / 96;
    let w = scale(WIDTH);
    let h = scale(42);
    let bar = taskbar(mon);
    let docked = s.dock != "float";
    let mut owner = 0;
    let (x, y, w) = if let Some((handle, b)) = bar.filter(|_| docked) {
        if b.top > r.bottom - 8 || b.bottom < r.top + 8 || b.bottom - b.top < 8 {
            return None;
        }
        let (fallback, y) = anchored(&s.dock, b, w, h);
        let widths = [w, scale(COMPACT), scale(NARROW), scale(SMALL)];
        match crate::layout::position(
            handle as usize,
            b.left + 12,
            b.right,
            &widths,
            s.dock == "left",
        ) {
            crate::layout::Space::Measuring => return None,
            crate::layout::Space::Inside(x, width) => {
                owner = handle as usize;
                (x, y, width)
            }
            crate::layout::Space::Above => (
                fallback.clamp(r.left, (r.right - w).max(r.left)),
                (b.top - h - 6).clamp(work.top, (work.bottom - h).max(work.top)),
                w,
            ),
        }
    } else {
        (
            s.x.clamp(work.left, (work.right - w).max(work.left)),
            s.y.clamp(work.top, (work.bottom - h).max(work.top)),
            w,
        )
    };
    Some(Placement {
        x,
        y,
        w,
        h,
        owner,
        top: docked || s.pinned,
    })
}

pub fn finish_move(p: POINT, x: i32, y: i32) -> (&'static str, i32, i32) {
    unsafe {
        let mon = MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        GetMonitorInfoW(mon, &mut info);
        if let Some((_, b)) = taskbar(mon) {
            if p.y >= b.top - 8 && p.y <= b.bottom + 8 {
                return (
                    if p.x < (info.rcMonitor.left + info.rcMonitor.right) / 2 {
                        "left"
                    } else {
                        "right"
                    },
                    p.x,
                    p.y,
                );
            }
        }
        ("float", x, y)
    }
}
impl View {
    fn redraw(&mut self, hwnd: HWND) {
        if !self.redraw_pending {
            self.redraw_pending = unsafe { PostMessageW(hwnd, REDRAW, 0, 0) != 0 };
        }
    }
}
unsafe fn set_hover(h: HWND, target: i32) {
    VIEW.with(|v| {
        let mut v = v.borrow_mut();
        if v.hover == target {
            return;
        }
        if v.hover == 2 || target == 2 {
            v.hover_tick = Some(Instant::now());
            SetTimer(h, HOVER_TIMER, 16, None);
        }
        v.hover = target;
        v.redraw(h);
    });
}
unsafe fn animate_hover(h: HWND) {
    VIEW.with(|v| {
        let mut v = v.borrow_mut();
        let Some(last) = v.hover_tick else { return };
        let now = Instant::now();
        let step = (now - last).as_secs_f32() / 0.16;
        v.zoom = if v.hover == 2 {
            (v.zoom + step).min(1.0)
        } else {
            (v.zoom - step).max(0.0)
        };
        if v.zoom == 0.0 || v.zoom == 1.0 {
            v.hover_tick = None;
            KillTimer(h, HOVER_TIMER);
        } else {
            v.hover_tick = Some(now);
        }
        v.redraw(h);
    });
}
// Signed distance to the inside of a rounded rectangle, in physical pixels.
fn inset(x: f32, y: f32, w: f32, h: f32, radius: f32) -> f32 {
    let dx = x.min(w - x);
    let dy = y.min(h - y);
    if dx >= radius || dy >= radius {
        dx.min(dy)
    } else {
        radius - ((radius - dx).powi(2) + (radius - dy).powi(2)).sqrt()
    }
}

fn floating_glass(w: i32, h: i32, light: bool) -> Vec<[u8; 4]> {
    let mut glass = Vec::with_capacity((w * h) as usize);
    let scale = h as f32 / 42.;
    // BGRA. A cool tint, top reflection and thin rim stay legible over
    // arbitrary wallpaper without sampling the desktop or invoking DWM.
    let (top, bottom, rim) = if light {
        ([255., 249., 249.], [255., 234., 231.], [214., 185., 179.])
    } else {
        ([79., 57., 56.], [49., 32., 33.], [232., 211., 207.])
    };
    for row in 0..h {
        let y = row as f32 + 0.5;
        let t = y / h as f32;
        for col in 0..w {
            let x = col as f32 + 0.5;
            let edge = inset(x, y, w as f32, h as f32, 14. * scale);
            let alpha = (edge + 0.5).clamp(0., 1.) * 232.;
            let stroke = (scale + 0.5 - edge).clamp(0., 1.);
            let shine = stroke * if light { 0.54 } else { 0.35 - 0.24 * t };
            let mut bg = [0, 0, 0, alpha.round() as u8];
            for c in 0..3 {
                let base = top[c] + (bottom[c] - top[c]) * t;
                bg[c] = ((base + (rim[c] - base) * shine) * alpha / 255.).round() as u8;
            }
            glass.push(bg);
        }
    }
    glass
}

// Keep only the two current lines. Scrolling and progress recolor the same
// coverage mask, so moving the accent boundary cannot change stem weight.
struct LabelMask {
    text: String,
    max_width: i32,
    mask: image::GrayImage,
}

struct Surface {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    w: i32,
    h: i32,
    icons: IconMasks,
    labels: [Option<LabelMask>; 2],
    glass: Option<(bool, Vec<[u8; 4]>)>,
}
// A surface has a fixed layout and DPI, so each glyph needs only one mask.
type IconMasks = HashMap<&'static str, image::GrayImage>;
thread_local! { static SURFACE: RefCell<Option<Surface>> = const { RefCell::new(None) }; }
impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}
impl Surface {
    unsafe fn new(w: i32, h: i32) -> Result<Self> {
        ensure!(
            w > 0 && h > 0,
            crate::i18n::tr("迷你播放器尺寸无效", "Invalid mini player size")
        );
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let dc = CreateCompatibleDC(null_mut());
        ensure!(
            !dc.is_null(),
            crate::i18n::tr(
                "无法创建迷你播放器绘图环境",
                "Cannot create the mini player drawing context"
            )
        );
        let mut bits = null_mut();
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if bitmap.is_null() {
            DeleteDC(dc);
            anyhow::bail!(crate::i18n::tr(
                "无法创建迷你播放器位图",
                "Cannot create the mini player bitmap"
            ));
        }
        let old = SelectObject(dc, bitmap);
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, 0x00ffffff);
        Ok(Self {
            dc,
            bitmap,
            old,
            bits: bits.cast(),
            w,
            h,
            icons: IconMasks::new(),
            labels: [None, None],
            glass: None,
        })
    }
    fn pixels(&mut self) -> &mut [u8] {
        self.layers().0
    }
    fn layers(&mut self) -> (&mut [u8], &mut IconMasks, &mut [Option<LabelMask>; 2]) {
        // The selected 32-bit DIB has no row padding. Flush queued GDI writes
        // before the CPU or GDI+ touches its backing storage.
        unsafe {
            GdiFlush();
            let bytes =
                std::slice::from_raw_parts_mut(self.bits, self.w as usize * self.h as usize * 4);
            (bytes, &mut self.icons, &mut self.labels)
        }
    }
    fn add_glass(&mut self, light: bool) {
        // The DIB and its backdrop have the same lifetime and DPI. Composite
        // behind the finished premultiplied glyphs, cover and hover mask.
        let (_, glass) = self
            .glass
            .take()
            .filter(|(theme, _)| *theme == light)
            .unwrap_or_else(|| (light, floating_glass(self.w, self.h, light)));
        for (pixel, bg) in self.pixels().as_chunks_mut::<4>().0.iter_mut().zip(&glass) {
            match pixel[3] {
                0 => pixel.copy_from_slice(bg),
                255 => {}
                a => {
                    for (c, &back) in pixel.iter_mut().zip(bg) {
                        *c += ((back as u16 * (255 - a as u16) + 127) / 255) as u8;
                    }
                }
            }
        }
        self.glass = Some((light, glass));
    }
    // Average the coverage of each supersampled pixel block. The layered window
    // needs one alpha value per pixel, independent of the taskbar background.
    fn coverage(&mut self, scale: i32) -> image::GrayImage {
        let (w, h) = (self.w as u32, self.h as u32);
        let pixels = self.pixels();
        let mask = image::GrayImage::from_fn(w, h, |x, y| {
            image::Luma([pixels[((y * w + x) * 4) as usize]])
        });
        image::imageops::thumbnail(&mask, w / scale as u32, h / scale as u32)
    }
    unsafe fn render_icon(glyph: &str, size: i32) -> Result<image::GrayImage> {
        const SCALE: i32 = 4;
        let side = size + 4;
        let hi = side * SCALE;
        let mut temp = Self::new(hi, hi)?;
        temp.pixels().fill(0);
        let font = FONTS.with(|fonts| {
            fonts
                .borrow_mut()
                .get(temp.dc, "Segoe Fluent Icons", size * SCALE)
        });
        let old = SelectObject(temp.dc, font);
        let mut area = RECT {
            right: hi,
            bottom: hi,
            ..Default::default()
        };
        DrawTextW(
            temp.dc,
            wide(glyph).as_mut_ptr(),
            -1,
            &mut area,
            DT_SINGLELINE | DT_CENTER | DT_VCENTER | DT_NOPREFIX,
        );
        SelectObject(temp.dc, old);
        Ok(temp.coverage(SCALE))
    }
    // Direct 11/12 px GDI rendering snaps individual CJK strokes to the pixel
    // grid. Rasterize larger outlines and use area coverage on the alpha layer.
    unsafe fn render_label(
        dc: HDC,
        text: &str,
        size: i32,
        max_width: i32,
        height: i32,
    ) -> Result<LabelMask> {
        const SCALE: i32 = 4;
        let font = FONTS.with(|fonts| {
            fonts
                .borrow_mut()
                .get(dc, "Microsoft YaHei UI", size * SCALE)
        });
        let mut chars = wide(text);
        let mut extent = SIZE::default();
        let old = SelectObject(dc, font);
        GetTextExtentPoint32W(dc, chars.as_ptr(), chars.len() as i32 - 1, &mut extent);
        SelectObject(dc, old);
        let width = ((extent.cx + SCALE - 1) / SCALE).clamp(1, max_width);
        let mut temp = Self::new(width * SCALE, height * SCALE)?;
        temp.pixels().fill(0);
        let old = SelectObject(temp.dc, font);
        let mut area = RECT {
            right: temp.w,
            bottom: temp.h,
            ..Default::default()
        };
        DrawTextW(
            temp.dc,
            chars.as_mut_ptr(),
            -1,
            &mut area,
            DT_SINGLELINE | DT_NOPREFIX | DT_VCENTER | DT_END_ELLIPSIS,
        );
        SelectObject(temp.dc, old);
        let mut mask = temp.coverage(SCALE);
        // Compensate for contrast lost at small sizes without thickening
        // opaque strokes or adding a halo to fully transparent pixels.
        if size <= 16 {
            for a in mask.as_mut() {
                *a += (u16::from(*a) * u16::from(255 - *a) / 850) as u8;
            }
        }
        Ok(LabelMask {
            text: text.into(),
            max_width,
            mask,
        })
    }
    unsafe fn draw(&mut self, v: &View) {
        let (dc, w, ht) = (self.dc, self.w, self.h);
        self.pixels().fill(0);
        let strip = Strip::fit(w, ht);
        let d = |v: i32| v * w / strip.width;
        let f = &v.face;
        let controls_x = strip.controls[0].1;
        let label_end = controls_x - if f.volume.is_some() { 14 } else { 1 };
        // BGR colors for a light or dark taskbar.
        let accent = f.accent_bgr();
        let (ink, muted) = if f.light {
            ([42, 34, 31], [78, 69, 66])
        } else {
            ([255, 253, 252], [226, 219, 216])
        };
        let (pixels, icons, labels) = self.layers();
        let stride = w as usize * 4;
        let tint = |pixel: &mut [u8], alpha: u8, color: [u8; 3]| {
            pixel[3] = alpha;
            for c in 0..3 {
                pixel[c] = ((color[c] as u16 * alpha as u16 + 127) / 255) as u8;
            }
        };
        let left = d(strip.label_x);
        let available = d(label_end) - left;
        let lines = [
            (&f.name, 11, 4, 20, muted, None),
            (&f.line, 12, 20, 38, ink, f.progress),
        ];
        for (slot, (text, size, top, bottom, color, progress)) in labels.iter_mut().zip(lines) {
            if text.is_empty() || available <= 0 {
                continue;
            }
            let top = d(top);
            let height = d(bottom).min(ht) - top;
            // Bound memory even for malformed multi-megabyte LRC lines.
            let text = &text[..text.floor_char_boundary(2048.min(text.len()))];
            let max_width = if progress.is_some() { 4096 } else { available };
            if slot
                .as_ref()
                .is_none_or(|label| label.text != text || label.max_width != max_width)
            {
                *slot = Self::render_label(dc, text, d(size), max_width, height).ok();
            }
            let Some(label) = slot else { continue };
            let width = label.mask.width() as usize;
            let visible = width.min(available as usize);
            let fill = usize::from(progress.unwrap_or(0).min(1000));
            let offset = (width - visible) * fill / 1000;
            let split = width * fill / 1000;
            // Feather only a clipped edge of a scrolling line. Keep the first
            // and last characters at full opacity when they fit at that end.
            let fade = d(6).max(1) as usize;
            let hidden_end = width - visible - offset;
            for (y, row) in label.mask.as_raw().chunks_exact(width).enumerate() {
                let start = (top as usize + y) * stride + left as usize * 4;
                for (x, &a) in row[offset..offset + visible].iter().enumerate() {
                    if a == 0 {
                        continue;
                    }
                    let edge = if offset > 0 && x < fade {
                        x + 1
                    } else if hidden_end > 0 && visible - x < fade {
                        visible - x
                    } else {
                        fade
                    };
                    let i = start + x * 4;
                    tint(
                        &mut pixels[i..i + 4],
                        (a as usize * edge / fade) as u8,
                        if x + offset < split { accent } else { color },
                    );
                }
            }
        }
        if let Some(volume) = f.volume {
            // Reserve the same gutter on both text lines. The controls and
            // drag bounds never move, including on a 100 px taskbar strip.
            let left = d(controls_x - 10);
            let width = (d(controls_x - 5) - left).max(1);
            let top = ht / 6;
            let height = ht - 2 * top;
            let empty = height as f32 * (1. - f32::from(volume.min(100)) / 100.);
            for y in 0..height {
                let fill = (y as f32 + 1. - empty).clamp(0., 1.);
                let color = if fill > 0. { accent } else { ink };
                for x in 0..width {
                    let dist = inset(
                        x as f32 + 0.5,
                        y as f32 + 0.5,
                        width as f32,
                        height as f32,
                        width as f32 / 2.,
                    );
                    let alpha = ((dist + 0.5).clamp(0., 1.) * (62. + 193. * fill)).round() as u8;
                    let i = (top + y) as usize * stride + (left + x) as usize * 4;
                    tint(&mut pixels[i..i + 4], alpha, color);
                }
            }
        }
        for &(i, x, len) in strip.controls {
            let glyph = match i {
                4 => "\u{e892}",
                5 => {
                    if f.running {
                        "\u{e769}"
                    } else {
                        "\u{e768}"
                    }
                }
                6 => "\u{e893}",
                _ => {
                    if f.liked {
                        "\u{eb52}"
                    } else {
                        "\u{eb51}"
                    }
                }
            };
            let col = if (f.liked && i == 7) || v.hover == i {
                accent
            } else {
                ink
            };
            let size = d(if i == 5 && strip.width != SMALL {
                18
            } else {
                15
            });
            let mask = match icons.entry(glyph) {
                Entry::Occupied(entry) => entry.into_mut(),
                Entry::Vacant(entry) => {
                    let Ok(mask) = Self::render_icon(glyph, size) else {
                        continue;
                    };
                    entry.insert(mask)
                }
            };
            let side = mask.width() as i32;
            let left = (d(x) + d(x + len) - side) / 2;
            let top = (ht - side) / 2;
            if left < 0 || top < 0 || left + side > w || top + side > ht {
                continue;
            }
            for (row, alpha) in mask.as_raw().chunks_exact(side as usize).enumerate() {
                let start = (top as usize + row) * stride + left as usize * 4;
                for (p, &a) in pixels[start..].as_chunks_mut::<4>().0.iter_mut().zip(alpha) {
                    tint(p, a, col);
                }
            }
        }
        let size = d(strip.cover_size);
        let zoom = 1.0 - (1.0 - v.zoom).powi(3);
        artwork::draw(
            pixels,
            w,
            v.img.as_ref(),
            d(strip.cover_x),
            (ht - size) / 2,
            size,
            zoom,
        );

        if v.floating {
            self.add_glass(f.light);
            return;
        }

        // Windows passes fully transparent pixels through to Explorer. Keep
        // only the interior hit areas draggable/clickable between glyphs.
        let hit = if v.opacity < 50 { 2 } else { 1 };
        let blank = if f.light { [hit; 4] } else { [0, 0, 0, hit] };
        let margin = d(4).max(1) as usize;
        let (_, x, len) = strip.controls.last().unwrap();
        for row in pixels
            .chunks_exact_mut(stride)
            .take((ht as usize).saturating_sub(margin))
            .skip(margin)
        {
            for p in row[..d(x + len) as usize * 4].as_chunks_mut::<4>().0 {
                if p[3] == 0 {
                    p.copy_from_slice(&blank);
                }
            }
        }
    }
}
unsafe fn paint(h: HWND) -> Result<u8> {
    let mut r = RECT::default();
    GetClientRect(h, &mut r);
    let (w, ht) = (r.right, r.bottom);
    SURFACE.with(|slot| {
        let mut slot = slot.borrow_mut();
        if slot.as_ref().is_none_or(|s| s.w != w || s.h != ht) {
            *slot = Some(Surface::new(w, ht)?);
        }
        let surface = slot.as_mut().unwrap();
        let opacity = VIEW.with(|v| {
            let v = v.borrow();
            surface.draw(&v);
            v.opacity
        });
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: (opacity.clamp(45, 100) as u32 * 255 / 100) as u8,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        ensure!(
            UpdateLayeredWindow(
                h,
                null_mut(),
                null(),
                &SIZE { cx: w, cy: ht },
                surface.dc,
                &POINT::default(),
                0,
                &blend,
                ULW_ALPHA,
            ) != 0,
            crate::i18n::tr("无法更新迷你播放器画面", "Cannot refresh the mini player")
        );
        Ok(blend.SourceConstantAlpha)
    })
}
unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let kind = GetWindowLongPtrW(h, GWLP_USERDATA);
    if kind == 0 {
        return DefWindowProcW(h, msg, w, l);
    }
    if msg == WM_CLOSE {
        post(Event::Close(kind));
        return 0;
    }
    if kind != 1 {
        match msg {
            WM_MOVE if kind == 2 => {
                post(Event::WindowMoved);
                return 0;
            }
            WM_SIZE if kind == 2 && w == SIZE_MINIMIZED as usize => {
                post(Event::Close(2));
                return 0;
            }
            WM_SIZE => {
                post(Event::Resize(kind));
                return 0;
            }
            WM_GETMINMAXINFO => {
                let m = &mut *(l as *mut MINMAXINFO);
                let dpi = GetDpiForWindow(h).max(96) as i32;
                m.ptMinTrackSize = POINT {
                    x: (if kind == 2 { 875 } else { 550 }) * dpi / 96,
                    y: 610 * dpi / 96,
                };
                return 0;
            }
            WM_DPICHANGED => {
                let r = *(l as *const RECT);
                SetWindowPos(
                    h,
                    null_mut(),
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                return 0;
            }
            _ => return DefWindowProcW(h, msg, w, l),
        }
    }
    let hit = || {
        let r = rect(h);
        let w = (r.right - r.left).max(1);
        let strip = Strip::fit(w, r.bottom - r.top);
        strip.target((l as i16 as i32) * strip.width / w)
    };
    let point = || {
        let mut p = POINT::default();
        GetCursorPos(&mut p);
        p
    };
    match msg {
        REDRAW => {
            VIEW.with(|v| v.borrow_mut().redraw_pending = false);
            if IsWindowVisible(h) != 0 {
                let _ = paint(h);
            }
        }
        WM_ERASEBKGND => return 1,
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as isize,
        WM_LBUTTONDOWN => {
            let i = hit();
            if i == 1 || i == 3 {
                if !VIEW.with(|v| v.borrow().locked) {
                    let r = rect(h);
                    SetCapture(h);
                    VIEW.with(|v| {
                        v.borrow_mut().drag = Some((
                            point(),
                            POINT {
                                x: r.left,
                                y: r.top,
                            },
                        ))
                    });
                }
            } else if let Some(&name) =
                ["", "", "open", "", "prev", "toggle", "next", "like"].get(i as usize)
            {
                if !name.is_empty() {
                    post(Event::Action(name))
                }
            }
        }
        WM_MOUSEMOVE => {
            let drag = VIEW.with(|v| v.borrow().drag);
            if let Some((origin, pos)) = drag {
                let p = point();
                SetWindowPos(
                    h,
                    null_mut(),
                    pos.x + p.x - origin.x,
                    pos.y + p.y - origin.y,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER,
                );
            } else {
                let t = hit();
                SetCursor(LoadCursorW(
                    null_mut(),
                    match t {
                        0 => IDC_ARROW,
                        1 | 3 if VIEW.with(|v| v.borrow().locked) => IDC_ARROW,
                        1 | 3 => IDC_SIZEALL,
                        _ => IDC_HAND,
                    },
                ));
                set_hover(h, t);
                let mut track = windows_sys::Win32::UI::Input::KeyboardAndMouse::TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<
                        windows_sys::Win32::UI::Input::KeyboardAndMouse::TRACKMOUSEEVENT,
                    >() as u32,
                    dwFlags: 2,
                    hwndTrack: h,
                    dwHoverTime: 0,
                };
                windows_sys::Win32::UI::Input::KeyboardAndMouse::TrackMouseEvent(&mut track);
            }
        }
        0x02A3 => set_hover(h, 0),
        WM_SHOWWINDOW if w == 0 => {
            KillTimer(h, HOVER_TIMER);
            VIEW.with(|v| {
                let mut v = v.borrow_mut();
                v.hover = 0;
                v.hover_tick = None;
                v.zoom = 0.0;
            });
        }
        WM_LBUTTONUP => {
            if VIEW.with(|v| v.borrow_mut().drag.take().is_some()) {
                let cursor = point();
                ReleaseCapture();
                let r = rect(h);
                post(Event::Moved {
                    cursor,
                    left: r.left,
                    top: r.top,
                })
            }
        }
        WM_CAPTURECHANGED => {
            if VIEW.with(|v| v.borrow_mut().drag.take().is_some()) {
                post(Event::TaskbarChanged);
            }
        }
        WM_MOUSEWHEEL => post(Event::Action(if (w >> 16) as i16 > 0 {
            "up"
        } else {
            "down"
        })),
        WM_RBUTTONUP => post(Event::Action("menu")),
        WM_TIMER if w == HOVER_TIMER => animate_hover(h),
        WM_DPICHANGED => post(Event::TaskbarChanged),
        WM_NCDESTROY => {
            worker::window_destroyed(h);
            return DefWindowProcW(h, msg, w, l);
        }
        _ => return DefWindowProcW(h, msg, w, l),
    }
    0
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use windows_sys::Win32::Graphics::GdiPlus as gp;
    #[test]
    fn flyouts_do_not_hide_mini_or_exempt_fullscreen_apps() {
        assert!(shell_surface("ControlCenterWindow", ""));
        assert!(shell_surface(
            "Windows.UI.Core.CoreWindow",
            "ShellExperienceHost.exe"
        ));
        assert!(shell_surface("Windows.UI.Core.CoreWindow", "ShellHost.exe"));
        assert!(!shell_surface("Windows.UI.Core.CoreWindow", "Video.exe"));
        assert!(!shell_surface("Game", "game.exe"));
        let screen = RECT {
            left: -1920,
            top: 0,
            right: 0,
            bottom: 1080,
        };
        assert!(covers(screen, screen));
        assert!(!covers(
            RECT {
                bottom: 1032,
                ..screen
            },
            screen
        ));
        assert!(!covers(
            RECT {
                left: 0,
                right: 1920,
                ..screen
            },
            screen
        ));
    }
    #[test]
    fn theme_accent_uses_the_matching_background_tone_in_bgr_order() {
        let mut face = Face {
            theme_color: ThemeColor([8, 182, 171]),
            ..Default::default()
        };
        assert_eq!(face.accent_bgr(), [205, 212, 108]);
        face.theme_color = ThemeColor([0; 3]);
        assert_eq!(face.accent_bgr(), [180; 3]);
        face.light = true;
        face.theme_color = ThemeColor([255; 3]);
        assert_eq!(face.accent_bgr(), [86; 3]);
    }
    #[test]
    fn glass_has_clear_corners_and_translucent_fill() {
        let dark = floating_glass(WIDTH, 42, false);
        let light = floating_glass(WIDTH, 42, true);
        let center = WIDTH as usize * 21 + 182;
        assert!(dark[center][0] < light[center][0]);
        for pixels in [dark, light] {
            assert_eq!(pixels[0], [0; 4]);
            assert_eq!(pixels.last().unwrap(), &[0; 4]);
            assert!((200..255).contains(&pixels[center][3]));
            assert!(pixels.iter().all(|p| p[..3].iter().all(|&c| c <= p[3])));
        }
    }

    #[test]
    fn render_offscreen() {
        unsafe {
            let mut token = 0;
            let startup = gp::GdiplusStartupInput {
                GdiplusVersion: 1,
                ..Default::default()
            };
            assert_eq!(gp::GdiplusStartup(&mut token, &startup, null_mut()), 0);
            for light in [true, false] {
                let mut view = View {
                    face: Face {
                        name: "RMusic · 测试歌曲".into(),
                        line: "同步歌词显示测试".into(),
                        running: !light,
                        liked: !light,
                        light,
                        ..Default::default()
                    },
                    img: Cover::decode(crate::panel::COAST),
                    opacity: 100,
                    ..Default::default()
                };
                assert!(view.img.is_some());
                let render = |view: &mut View, width, progress| {
                    view.face.progress = progress;
                    let mut surface = Surface::new(width, 42).unwrap();
                    surface.draw(view);
                    surface.pixels().to_vec()
                };
                let full = Strip::fit(WIDTH, 42);
                for dpi in [96, 120, 144, 168, 192] {
                    for width in [WIDTH, COMPACT, NARROW, SMALL] {
                        let scale = |v| v * dpi / 96;
                        let (w, h) = (scale(width), scale(42));
                        let strip = Strip::fit(w, h);
                        assert_eq!(strip.width, width);
                        let mut surface = Surface::new(w, h).unwrap();
                        view.face.progress = Some(500);
                        surface.draw(&view);
                        let frame = surface.pixels();
                        let cover_top = (h - scale(strip.cover_size)) / 2;
                        let corner = ((cover_top * w + scale(strip.cover_x)) * 4 + 3) as usize;
                        assert!(frame[corner] <= 1, "square cover at {width}px, {dpi} dpi");
                        for &(_, x, len) in strip.controls {
                            assert!(
                                (scale(10)..scale(32)).any(|y| {
                                    (scale(x)..scale(x + len)).any(|x| {
                                        (16..240).contains(&frame[((y * w + x) * 4 + 3) as usize])
                                    })
                                }),
                                "jagged or missing control at {x}, {dpi} dpi"
                            );
                        }
                        assert!(
                            (scale(20)..scale(38)).any(|y| {
                                (scale(strip.label_x)..scale(strip.controls[0].1))
                                    .any(|x| frame[((y * w + x) * 4 + 3) as usize] > 100)
                            }),
                            "missing lyric at {width}px and {dpi} dpi"
                        );
                        for label in surface.labels.iter().flatten() {
                            let coverage = label.mask.as_raw();
                            let partial =
                                coverage.iter().filter(|&&a| (8..247).contains(&a)).count();
                            assert!(partial > 24, "missing text antialiasing at {dpi} dpi");
                        }
                        let normal = surface.pixels().to_vec();
                        let x = scale(strip.controls[0].1 - 8);
                        let start = scale(strip.controls[0].1);
                        for (volume, upper, lower) in
                            [(0, false, false), (50, false, true), (100, true, true)]
                        {
                            view.face.volume = Some(volume);
                            surface.draw(&view);
                            let frame = surface.pixels();
                            let filled = |y: i32| frame[((y * w + x) * 4 + 3) as usize] > 200;
                            assert_eq!(filled(h / 3), upper);
                            assert_eq!(filled(2 * h / 3), lower);
                            for y in 0..h {
                                let controls =
                                    ((y * w + start) * 4) as usize..((y + 1) * w * 4) as usize;
                                assert_eq!(&frame[controls.clone()], &normal[controls]);
                            }
                        }
                        view.face.volume = None;
                        surface.draw(&view);
                        assert_eq!(surface.pixels(), normal);
                    }
                }
                view.floating = true;
                view.face.volume = Some(65);
                let floating = render(&mut view, WIDTH, Some(500));
                assert_eq!(&floating[..4], &[0; 4]);
                assert!(floating[100 * 4 + 3] > 180);
                assert!(floating
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|p| p[..3].iter().all(|&c| c <= p[3])));
                if let Some(root) = std::env::var_os("RMUSIC_TEST_PREVIEW") {
                    for (style, data) in [
                        ("float", floating),
                        ("volume", {
                            view.floating = false;
                            render(&mut view, WIDTH, Some(500))
                        }),
                    ] {
                        let mut rgba = data;
                        for p in rgba.as_chunks_mut::<4>().0 {
                            p.swap(0, 2);
                            let alpha = u16::from(p[3]).max(1);
                            for c in &mut p[..3] {
                                *c = (u16::from(*c) * 255 / alpha) as u8;
                            }
                        }
                        image::save_buffer(
                            Path::new(&root).join(format!("mini-{light}-{style}.png")),
                            &rgba,
                            WIDTH as u32,
                            42,
                            image::ColorType::Rgba8,
                        )
                        .unwrap();
                    }
                }
                view.floating = false;
                view.face.volume = None;
                let half = render(&mut view, WIDTH, Some(500));
                let mut surface = Surface::new(WIDTH, 42).unwrap();
                surface.draw(&view);
                assert_eq!(surface.icons.len(), 4);
                view.hover = 5;
                surface.draw(&view);
                assert_eq!(surface.icons.len(), 4);
                assert_ne!(surface.pixels(), &half);
                assert!(surface
                    .pixels()
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(half.as_chunks::<4>().0)
                    .all(|(hovered, normal)| hovered[3] == normal[3]));
                view.hover = 0;
                view.face.running = !view.face.running;
                view.face.liked = !view.face.liked;
                surface.draw(&view);
                assert_eq!(surface.icons.len(), 6);
                assert_ne!(surface.pixels(), &half);
                view.face.running = !view.face.running;
                view.face.liked = !view.face.liked;
                surface.draw(&view);
                assert_eq!(surface.pixels(), &half);
                for progress in [0, 1000] {
                    let before_mask = surface.labels[1].as_ref().unwrap().mask.as_ptr();
                    view.face.progress = Some(progress);
                    surface.draw(&view);
                    assert_eq!(
                        surface.labels[1].as_ref().unwrap().mask.as_ptr(),
                        before_mask
                    );
                    let other = surface.pixels();
                    let mut changed = 0;
                    for (i, (before, after)) in other
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .zip(half.as_chunks::<4>().0)
                        .enumerate()
                    {
                        assert_eq!(before[3], after[3], "progress changed glyph coverage");
                        if before[..3] != after[..3] {
                            let x = i as i32 % WIDTH;
                            let y = i as i32 / WIDTH;
                            assert!((full.label_x..190).contains(&x) && (20..38).contains(&y));
                            changed += 1;
                        }
                    }
                    assert!(changed > 12, "lyric fill missing at {progress}");
                }
                for (width, style, zoom) in [
                    (WIDTH, "", 0.0),
                    (COMPACT, "-compact", 0.0),
                    (NARROW, "-narrow", 0.0),
                    (SMALL, "-small", 0.0),
                    (WIDTH, "-hover", 1.0),
                    (WIDTH, "-fallback", 0.0),
                    (WIDTH, "-fallback-hover", 1.0),
                ] {
                    if style == "-fallback" {
                        view.img = None;
                    }
                    view.zoom = zoom;
                    let strip = Strip::fit(width, 42);
                    let data = render(&mut view, width, Some(500));
                    let pixel = |x, y| {
                        let i = ((y * width + x) * 4) as usize;
                        &data[i..i + 4]
                    };
                    // The strip stays transparent. Only the cover has rounded edges.
                    for x in 0..width {
                        for y in [0, 1, 40, 41] {
                            assert_eq!(pixel(x, y), [0; 4]);
                        }
                    }
                    let top = (42 - strip.cover_size) / 2;
                    let size = strip.cover_size;
                    for (x, sx) in [(strip.cover_x, 1), (strip.cover_x + size - 1, -1)] {
                        for (y, sy) in [(top, 1), (top + size - 1, -1)] {
                            assert!(pixel(x, y)[3] <= 1, "square cover corner at {x},{y}");
                            assert!(pixel(x + 4 * sx, y + 4 * sy)[3] > 200);
                            assert!(
                                (0..4)
                                    .any(|dx| (0..4).any(|dy| (10..245)
                                        .contains(&pixel(x + dx * sx, y + dy * sy)[3]))),
                                "jagged cover corner at {x},{y}"
                            );
                        }
                    }
                    for &(_, x, len) in strip.controls {
                        assert_eq!(pixel(x + len / 2, 7)[3], 1);
                        assert!((12..30).any(|y| (x..x + len).any(|i| pixel(i, y)[3] > 80)));
                        assert!(
                            (12..30)
                                .any(|y| (x..x + len).any(|i| (16..240).contains(&pixel(i, y)[3]))),
                            "missing antialiasing at {x}"
                        );
                    }
                    for frame in [&data, &render(&mut view, width, None)] {
                        for (top, bottom) in [(4, 20), (20, 38)] {
                            let count = (top..bottom)
                                .flat_map(|y| {
                                    (strip.label_x..strip.controls[0].1)
                                        .map(move |x| (y * width + x) as usize)
                                })
                                .filter(|i| frame[i * 4 + 3] > 80)
                                .count();
                            assert!(count > 12, "missing text at {width}px, y={top}");
                        }
                        assert!(frame
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .all(|p| p[..3].iter().all(|&c| c <= p[3])));
                    }
                    if zoom == 1.0 {
                        let white = (11..31)
                            .flat_map(|y| (14..34).map(move |x| (x, y)))
                            .filter(|&(x, y)| pixel(x, y).iter().all(|&c| c > 215))
                            .count();
                        assert!(white > 10, "expand arrows missing");
                    }
                    if let Some(root) = std::env::var_os("RMUSIC_TEST_PREVIEW") {
                        let mut ppm = format!("P6\n{width} 42\n255\n").into_bytes();
                        let background = if light { 235 } else { 38 };
                        for px in data.as_chunks::<4>().0 {
                            let bg = ((255 - px[3]) as u16 * background / 255) as u8;
                            ppm.extend_from_slice(&[px[2] + bg, px[1] + bg, px[0] + bg]);
                        }
                        std::fs::write(
                            Path::new(&root).join(format!("mini-{light}{style}.ppm")),
                            ppm,
                        )
                        .unwrap();
                    }
                }
            }
            gp::GdiplusShutdown(token);
        }
    }
    #[test]
    fn dock_on_secondary() {
        let r = RECT {
            left: -1920,
            top: 1032,
            right: -240,
            bottom: 1080,
        };
        assert_eq!(anchored("left", r, 380, 42), (-1908, 1035));
        assert_eq!(anchored("right", r, 380, 42), (-620, 1035))
    }
    #[test]
    fn distinct_hit_zones() {
        let full = Strip::fit(WIDTH, 42);
        assert_eq!(
            [3, 30, 120, 215, 255, 303, 346, 362].map(|x| full.target(x)),
            [1, 2, 3, 4, 5, 6, 7, 0]
        );
        let compact = Strip::fit(COMPACT * 2, 84);
        assert_eq!(
            [30, 120, 165, 202, 240].map(|x| compact.target(x)),
            [2, 3, 4, 5, 6]
        );
        let narrow = Strip::fit(NARROW, 42);
        assert_eq!([30, 80, 153].map(|x| narrow.target(x)), [2, 3, 5]);
        let small = Strip::fit(SMALL, 42);
        assert_eq!([12, 44, 88].map(|x| small.target(x)), [2, 3, 5]);
    }
}
