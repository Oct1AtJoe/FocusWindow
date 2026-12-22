use super::*;
use client::Client;
use windows::core::{w as ws, Result};
use windows::Win32::Graphics::{
    Direct2D::{Common::*, *},
    DirectWrite::*,
    Dxgi::Common::*,
};
use windows_sys::Win32::UI::{
    Controls::{
        DRAWITEMSTRUCT, ODS_FOCUS, ODS_SELECTED, TOOLTIPS_CLASSW, TTF_IDISHWND, TTF_SUBCLASS,
        TTM_ADDTOOLW, TTM_UPDATETIPTEXTW, TTS_ALWAYSTIP, TTS_NOPREFIX, TTTOOLINFOW, WM_MOUSELEAVE,
    },
    Shell::{DefSubclassProc, SetWindowSubclass},
};

pub const LIST: usize = 101;
pub const LAUNCH: usize = 102;
pub const SCAN: usize = 103;
pub const MENU: usize = 104;
pub const NOTE: usize = 105;
pub const LOCATE: usize = 106;
pub const DOCK: usize = 107;
pub const POP: usize = 108;
pub const DOCK_ALL: usize = 109;
pub const TOGGLE_SIDE: usize = 111;
pub const MOVE: u32 = WM_APP + 3;
pub const SELECT: u32 = WM_APP + 4;
const BUTTONS: [(usize, &str); 9] = [
    (TOGGLE_SIDE, "折叠侧栏"),
    (DOCK_ALL, "一键接入"),
    (LAUNCH, "添加窗口"),
    (SCAN, "刷新"),
    (MENU, "设置"),
    (NOTE, "修改备注"),
    (LOCATE, "定位窗口"),
    (DOCK, "接入窗口"),
    (POP, "弹出窗口"),
];
pub const SIDE_OPEN: i32 = 214;
pub const SIDE_COLLAPSED: i32 = 68;
const BAR: i32 = 68;
const ODS_NOFOCUSRECT: u32 = 0x0200;
const D2DERR_RECREATE_TARGET: windows::core::HRESULT = windows::core::HRESULT(0x8899000Cu32 as i32);

pub fn side_width(collapsed: bool) -> i32 {
    if collapsed {
        SIDE_COLLAPSED
    } else {
        SIDE_OPEN
    }
}

pub fn item_height(collapsed: bool) -> i32 {
    if collapsed {
        60
    } else {
        72
    }
}

#[derive(Clone)]
pub struct ItemView {
    pub tint: u32,
    pub pid: u32,
    pub name: String,
    pub status: String,
    pub badge_text: String,
    pub embedded: bool,
    pub unread: bool,
    pub count: u32,
}

impl From<&Client> for ItemView {
    fn from(c: &Client) -> Self {
        let badge_text = c
            .note
            .trim()
            .chars()
            .next()
            .map(|ch| ch.to_ascii_uppercase().to_string())
            .unwrap_or_else(|| match c.kind {
                Kind::Qq => format!("Q{}", c.number),
                Kind::WeChat => format!("{:02}", c.number),
            });
        let state = if c.embedded.is_some() {
            "已接入"
        } else {
            "独立窗口"
        };
        Self {
            tint: match c.kind {
                Kind::Qq => 0x1167b1,
                Kind::WeChat => [0x11745e, 0x43649b, 0x785997, 0x9b562e][(c.number - 1) % 4],
            },
            pid: c.pid,
            name: c.name(),
            status: if c.note.is_empty() {
                state.to_owned()
            } else {
                format!("{} · {state}", c.kind.label())
            },
            badge_text,
            embedded: c.embedded.is_some(),
            unread: c.unread(),
            count: c.unread_count(),
        }
    }
}

pub fn colorref(rgb: u32) -> u32 {
    (rgb & 0xff00) | (rgb >> 16) | ((rgb & 0xff) << 16)
}

pub fn scale(n: i32, dpi: i32) -> i32 {
    (n * dpi + 48) / 96
}

pub unsafe fn rect(w: HWND) -> RECT {
    let mut r = RECT::default();
    GetClientRect(w, &mut r);
    r
}

pub unsafe fn redraw_row(list: HWND, i: usize) {
    let mut r = RECT::default();
    if SendMessageW(list, LB_GETITEMRECT, i, &mut r as *mut RECT as _) >= 0 {
        InvalidateRect(list, &r, 0);
    }
}

unsafe fn hit(list: HWND, lp: LPARAM) -> Option<usize> {
    let hit = SendMessageW(list, LB_ITEMFROMPOINT, 0, lp);
    let i = hit as u16 as usize;
    let mut r = RECT::default();
    if hit >> 16 == 0
        && SendMessageW(list, LB_GETITEMRECT, i, &mut r as *mut RECT as _) >= 0
        && ((lp >> 16) as i16 as i32) < r.bottom
    {
        Some(i)
    } else {
        None
    }
}

thread_local! {
    static DRAG:std::cell::Cell<Option<(usize,usize)>>=const{std::cell::Cell::new(None)};
    static KEYBOARD_FOCUS:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};
}

pub fn set_keyboard_focus(on: bool) {
    KEYBOARD_FOCUS.set(on);
}

unsafe extern "system" fn list_proc(
    w: HWND,
    m: u32,
    wp: usize,
    lp: isize,
    _: usize,
    _: usize,
) -> isize {
    let parent = GetParent(w);
    match m {
        WM_ERASEBKGND => {
            let brush = SendMessageW(parent, WM_CTLCOLORLISTBOX, wp, w as isize) as HBRUSH;
            if !brush.is_null() {
                // 只擦除最后一项下方的空白区域，绝不先擦已有账号项造成左侧栏闪烁。
                let mut r = rect(w);
                let count = SendMessageW(w, LB_GETCOUNT, 0, 0).max(0) as i32;
                let top_idx = SendMessageW(w, LB_GETTOPINDEX, 0, 0).max(0) as i32;
                let item_h = SendMessageW(w, LB_GETITEMHEIGHT, 0, 0).max(1) as i32;
                let used = (count - top_idx).max(0) * item_h;
                if used < r.bottom {
                    r.top = used;
                    FillRect(wp as HDC, &r, brush);
                }
                return 1;
            }
        }
        WM_LBUTTONDOWN => {
            set_keyboard_focus(false);
            SetFocus(w);
            if let Some(i) = hit(w, lp) {
                DRAG.set(Some((i, i)));
                SetCapture(w);
            }
            return 0;
        }
        WM_MOUSEMOVE if GetCapture() == w => {
            if let Some((start, last)) = DRAG.get() {
                if let Some(i) = hit(w, lp) {
                    if last != i {
                        DRAG.set(Some((start, i)));
                        redraw_row(w, last);
                        redraw_row(w, i);
                    }
                }
            }
            return 0;
        }
        WM_LBUTTONUP if GetCapture() == w => {
            let drag = DRAG.take();
            ReleaseCapture();
            if let Some((from, last)) = drag.filter(|(from, last)| from != last) {
                redraw_row(w, from);
                redraw_row(w, last);
            }
            if let (Some((from, _)), Some(to)) = (drag, hit(w, lp)) {
                SendMessageW(
                    parent,
                    if from == to { SELECT } else { MOVE },
                    from,
                    to as isize,
                );
            }
            return 0;
        }
        WM_CAPTURECHANGED => {
            if let Some((_, last)) = DRAG.take().filter(|(from, last)| from != last) {
                redraw_row(w, last);
            }
        }
        WM_LBUTTONDBLCLK => {
            if let Some(i) = hit(w, lp) {
                SendMessageW(parent, SELECT, i, 0);
                PostMessageW(parent, WM_COMMAND, DOCK, 0);
            }
            return 0;
        }
        WM_KEYDOWN
            if GetKeyState(VK_CONTROL as i32) < 0 && matches!(wp as u16, VK_UP | VK_DOWN) =>
        {
            let i = SendMessageW(w, LB_GETCURSEL, 0, 0);
            if i >= 0 {
                SendMessageW(
                    parent,
                    MOVE,
                    i as usize,
                    if wp == VK_UP as usize { i - 1 } else { i + 1 },
                );
            }
            return 0;
        }
        _ => (),
    }
    DefSubclassProc(w, m, wp, lp)
}

unsafe extern "system" fn button_proc(
    w: HWND,
    m: u32,
    wp: usize,
    lp: isize,
    _: usize,
    _: usize,
) -> isize {
    if m == WM_ERASEBKGND {
        return 1;
    }
    if matches!(m, WM_LBUTTONDOWN | WM_RBUTTONDOWN) {
        set_keyboard_focus(false);
    }
    if m == WM_MOUSEMOVE {
        let mut event = TRACKMOUSEEVENT {
            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
            dwFlags: TME_LEAVE,
            hwndTrack: w,
            dwHoverTime: 0,
        };
        TrackMouseEvent(&mut event);
    }
    if matches!(m, WM_MOUSEMOVE | WM_MOUSELEAVE) {
        InvalidateRect(w, null(), 0);
    }
    DefSubclassProc(w, m, wp, lp)
}

pub unsafe fn create(host: HWND) -> (HWND, HWND) {
    let base = WS_CHILD | WS_TABSTOP | WS_CLIPSIBLINGS;
    let module = GetModuleHandleW(null());
    let list = CreateWindowExW(
        0,
        w!("LISTBOX"),
        w!("应用窗口"),
        base | WS_VSCROLL
            | (LBS_NOTIFY | LBS_OWNERDRAWFIXED | LBS_HASSTRINGS | LBS_NOINTEGRALHEIGHT) as u32,
        0,
        0,
        0,
        0,
        host,
        LIST as _,
        module,
        null(),
    );
    SetWindowSubclass(list, Some(list_proc), 1, 0);
    for (id, label) in BUTTONS {
        let visible = if matches!(id, TOGGLE_SIDE | DOCK_ALL | LAUNCH | SCAN | MENU) {
            WS_VISIBLE
        } else {
            0
        };
        let btn = CreateWindowExW(
            0,
            w!("BUTTON"),
            wide(label).as_ptr(),
            base | visible | BS_OWNERDRAW as u32,
            0,
            0,
            0,
            0,
            host,
            id as _,
            module,
            null(),
        );
        SetWindowSubclass(btn, Some(button_proc), 1, 0);
    }
    let tip = CreateWindowExW(
        WS_EX_TOPMOST,
        TOOLTIPS_CLASSW,
        null(),
        WS_POPUP | TTS_ALWAYSTIP | TTS_NOPREFIX,
        CW_USEDEFAULT,
        CW_USEDEFAULT,
        CW_USEDEFAULT,
        CW_USEDEFAULT,
        host,
        null_mut(),
        module,
        null(),
    );
    if !tip.is_null() {
        for (id, label) in [
            (TOGGLE_SIDE, "折叠侧栏"),
            (DOCK_ALL, "一键接入"),
            (LAUNCH, "添加窗口"),
            (SCAN, "刷新"),
            (MENU, "设置"),
        ] {
            let btn = GetDlgItem(host, id as i32);
            if !btn.is_null() {
                let mut text = wide(label);
                let ti = TTTOOLINFOW {
                    cbSize: size_of::<TTTOOLINFOW>() as u32,
                    uFlags: TTF_IDISHWND | TTF_SUBCLASS,
                    hwnd: host,
                    uId: btn as usize,
                    lpszText: text.as_mut_ptr(),
                    ..Default::default()
                };
                SendMessageW(tip, TTM_ADDTOOLW, 0, (&ti as *const TTTOOLINFOW) as isize);
            }
        }
    }
    (list, tip)
}

pub unsafe fn update_tooltips(host: HWND, tip: HWND, collapsed: bool, pending_free: usize) {
    if tip.is_null() {
        return;
    }
    let dock_tip = if pending_free > 0 {
        format!("一键接入 ({pending_free})")
    } else {
        "一键接入".to_owned()
    };
    let toggle_tip = if collapsed {
        "展开侧栏"
    } else {
        "折叠侧栏"
    };
    for (id, label) in [
        (TOGGLE_SIDE, toggle_tip),
        (DOCK_ALL, dock_tip.as_str()),
        (LAUNCH, "添加窗口"),
        (SCAN, "刷新"),
        (MENU, "设置"),
    ] {
        let btn = GetDlgItem(host, id as i32);
        if !btn.is_null() {
            let mut text = wide(label);
            let ti = TTTOOLINFOW {
                cbSize: size_of::<TTTOOLINFOW>() as u32,
                uFlags: TTF_IDISHWND,
                hwnd: host,
                uId: btn as usize,
                lpszText: text.as_mut_ptr(),
                ..Default::default()
            };
            SendMessageW(
                tip,
                TTM_UPDATETIPTEXTW,
                0,
                (&ti as *const TTTOOLINFOW) as isize,
            );
        }
    }
}

pub unsafe fn redraw_controls(host: HWND, list: HWND) {
    InvalidateRect(host, null(), 0);
    InvalidateRect(list, null(), 0);
    for (id, _) in BUTTONS {
        let btn = GetDlgItem(host, id as i32);
        if !btn.is_null() && IsWindowVisible(btn) != 0 {
            InvalidateRect(btn, null(), 0);
        }
    }
}

pub unsafe fn embed_area(host: HWND, collapsed: bool) -> RECT {
    let r = rect(host);
    let dpi = GetDpiForWindow(host).max(96) as i32;
    RECT {
        left: scale(side_width(collapsed), dpi),
        top: scale(BAR, dpi),
        right: r.right,
        bottom: r.bottom,
    }
}

pub unsafe fn layout(host: HWND, current: Option<&Client>, collapsed: bool) -> RECT {
    let r = rect(host);
    let dpi = GetDpiForWindow(host).max(96) as i32;
    let px = |n| scale(n, dpi);
    let side_px = px(side_width(collapsed));
    let bar_px = px(BAR);
    let attached = current.is_some_and(|c| c.embedded.is_some());
    let free = current.is_some() && !attached;
    let list = GetDlgItem(host, LIST as i32);
    let has_clients = current.is_some();
    if !has_clients && GetFocus() == list {
        SetFocus(GetDlgItem(host, LAUNCH as i32));
    }
    EnableWindow(list, has_clients as i32);
    let height = px(item_height(collapsed)) as isize;
    if SendMessageW(list, LB_GETITEMHEIGHT, 0, 0) != height {
        SendMessageW(list, LB_SETITEMHEIGHT, 0, height);
    }
    let items: [(usize, i32, i32, i32, i32, bool); 10] = if collapsed {
        [
            (TOGGLE_SIDE, px(12), px(14), px(44), px(36), true),
            (
                LIST,
                px(6),
                px(60),
                (side_px - px(12)).max(0),
                (r.bottom - px(256)).max(0),
                has_clients,
            ),
            (DOCK_ALL, px(12), r.bottom - px(186), px(44), px(38), true),
            (LAUNCH, px(12), r.bottom - px(140), px(44), px(38), true),
            (SCAN, px(12), r.bottom - px(94), px(44), px(38), true),
            (MENU, px(12), r.bottom - px(48), px(44), px(38), true),
            (
                NOTE,
                r.right - px(220),
                px(14),
                px(94),
                px(40),
                current.is_some(),
            ),
            (LOCATE, r.right - px(114), px(14), px(94), px(40), free),
            (POP, r.right - px(114), px(14), px(94), px(40), attached),
            (
                DOCK,
                (side_px + r.right) / 2 - px(70),
                (bar_px + r.bottom) / 2 + px(58),
                px(140),
                px(42),
                free,
            ),
        ]
    } else {
        [
            (TOGGLE_SIDE, side_px - px(44), px(18), px(30), px(30), true),
            (
                LIST,
                px(8),
                px(64),
                (side_px - px(16)).max(0),
                (r.bottom - px(244)).max(0),
                has_clients,
            ),
            (
                DOCK_ALL,
                px(16),
                r.bottom - px(158),
                (side_px - px(32)).max(0),
                px(40),
                true,
            ),
            (
                LAUNCH,
                px(16),
                r.bottom - px(108),
                (side_px - px(32)).max(0),
                px(38),
                true,
            ),
            (SCAN, px(16), r.bottom - px(56), px(86), px(38), true),
            (
                MENU,
                side_px - px(102),
                r.bottom - px(56),
                px(86),
                px(38),
                true,
            ),
            (
                NOTE,
                r.right - px(220),
                px(14),
                px(94),
                px(40),
                current.is_some(),
            ),
            (LOCATE, r.right - px(114), px(14), px(94), px(40), free),
            (POP, r.right - px(114), px(14), px(94), px(40), attached),
            (
                DOCK,
                (side_px + r.right) / 2 - px(70),
                (bar_px + r.bottom) / 2 + px(58),
                px(140),
                px(42),
                free,
            ),
        ]
    };
    let mut hdwp = BeginDeferWindowPos(items.len() as i32);
    // 先隐藏不再可见的同位按钮，避免 LOCATE 与 POP 切换瞬间重叠。
    for (pass, want_visible) in [(0, false), (1, true)] {
        let _ = pass;
        for &(id, x, y, w, h, visible) in &items {
            if visible != want_visible {
                continue;
            }
            let control = GetDlgItem(host, id as i32);
            let flags = SWP_NOZORDER
                | SWP_NOACTIVATE
                | SWP_NOCOPYBITS
                | if visible {
                    SWP_SHOWWINDOW
                } else {
                    SWP_HIDEWINDOW | SWP_NOMOVE | SWP_NOSIZE
                };
            if !hdwp.is_null() {
                hdwp = DeferWindowPos(hdwp, control, null_mut(), x, y, w, h, flags);
            } else {
                SetWindowPos(control, null_mut(), x, y, w, h, flags);
            }
        }
    }
    if !hdwp.is_null() {
        EndDeferWindowPos(hdwp);
    }
    RECT {
        left: side_px,
        top: bar_px,
        right: r.right,
        bottom: r.bottom,
    }
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub side: u32,
    pub paper: u32,
    pub surface: u32,
    pub input: u32,
    pub hover: u32,
    pub ink: u32,
    pub muted: u32,
    pub line: u32,
    pub accent: u32,
    pub tint: u32,
    pub primary: u32,
    pub danger: u32,
    pub danger_bg: u32,
    pub track_off: u32,
}
pub fn palette(dark: bool) -> Palette {
    if dark {
        Palette {
            side: 0x1d242b,
            paper: 0x151b21,
            surface: 0x202831,
            input: 0x141a20,
            hover: 0x2a3540,
            ink: 0xf2f6fa,
            muted: 0x9aa8b5,
            line: 0x35404a,
            accent: 0x6fdfbd,
            tint: 0x183f39,
            primary: 0x08765d,
            danger: 0xf08390,
            danger_bg: 0x3a2329,
            track_off: 0x3c4956,
        }
    } else {
        Palette {
            side: 0xf0f4f7,
            paper: 0xffffff,
            surface: 0xffffff,
            input: 0xf5f8fa,
            hover: 0xedf2f6,
            ink: 0x172934,
            muted: 0x5c707e,
            line: 0xd8e1e8,
            accent: 0x057555,
            tint: 0xd4f1e6,
            primary: 0x047558,
            danger: 0xc82f46,
            danger_bg: 0xfdecef,
            track_off: 0xc7d2dc,
        }
    }
}

pub unsafe fn apply_rounded_window(w: HWND, dark: bool, p: Palette) {
    use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
    let dark_v = dark as i32;
    DwmSetWindowAttribute(w, 20, (&dark_v as *const i32).cast(), 4);
    let corner = 2i32; // DWMWCP_ROUND
    DwmSetWindowAttribute(w, 33, (&corner as *const i32).cast(), 4);
    let border = colorref(p.line);
    DwmSetWindowAttribute(w, 34, (&border as *const u32).cast(), 4);
}
fn color(value: u32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: ((value >> 16) & 255) as f32 / 255.,
        g: ((value >> 8) & 255) as f32 / 255.,
        b: (value & 255) as f32 / 255.,
        a: 1.,
    }
}

pub struct Canvas {
    factory: ID2D1Factory,
    write: IDWriteFactory,
    dc: ID2D1DCRenderTarget,
    brush: ID2D1SolidColorBrush,
    fonts: Vec<IDWriteTextFormat>,
    icon_font: IDWriteTextFormat,
    icon_font_sm: IDWriteTextFormat,
}
impl Canvas {
    unsafe fn create_target(
        factory: &ID2D1Factory,
    ) -> Result<(ID2D1DCRenderTarget, ID2D1SolidColorBrush)> {
        let target = D2D1_RENDER_TARGET_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_IGNORE,
            },
            ..Default::default()
        };
        let dc = factory.CreateDCRenderTarget(&target)?;
        let brush = dc.CreateSolidColorBrush(&color(0), None)?;
        Ok((dc, brush))
    }
    unsafe fn pick_icon_family(write: &IDWriteFactory) -> windows::core::PCWSTR {
        let mut collection = None;
        if write
            .GetSystemFontCollection(&mut collection, false)
            .is_ok()
        {
            if let Some(col) = collection {
                let mut idx = 0u32;
                let mut exists = windows::core::BOOL(0);
                if col
                    .FindFamilyName(ws!("Segoe Fluent Icons"), &mut idx, &mut exists)
                    .is_ok()
                    && exists.as_bool()
                {
                    return ws!("Segoe Fluent Icons");
                }
            }
        }
        ws!("Segoe MDL2 Assets")
    }
    pub unsafe fn new() -> Result<Self> {
        let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let (dc, brush) = Self::create_target(&factory)?;
        let write: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let mut fonts = vec![];
        for (size, bold, center) in [
            (12., false, false),
            (14., true, false),
            (18., true, false),
            (14., true, true),
            (22., true, true),
            (14., false, true),
            (12., true, true),
            (13.5, false, false),
            (16., true, false),
            (11.5, true, false),
            (10.5, true, true),
        ] {
            let font = write.CreateTextFormat(
                ws!("Microsoft YaHei UI"),
                None,
                if bold {
                    DWRITE_FONT_WEIGHT_SEMI_BOLD
                } else {
                    DWRITE_FONT_WEIGHT_NORMAL
                },
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                ws!("zh-CN"),
            )?;
            font.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            font.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            if center {
                font.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            }
            fonts.push(font);
        }
        let icon_family = Self::pick_icon_family(&write);
        let make_icon_font = |size: f32| -> Result<IDWriteTextFormat> {
            let f = write.CreateTextFormat(
                icon_family,
                None,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                ws!("en-US"),
            )?;
            f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            Ok(f)
        };
        let icon_font = make_icon_font(16.)?;
        let icon_font_sm = make_icon_font(14.)?;
        Ok(Self {
            factory,
            write,
            dc,
            brush,
            fonts,
            icon_font,
            icon_font_sm,
        })
    }
    unsafe fn begin(&self, dc: HDC, r: RECT, dpi: u32) -> bool {
        use windows::Win32::{Foundation::RECT as R, Graphics::Gdi::HDC as D};
        if r.right <= r.left || r.bottom <= r.top {
            return false;
        }
        if self
            .dc
            .BindDC(
                D(dc),
                &R {
                    left: r.left,
                    top: r.top,
                    right: r.right,
                    bottom: r.bottom,
                },
            )
            .is_err()
        {
            return false;
        }
        let dpi = dpi.max(96) as f32;
        self.dc.SetDpi(dpi, dpi);
        self.dc.BeginDraw();
        true
    }
    unsafe fn finish(&mut self, w: HWND) {
        if let Err(err) = self.dc.EndDraw(None, None) {
            if err.code() == D2DERR_RECREATE_TARGET {
                if let Ok((dc, brush)) = Self::create_target(&self.factory) {
                    self.dc = dc;
                    self.brush = brush;
                    InvalidateRect(w, null(), 0);
                }
            }
        }
    }
    unsafe fn fill(&self, box_: [f32; 4], radius: f32, rgb: u32) {
        let [x, y, w, h] = box_;
        self.brush.SetColor(&color(rgb));
        self.dc.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: x,
                    top: y,
                    right: x + w,
                    bottom: y + h,
                },
                radiusX: radius,
                radiusY: radius,
            },
            &self.brush,
        );
    }
    unsafe fn stroke(&self, box_: [f32; 4], radius: f32, width: f32, rgb: u32) {
        let [x, y, w, h] = box_;
        self.brush.SetColor(&color(rgb));
        self.dc.DrawRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: x,
                    top: y,
                    right: x + w,
                    bottom: y + h,
                },
                radiusX: radius,
                radiusY: radius,
            },
            &self.brush,
            width,
            None,
        );
    }
    unsafe fn dot(&self, cx: f32, cy: f32, radius: f32, rgb: u32) {
        self.fill(
            [cx - radius, cy - radius, radius * 2., radius * 2.],
            radius,
            rgb,
        );
    }
    unsafe fn text(&self, s: &str, box_: [f32; 4], font: usize, rgb: u32) {
        let [x, y, w, h] = box_;
        self.brush.SetColor(&color(rgb));
        self.dc.DrawText(
            &s.encode_utf16().collect::<Vec<_>>(),
            &self.fonts[font],
            &D2D_RECT_F {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            },
            &self.brush,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );
    }
    unsafe fn measure_text(&self, s: &str, font: usize) -> f32 {
        let utf16: Vec<u16> = s.encode_utf16().collect();
        if let Ok(layout) = self
            .write
            .CreateTextLayout(&utf16, &self.fonts[font], 1000., 100.)
        {
            let mut m = DWRITE_TEXT_METRICS::default();
            if layout.GetMetrics(&mut m).is_ok() {
                return m.widthIncludingTrailingWhitespace;
            }
        }
        (s.chars().count() as f32) * 12.
    }
    unsafe fn icon(&self, glyph: &str, box_: [f32; 4], small: bool, rgb: u32) {
        let [x, y, w, h] = box_;
        self.brush.SetColor(&color(rgb));
        self.dc.DrawText(
            &glyph.encode_utf16().collect::<Vec<_>>(),
            if small {
                &self.icon_font_sm
            } else {
                &self.icon_font
            },
            &D2D_RECT_F {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            },
            &self.brush,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );
    }
    pub unsafe fn paint(
        &mut self,
        host: HWND,
        dc: HDC,
        p: Palette,
        items: &[ItemView],
        current: Option<&ItemView>,
        collapsed: bool,
    ) {
        let r = rect(host);
        let dpi = GetDpiForWindow(host).max(96);
        if !self.begin(dc, r, dpi) {
            return;
        }
        let scale_dip = 96.0 / dpi as f32;
        let (w, h) = (r.right as f32 * scale_dip, r.bottom as f32 * scale_dip);
        let side = side_width(collapsed) as f32;
        let bar = BAR as f32;
        self.dc.Clear(Some(&color(p.paper)));
        self.fill([0., 0., side, h + 1.], 0., p.side);
        self.fill([side - 1., 0., 1., h + 1.], 0., p.line);
        if collapsed {
            self.fill([14., h - 196., side - 28., 1.], 0., p.line);
        } else {
            self.text("应用窗口", [18., 12., 104., 42.], 2, p.ink);
            self.text(&items.len().to_string(), [120., 14., 32., 38.], 3, p.muted);
            self.fill([16., h - 172., side - 32., 1.], 0., p.line);
        }
        if let Some(c) = current {
            self.text(
                &c.name,
                [side + 20., 8., (w - side - 254.).max(0.), 28.],
                2,
                p.ink,
            );
            self.text(
                &format!("{}   ·   PID {}", c.status, c.pid),
                [side + 21., 36., 300., 22.],
                0,
                p.muted,
            );
            self.fill([side, bar - 1., (w - side).max(0.), 1.], 0., p.line);
        }
        if current.is_none_or(|c| !c.embedded) {
            let x = (w + side) / 2.;
            let y = if current.is_none() {
                h / 2.
            } else {
                (h + bar) / 2.
            };
            self.fill([x - 47., y - 105., 76., 55.], 10., p.tint);
            self.fill([x - 29., y - 89., 76., 55.], 10., p.primary);
            self.fill([x - 15., y - 73., 48., 5.], 2., 0xffffff);
            self.fill([x - 15., y - 60., 28., 5.], 2., 0xffffff);
            let (title, sub) = if current.is_none() {
                (
                    "等待微信或 QQ 窗口",
                    "点左下角「添加窗口」启动应用，登录后可单独接入或「一键接入」。",
                )
            } else {
                (
                    "接入这个窗口？",
                    "点下方「接入窗口」单独接入，或点左侧「一键接入」接入全部窗口。",
                )
            };
            self.text(title, [side, y - 19., (w - side).max(0.), 38.], 4, p.ink);
            self.text(sub, [side, y + 19., (w - side).max(0.), 28.], 5, p.muted);
            if current.is_none() {
                self.text(
                    "如果正在使用其他窗口管理器，请先从中弹出窗口。",
                    [side, y + 46., (w - side).max(0.), 26.],
                    5,
                    p.muted,
                );
            }
        }
        self.finish(host);
    }
    pub unsafe fn draw(
        &mut self,
        item: &DRAWITEMSTRUCT,
        p: Palette,
        items: &[ItemView],
        collapsed: bool,
    ) {
        let dpi = GetDpiForWindow(item.hwndItem).max(96);
        let r = item.rcItem;
        if !self.begin(item.hDC, r, dpi) {
            return;
        }
        let scale_dip = 96.0 / dpi as f32;
        let (w, h) = (
            (r.right - r.left) as f32 * scale_dip,
            (r.bottom - r.top) as f32 * scale_dip,
        );
        let id = item.CtlID as usize;
        let selected = item.itemState & ODS_SELECTED != 0;
        let side = matches!(id, LIST | TOGGLE_SIDE | DOCK_ALL | LAUNCH | SCAN | MENU);
        self.dc
            .Clear(Some(&color(if side { p.side } else { p.paper })));
        if id == LIST {
            let index = item.itemID as usize;
            if let Some(c) = items.get(index) {
                let tint = c.tint;
                if collapsed {
                    if selected {
                        self.fill([2., 4., (w - 4.).max(0.), (h - 8.).max(0.)], 10., p.tint);
                        self.fill([0., 16., 3., (h - 32.).max(16.)], 1., p.accent);
                    }
                    let ax = ((w - 40.) / 2.).max(0.);
                    let ay = ((h - 40.) / 2.).max(0.);
                    self.fill([ax, ay, 40., 40.], 12., tint);
                    self.text(&c.badge_text, [ax, ay, 40., 40.], 3, 0xffffff);
                    if c.unread {
                        if c.count > 0 {
                            let label = if c.count > 99 {
                                "99+".to_owned()
                            } else {
                                c.count.to_string()
                            };
                            let bw = if label.len() > 2 {
                                26.
                            } else if label.len() > 1 {
                                21.
                            } else {
                                16.
                            };
                            let bx = (ax + 40. - bw + 5.).min(w - bw - 1.);
                            let by = (ay - 4.).max(2.);
                            self.fill([bx - 1.5, by - 1.5, bw + 3., 19.], 9.5, p.side);
                            self.fill([bx, by, bw, 16.], 8., 0xc82f46);
                            self.text(&label, [bx, by, bw, 16.], 10, 0xffffff);
                        } else {
                            let cx = (ax + 38.).min(w - 6.);
                            let cy = (ay + 3.).max(7.);
                            self.dot(cx, cy, 6.5, p.side);
                            self.dot(cx, cy, 4.8, 0xc82f46);
                        }
                    }
                    if let Some((from, to)) = DRAG.get() {
                        if to == index && from != to {
                            self.fill(
                                [
                                    4.,
                                    if to > from { h - 3. } else { 0. },
                                    (w - 8.).max(0.),
                                    3.,
                                ],
                                1.,
                                p.accent,
                            );
                        }
                    }
                } else {
                    if selected {
                        self.fill([0., 3., w, 66.], 9., p.tint);
                        self.fill([0., 22., 3., 28.], 1., p.accent);
                    }
                    self.fill([12., 16., 40., 40.], 12., tint);
                    self.text(&c.badge_text, [12., 16., 40., 40.], 3, 0xffffff);
                    self.text(&c.name, [63., 10., (w - 74.).max(0.), 26.], 1, p.ink);
                    self.text(
                        &c.status,
                        [
                            63.,
                            36.,
                            (w - if c.unread { 110. } else { 72. }).max(0.),
                            22.,
                        ],
                        0,
                        p.muted,
                    );
                    if c.unread {
                        if c.count > 0 {
                            let label = if c.count > 99 {
                                "99+".to_owned()
                            } else {
                                c.count.to_string()
                            };
                            let bw = if label.len() > 2 {
                                34.
                            } else if label.len() > 1 {
                                28.
                            } else {
                                22.
                            };
                            self.fill([w - bw - 10., 37., bw, 20.], 10., 0xc82f46);
                            self.text(&label, [w - bw - 10., 37., bw, 20.], 6, 0xffffff);
                        } else {
                            self.dot(w - 20., 47., 5., 0xc82f46);
                        }
                    }
                    if let Some((from, to)) = DRAG.get() {
                        if to == index && from != to {
                            self.fill(
                                [5., if to > from { 69. } else { 0. }, (w - 10.).max(0.), 3.],
                                1.,
                                p.accent,
                            );
                        }
                    }
                }
            }
        } else if let Some((_, base_label)) = BUTTONS.iter().find(|(i, _)| *i == id) {
            let pending_free = items.iter().filter(|c| !c.embedded).count();
            let mut point = POINT::default();
            GetCursorPos(&mut point);
            let hover = WindowFromPoint(point) == item.hwndItem;
            if id == TOGGLE_SIDE {
                let bg = match (selected, hover) {
                    (true, _) => p.line,
                    (_, true) => p.hover,
                    _ => p.side,
                };
                self.fill([0., 0., w, h], 7., bg);
                // 展开态显示箭头向左(E8A0 收起左侧栏)，折叠态显示箭头向右(E89F 展开左侧栏)。
                let glyph = if collapsed { "\u{E89F}" } else { "\u{E8A0}" };
                self.icon(
                    glyph,
                    [0., 0., w, h],
                    !collapsed,
                    if hover { p.ink } else { p.muted },
                );
            } else {
                let primary = match id {
                    DOCK => true,
                    DOCK_ALL => pending_free > 0,
                    LAUNCH => pending_free == 0,
                    _ => false,
                };
                let bg = match (primary, selected, hover) {
                    (true, true, _) => 0x04513d,
                    (true, _, true) => 0x05644f,
                    (true, _, _) => p.primary,
                    (_, true, _) => p.line,
                    (_, _, true) => p.tint,
                    _ => {
                        if side {
                            p.paper
                        } else {
                            p.side
                        }
                    }
                };
                let fg = if primary { 0xffffff } else { p.ink };
                self.fill([0., 0., w, h], 7., bg);
                let icon_glyph = match id {
                    DOCK_ALL => Some("\u{E71B}"), // Link 连接/接入
                    LAUNCH => Some("\u{E710}"),   // Add 添加窗口
                    SCAN => Some("\u{E72C}"),     // Refresh 刷新
                    MENU => Some("\u{E713}"),     // Setting 设置
                    _ => None,
                };
                if let Some(glyph) = icon_glyph.filter(|_| collapsed) {
                    self.icon(glyph, [0., 0., w, h], false, fg);
                    if id == DOCK_ALL && pending_free > 0 {
                        let badge = if pending_free > 9 {
                            "9+".to_owned()
                        } else {
                            pending_free.to_string()
                        };
                        let bw = if badge.len() > 1 { 18. } else { 15. };
                        let bx = w - bw - 2.;
                        self.fill([bx, 2., bw, 15.], 7.5, 0xc82f46);
                        self.text(&badge, [bx, 2., bw, 15.], 10, 0xffffff);
                    }
                } else {
                    let dynamic;
                    let label = if id == DOCK_ALL && pending_free > 0 {
                        dynamic = format!("一键接入 ({pending_free})");
                        dynamic.as_str()
                    } else {
                        base_label
                    };
                    if let Some(glyph) = icon_glyph {
                        let compact = matches!(id, SCAN | MENU);
                        let icon_w = if compact { 14. } else { 16. };
                        let gap = if compact { 5. } else { 7. };
                        let text_w = self.measure_text(label, 3);
                        let start = ((w - (icon_w + gap + text_w)) / 2.).max(4.);
                        self.icon(glyph, [start, 0., icon_w, h], compact, fg);
                        self.text(
                            label,
                            [start + icon_w + gap, 0., (text_w + 4.).min(w), h],
                            1,
                            fg,
                        );
                    } else {
                        self.text(label, [0., 0., w, h], 3, fg);
                    }
                }
            }
            // 仅在显式键盘导航（Tab/方向键）聚焦时绘圆角强调描边；鼠标点击彻底零外框。
            if KEYBOARD_FOCUS.get()
                && item.itemState & ODS_FOCUS != 0
                && item.itemState & ODS_NOFOCUSRECT == 0
            {
                self.stroke(
                    [1.5, 1.5, (w - 3.).max(0.), (h - 3.).max(0.)],
                    6.5,
                    1.5,
                    p.accent,
                );
            }
        }
        self.finish(item.hwndItem);
    }
}

pub enum PopoverRow {
    Header(&'static str),
    Divider,
    Action {
        id: usize,
        label: &'static str,
        checked: bool,
        toggle: Option<bool>,
        danger: bool,
    },
}

impl PopoverRow {
    fn height(&self) -> f32 {
        match self {
            Self::Header(_) => 26.,
            Self::Divider => 9.,
            Self::Action {
                toggle: Some(_), ..
            } => 38.,
            Self::Action { .. } => 34.,
        }
    }
    fn action_id(&self) -> Option<usize> {
        match self {
            Self::Action { id, .. } => Some(*id),
            _ => None,
        }
    }
}

struct PopoverState {
    rows: Vec<PopoverRow>,
    dark: bool,
    hover: Option<usize>,
    result: Option<usize>,
    done: bool,
    canvas: Canvas,
}

fn popover_hit(rows: &[PopoverRow], dip_y: f32) -> Option<usize> {
    let mut y = 8.;
    for (i, row) in rows.iter().enumerate() {
        let h = row.height();
        if dip_y >= y && dip_y < y + h {
            return row.action_id().map(|_| i);
        }
        y += h;
    }
    None
}

unsafe fn paint_popover(w: HWND, dc: HDC, st: &mut PopoverState) {
    let r = rect(w);
    let dpi = GetDpiForWindow(w).max(96);
    if !st.canvas.begin(dc, r, dpi) {
        return;
    }
    let scale_dip = 96.0 / dpi as f32;
    let (cw, ch) = (r.right as f32 * scale_dip, r.bottom as f32 * scale_dip);
    let p = palette(st.dark);
    st.canvas.dc.Clear(Some(&color(p.surface)));
    st.canvas.stroke(
        [0.5, 0.5, (cw - 1.).max(0.), (ch - 1.).max(0.)],
        8.,
        1.,
        p.line,
    );
    let mut y = 8.;
    for (i, row) in st.rows.iter().enumerate() {
        let h = row.height();
        match *row {
            PopoverRow::Header(title) => {
                st.canvas
                    .text(title, [16., y + 2., cw - 32., h - 2.], 9, p.muted);
            }
            PopoverRow::Divider => {
                st.canvas.fill([12., y + 4., cw - 24., 1.], 0., p.line);
            }
            PopoverRow::Action {
                label,
                checked,
                toggle,
                danger,
                ..
            } => {
                let hovered = st.hover == Some(i);
                if hovered {
                    st.canvas.fill(
                        [8., y + 1., cw - 16., h - 2.],
                        7.,
                        if danger { p.danger_bg } else { p.hover },
                    );
                } else if checked {
                    st.canvas.fill([8., y + 1., cw - 16., h - 2.], 7., p.tint);
                }
                let text_rgb = if danger {
                    p.danger
                } else if checked {
                    p.accent
                } else {
                    p.ink
                };
                st.canvas.text(
                    label,
                    [16., y, cw - 68., h],
                    if checked { 1 } else { 7 },
                    text_rgb,
                );
                if let Some(on) = toggle {
                    let (tw, th) = (34., 18.);
                    let tx = cw - 16. - tw;
                    let ty = y + (h - th) / 2.;
                    st.canvas.fill(
                        [tx, ty, tw, th],
                        th / 2.,
                        if on { p.primary } else { p.track_off },
                    );
                    let knob_x = if on { tx + tw - 9. } else { tx + 9. };
                    st.canvas.dot(knob_x, ty + th / 2., 6., 0xffffff);
                } else if checked {
                    st.canvas.dot(cw - 24., y + h / 2., 4., p.accent);
                }
            }
        }
        y += h;
    }
    st.canvas.finish(w);
}

unsafe extern "system" fn popover_proc(w: HWND, m: u32, wp: usize, lp: isize) -> isize {
    let ptr = GetWindowLongPtrW(w, GWLP_USERDATA) as *mut PopoverState;
    if ptr.is_null() {
        return DefWindowProcW(w, m, wp, lp);
    }
    let st = &mut *ptr;
    match m {
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(w, &mut ps);
            paint_popover(w, dc, st);
            EndPaint(w, &ps);
            return 0;
        }
        WM_PRINTCLIENT => {
            paint_popover(w, wp as HDC, st);
            return 0;
        }
        WM_MOUSEMOVE => {
            let mut ev = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: w,
                dwHoverTime: 0,
            };
            TrackMouseEvent(&mut ev);
            let dpi = GetDpiForWindow(w).max(96) as f32;
            let py = ((lp >> 16) as i16 as f32) * 96.0 / dpi;
            let hit = popover_hit(&st.rows, py);
            if st.hover != hit {
                st.hover = hit;
                InvalidateRect(w, null(), 0);
            }
            return 0;
        }
        WM_MOUSELEAVE => {
            if st.hover.take().is_some() {
                InvalidateRect(w, null(), 0);
            }
            return 0;
        }
        WM_LBUTTONUP => {
            let dpi = GetDpiForWindow(w).max(96) as f32;
            let py = ((lp >> 16) as i16 as f32) * 96.0 / dpi;
            if let Some(idx) = popover_hit(&st.rows, py) {
                st.result = st.rows[idx].action_id();
            }
            st.done = true;
            PostMessageW(w, WM_NULL, 0, 0);
            return 0;
        }
        WM_KEYDOWN => {
            let key = wp as u16;
            if key == VK_ESCAPE {
                st.done = true;
                PostMessageW(w, WM_NULL, 0, 0);
                return 0;
            }
            if key == VK_RETURN || key == VK_SPACE {
                if let Some(idx) = st.hover {
                    st.result = st.rows[idx].action_id();
                    st.done = true;
                    PostMessageW(w, WM_NULL, 0, 0);
                }
                return 0;
            }
            if key == VK_UP || key == VK_DOWN {
                let actions: Vec<usize> = st
                    .rows
                    .iter()
                    .enumerate()
                    .filter_map(|(i, r)| r.action_id().map(|_| i))
                    .collect();
                if !actions.is_empty() {
                    let next = match st.hover.and_then(|h| actions.iter().position(|&a| a == h)) {
                        Some(pos) if key == VK_DOWN => actions[(pos + 1) % actions.len()],
                        Some(pos) => actions[(pos + actions.len() - 1) % actions.len()],
                        None if key == VK_DOWN => actions[0],
                        None => *actions.last().unwrap(),
                    };
                    st.hover = Some(next);
                    InvalidateRect(w, null(), 0);
                }
                return 0;
            }
        }
        WM_ACTIVATE if wp as u16 == WA_INACTIVE as u16 => {
            st.done = true;
            PostMessageW(w, WM_NULL, 0, 0);
            return 0;
        }
        WM_CLOSE => {
            st.done = true;
            PostMessageW(w, WM_NULL, 0, 0);
            return 0;
        }
        _ => (),
    }
    DefWindowProcW(w, m, wp, lp)
}

unsafe fn clamp_to_monitor(x: i32, y: i32, w: i32, h: i32, pt: POINT) -> (i32, i32) {
    let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if GetMonitorInfoW(mon, &mut info) == 0 {
        return (x, y);
    }
    let work = info.rcWork;
    let margin = 8;
    let cx = x.clamp(
        work.left + margin,
        (work.right - w - margin).max(work.left + margin),
    );
    let cy = y.clamp(
        work.top + margin,
        (work.bottom - h - margin).max(work.top + margin),
    );
    (cx, cy)
}

pub unsafe fn show_popover(
    host: HWND,
    dark: bool,
    title: &str,
    rows: Vec<PopoverRow>,
    anchor: Option<HWND>,
) -> Option<usize> {
    let Ok(canvas) = Canvas::new() else {
        return None;
    };
    let module = GetModuleHandleW(null());
    let cls = w!("FocusWindow.Popover");
    let wc = WNDCLASSW {
        hInstance: module,
        lpfnWndProc: Some(popover_proc),
        lpszClassName: cls,
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        ..Default::default()
    };
    RegisterClassW(&wc);
    let dpi = GetDpiForWindow(host).max(96) as i32;
    let total_dip_h: f32 = 16. + rows.iter().map(PopoverRow::height).sum::<f32>();
    let pw = scale(232, dpi);
    let ph = scale(total_dip_h.ceil() as i32, dpi);
    let (raw_x, raw_y, ref_pt) = if let Some(btn) = anchor {
        let mut br = RECT::default();
        GetWindowRect(btn, &mut br);
        let gap = scale(8, dpi);
        (
            br.left,
            br.top - ph - gap,
            POINT {
                x: br.left,
                y: br.top,
            },
        )
    } else {
        let mut pt = POINT::default();
        GetCursorPos(&mut pt);
        (pt.x, pt.y - ph, pt)
    };
    let (x, y) = clamp_to_monitor(raw_x, raw_y, pw, ph, ref_pt);
    let mut state = PopoverState {
        rows,
        dark,
        hover: None,
        result: None,
        done: false,
        canvas,
    };
    let pop = CreateWindowExW(
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
        cls,
        wide(title).as_ptr(),
        WS_POPUP | WS_CLIPCHILDREN,
        x,
        y,
        pw,
        ph,
        host,
        null_mut(),
        module,
        null(),
    );
    if pop.is_null() {
        return None;
    }
    SetWindowLongPtrW(
        pop,
        GWLP_USERDATA,
        (&mut state as *mut PopoverState) as isize,
    );
    apply_rounded_window(pop, dark, palette(dark));
    ShowWindow(pop, SW_SHOW);
    SetForegroundWindow(pop);
    SetFocus(pop);
    let mut msg = MSG::default();
    while !state.done && IsWindow(pop) != 0 && GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    if IsWindow(pop) != 0 {
        SetWindowLongPtrW(pop, GWLP_USERDATA, 0);
        DestroyWindow(pop);
    }
    state.result
}

const RENAME_EDIT_ID: i32 = 103;
const EM_SETSEL_MSG: u32 = 0x00B1;
struct RenameState {
    dark: bool,
    value: String,
    accepted: bool,
    done: bool,
    edit: HWND,
    font: HFONT,
    input_brush: HBRUSH,
    hover: i32,
    edit_focused: bool,
    canvas: Canvas,
}

impl Drop for RenameState {
    fn drop(&mut self) {
        unsafe {
            if !self.font.is_null() {
                DeleteObject(self.font as _);
            }
            if !self.input_brush.is_null() {
                DeleteObject(self.input_brush as _);
            }
        }
    }
}

fn rename_hit(dip_x: f32, dip_y: f32) -> i32 {
    if (322.0..=350.0).contains(&dip_x) && (14.0..=42.0).contains(&dip_y) {
        1
    } else if (156.0..=240.0).contains(&dip_x) && (142.0..=178.0).contains(&dip_y) {
        2
    } else if (250.0..=342.0).contains(&dip_x) && (142.0..=178.0).contains(&dip_y) {
        3
    } else {
        0
    }
}

unsafe fn paint_rename(w: HWND, dc: HDC, st: &mut RenameState) {
    let r = rect(w);
    let dpi = GetDpiForWindow(w).max(96);
    if !st.canvas.begin(dc, r, dpi) {
        return;
    }
    let scale_dip = 96.0 / dpi as f32;
    let (cw, ch) = (r.right as f32 * scale_dip, r.bottom as f32 * scale_dip);
    let p = palette(st.dark);
    st.canvas.dc.Clear(Some(&color(p.surface)));
    st.canvas.stroke(
        [0.5, 0.5, (cw - 1.).max(0.), (ch - 1.).max(0.)],
        8.,
        1.,
        p.line,
    );
    st.canvas.text("修改备注", [22., 16., 240., 26.], 8, p.ink);
    st.canvas.text(
        "为当前窗口设置易识别的名称，留空恢复默认编号",
        [22., 44., cw - 44., 20.],
        0,
        p.muted,
    );
    if st.hover == 1 {
        st.canvas.fill([322., 14., 28., 28.], 6., p.hover);
    }
    st.canvas.text("×", [322., 13., 28., 28.], 3, p.muted);
    st.canvas.fill([22., 76., cw - 44., 42.], 8., p.input);
    st.canvas.stroke(
        [22.5, 76.5, cw - 45., 41.],
        8.,
        if st.edit_focused { 1.6 } else { 1.0 },
        if st.edit_focused { p.accent } else { p.line },
    );
    st.canvas.fill(
        [156., 142., 84., 36.],
        7.,
        if st.hover == 2 { p.hover } else { p.side },
    );
    st.canvas.text("取消", [156., 142., 84., 36.], 3, p.ink);
    st.canvas.fill(
        [250., 142., 92., 36.],
        7.,
        if st.hover == 3 { 0x05644f } else { p.primary },
    );
    st.canvas.text("保存", [250., 142., 92., 36.], 3, 0xffffff);
    st.canvas.finish(w);
}

unsafe fn commit_rename(st: &mut RenameState) {
    let mut buf = [0u16; 33];
    let n = GetWindowTextW(st.edit, buf.as_mut_ptr(), 33);
    st.value = String::from_utf16_lossy(&buf[..n.max(0) as usize])
        .trim()
        .to_owned();
    st.accepted = true;
    st.done = true;
}

unsafe extern "system" fn rename_edit_proc(
    w: HWND,
    m: u32,
    wp: usize,
    lp: isize,
    _: usize,
    _: usize,
) -> isize {
    let parent = GetParent(w);
    match m {
        WM_KEYDOWN if wp as u16 == VK_RETURN => {
            PostMessageW(parent, WM_COMMAND, IDOK as usize, 0);
            return 0;
        }
        WM_KEYDOWN if wp as u16 == VK_ESCAPE => {
            PostMessageW(parent, WM_COMMAND, IDCANCEL as usize, 0);
            return 0;
        }
        WM_SETFOCUS | WM_KILLFOCUS => {
            let ptr = GetWindowLongPtrW(parent, GWLP_USERDATA) as *mut RenameState;
            if !ptr.is_null() {
                (*ptr).edit_focused = m == WM_SETFOCUS;
                InvalidateRect(parent, null(), 0);
            }
        }
        _ => (),
    }
    DefSubclassProc(w, m, wp, lp)
}

unsafe extern "system" fn rename_proc(w: HWND, m: u32, wp: usize, lp: isize) -> isize {
    let ptr = GetWindowLongPtrW(w, GWLP_USERDATA) as *mut RenameState;
    if ptr.is_null() {
        return DefWindowProcW(w, m, wp, lp);
    }
    let st = &mut *ptr;
    match m {
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(w, &mut ps);
            paint_rename(w, dc, st);
            EndPaint(w, &ps);
            return 0;
        }
        WM_PRINTCLIENT => {
            paint_rename(w, wp as HDC, st);
            return 0;
        }
        WM_CTLCOLOREDIT => {
            let p = palette(st.dark);
            SetTextColor(wp as HDC, colorref(p.ink));
            SetBkColor(wp as HDC, colorref(p.input));
            return st.input_brush as isize;
        }
        WM_NCHITTEST => {
            let mut pt = POINT {
                x: (lp & 0xffff) as i16 as i32,
                y: ((lp >> 16) & 0xffff) as i16 as i32,
            };
            ScreenToClient(w, &mut pt);
            let dpi = GetDpiForWindow(w).max(96) as f32;
            let (dx, dy) = (pt.x as f32 * 96.0 / dpi, pt.y as f32 * 96.0 / dpi);
            if dy < 66.0 && rename_hit(dx, dy) == 0 {
                return HTCAPTION as isize;
            }
            return HTCLIENT as isize;
        }
        WM_MOUSEMOVE => {
            let mut ev = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: w,
                dwHoverTime: 0,
            };
            TrackMouseEvent(&mut ev);
            let dpi = GetDpiForWindow(w).max(96) as f32;
            let dx = (lp & 0xffff) as i16 as f32 * 96.0 / dpi;
            let dy = ((lp >> 16) as i16 as f32) * 96.0 / dpi;
            let hit = rename_hit(dx, dy);
            if st.hover != hit {
                st.hover = hit;
                InvalidateRect(w, null(), 0);
            }
            return 0;
        }
        WM_MOUSELEAVE => {
            if st.hover != 0 {
                st.hover = 0;
                InvalidateRect(w, null(), 0);
            }
            return 0;
        }
        WM_LBUTTONUP => {
            let dpi = GetDpiForWindow(w).max(96) as f32;
            let dx = (lp & 0xffff) as i16 as f32 * 96.0 / dpi;
            let dy = ((lp >> 16) as i16 as f32) * 96.0 / dpi;
            match rename_hit(dx, dy) {
                1 | 2 => {
                    st.done = true;
                    PostMessageW(w, WM_NULL, 0, 0);
                }
                3 => {
                    commit_rename(st);
                    PostMessageW(w, WM_NULL, 0, 0);
                }
                _ => (),
            }
            return 0;
        }
        WM_COMMAND => match wp as u16 {
            x if x == IDOK as u16 => {
                commit_rename(st);
                PostMessageW(w, WM_NULL, 0, 0);
                return 0;
            }
            x if x == IDCANCEL as u16 => {
                st.done = true;
                PostMessageW(w, WM_NULL, 0, 0);
                return 0;
            }
            _ => (),
        },
        WM_KEYDOWN if wp as u16 == VK_RETURN => {
            commit_rename(st);
            PostMessageW(w, WM_NULL, 0, 0);
            return 0;
        }
        WM_KEYDOWN if wp as u16 == VK_ESCAPE => {
            st.done = true;
            PostMessageW(w, WM_NULL, 0, 0);
            return 0;
        }
        WM_CLOSE => {
            st.done = true;
            PostMessageW(w, WM_NULL, 0, 0);
            return 0;
        }
        _ => (),
    }
    DefWindowProcW(w, m, wp, lp)
}

pub unsafe fn show_rename(host: HWND, value: &str, dark: bool) -> Option<String> {
    let Ok(canvas) = Canvas::new() else {
        return None;
    };
    let module = GetModuleHandleW(null());
    let cls = w!("FocusWindow.Rename");
    let wc = WNDCLASSW {
        hInstance: module,
        lpfnWndProc: Some(rename_proc),
        lpszClassName: cls,
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        ..Default::default()
    };
    RegisterClassW(&wc);
    let dpi = GetDpiForWindow(host).max(96) as i32;
    let px = |n| scale(n, dpi);
    let (dw, dh) = (px(364), px(198));
    let mut hr = RECT::default();
    GetWindowRect(host, &mut hr);
    let cx = (hr.left + hr.right - dw) / 2;
    let cy = (hr.top + hr.bottom - dh) / 2;
    let (x, y) = clamp_to_monitor(
        cx,
        cy,
        dw,
        dh,
        POINT {
            x: (hr.left + hr.right) / 2,
            y: (hr.top + hr.bottom) / 2,
        },
    );
    let p = palette(dark);
    let font = CreateFontW(
        -px(15),
        0,
        0,
        0,
        400,
        0,
        0,
        0,
        1,
        0,
        0,
        5,
        0,
        w!("Microsoft YaHei UI"),
    );
    let mut state = RenameState {
        dark,
        value: value.to_owned(),
        accepted: false,
        done: false,
        edit: null_mut(),
        font,
        input_brush: CreateSolidBrush(colorref(p.input)),
        hover: 0,
        edit_focused: true,
        canvas,
    };
    let dlg = CreateWindowExW(
        0,
        cls,
        w!("修改备注"),
        WS_POPUP | WS_CLIPCHILDREN,
        x,
        y,
        dw,
        dh,
        host,
        null_mut(),
        module,
        null(),
    );
    if dlg.is_null() {
        return None;
    }
    let edit = CreateWindowExW(
        0,
        w!("EDIT"),
        wide(value).as_ptr(),
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | ES_AUTOHSCROLL as u32,
        px(34),
        px(88),
        px(296),
        px(22),
        dlg,
        RENAME_EDIT_ID as _,
        module,
        null(),
    );
    state.edit = edit;
    SendMessageW(edit, WM_SETFONT, font as usize, 1);
    SendMessageW(edit, EM_SETLIMITTEXT, 32, 0);
    SendMessageW(edit, EM_SETSEL_MSG, 0, -1);
    SetWindowSubclass(edit, Some(rename_edit_proc), 1, 0);
    SetWindowLongPtrW(
        dlg,
        GWLP_USERDATA,
        (&mut state as *mut RenameState) as isize,
    );
    apply_rounded_window(dlg, dark, p);
    EnableWindow(host, 0);
    ShowWindow(dlg, SW_SHOW);
    SetForegroundWindow(dlg);
    SetFocus(edit);
    let mut msg = MSG::default();
    while !state.done && IsWindow(dlg) != 0 && GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    EnableWindow(host, 1);
    if IsWindow(dlg) != 0 {
        SetWindowLongPtrW(dlg, GWLP_USERDATA, 0);
        DestroyWindow(dlg);
    }
    SetForegroundWindow(host);
    state.accepted.then(|| std::mem::take(&mut state.value))
}
