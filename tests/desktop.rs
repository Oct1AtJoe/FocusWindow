// 整个测试在一个未切换到前台的新桌面执行。仅对子进程返回的窗口发送消息。
use std::{
    fs,
    mem::size_of,
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    thread,
    time::{Duration, Instant},
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        Storage::Xps::PrintWindow,
        System::{LibraryLoader::*, StationsAndDesktops::*, Threading::*},
        UI::{
            Accessibility::NotifyWinEvent, HiDpi::*, Input::KeyboardAndMouse::*,
            WindowsAndMessaging::*,
        },
    },
};

fn utf(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

const MOCK_RESTORE: u32 = WM_APP + 1;
const MOCK_TRAY: u32 = WM_APP + 2;
const MOCK_MINIMIZE: u32 = WM_APP + 3;
const MOCK_MAXIMIZE: u32 = WM_APP + 4;
const MOCK_HIDE: u32 = WM_APP + 5;
const MOCK_NC_FRAME: u32 = WM_APP + 6;
const MOCK_ACTIVE_STATE: u32 = WM_APP + 7;
const MOCK_SUB_RENDER: u32 = WM_APP + 8;
const MOCK_ACCOUNT: u32 = WM_APP + 9;
const MOCK_SESSIONS: u32 = WM_APP + 10;
const MOCK_LAST_SESSION: u32 = WM_APP + 11;

unsafe extern "system" fn mock_list_proc(w: HWND, m: u32, wp: usize, lp: isize) -> isize {
    if m == WM_COMMAND {
        let id = wp & 0xffff;
        let parent = GetParent(w);
        if !parent.is_null() && id != 0 {
            SetPropW(parent, w!("MOW_SESSION"), id as HANDLE);
        }
        return 0;
    }
    DefWindowProcW(w, m, wp, lp)
}

unsafe extern "system" fn mock_wx_cell_proc(w: HWND, m: u32, wp: usize, lp: isize) -> isize {
    // 模拟真实微信 4.x Qt ChatSessionCell：不暴露按钮 Invoke，只靠父窗口接收客户区坐标点击，并在头像右上角绘制红点或红数字角标。
    if matches!(m, WM_PAINT | WM_PRINTCLIENT | WM_PRINT) {
        let mut ps = PAINTSTRUCT::default();
        let dc = if m == WM_PAINT {
            BeginPaint(w, &mut ps)
        } else {
            wp as HDC
        };
        let mut r = RECT::default();
        GetClientRect(w, &mut r);
        let bg = CreateSolidBrush(0x00242020);
        FillRect(dc, &r, bg);
        DeleteObject(bg);
        let mode = GetWindowLongPtrW(w, GWLP_USERDATA);
        if mode == 1 {
            // 8x8 服务号/免打扰纯小红点（不应被识别为普通数字未读）
            let red = CreateSolidBrush(0x005151fa);
            FillRect(
                dc,
                &RECT {
                    left: 44,
                    top: 10,
                    right: 52,
                    bottom: 18,
                },
                red,
            );
            DeleteObject(red);
        } else if mode == 2 {
            // 15x15 普通未读红底白字「1」角标（对应真实微信 4.x (48,14) 位置）
            let red = CreateSolidBrush(0x005151fa);
            let white = CreateSolidBrush(0x00ffffff);
            FillRect(
                dc,
                &RECT {
                    left: 40,
                    top: 6,
                    right: 56,
                    bottom: 22,
                },
                red,
            );
            FillRect(
                dc,
                &RECT {
                    left: 47,
                    top: 9,
                    right: 50,
                    bottom: 19,
                },
                white,
            );
            DeleteObject(red);
            DeleteObject(white);
        }
        if m == WM_PAINT {
            EndPaint(w, &ps);
        }
        return 0;
    }
    DefWindowProcW(w, m, wp, lp)
}

unsafe fn register_button_superclass(inst: HINSTANCE, name: *const u16) {
    let mut wc = WNDCLASSW::default();
    if GetClassInfoW(null_mut(), w!("BUTTON"), &mut wc) != 0 {
        wc.hInstance = inst;
        wc.lpszClassName = name;
        RegisterClassW(&wc);
    }
}

unsafe fn paint_mock_badge(w: HWND, dc: HDC, has_dot: bool) {
    let mut r = RECT::default();
    GetClientRect(w, &mut r);
    FillRect(dc, &r, GetStockObject(WHITE_BRUSH));
    let px = |n: i32| n * (GetDpiForWindow(w) as i32) / 96;
    let paint = |x, y, color| {
        let brush = CreateSolidBrush(color);
        FillRect(
            dc,
            &RECT {
                left: px(x),
                top: px(y),
                right: px(x + 10),
                bottom: px(y + 10),
            },
            brush,
        );
        DeleteObject(brush);
    };
    let mut class = [0u16; 64];
    let n = GetClassNameW(w, class.as_mut_ptr(), class.len() as i32);
    if String::from_utf16_lossy(&class[..n as usize]) == "Intermediate D3D Window" {
        paint(24, 60, 0x303030);
        if has_dot {
            paint(37, 50, 0x304cf7);
        }
    } else if has_dot {
        paint(37, 76, 0x5151fa);
    }
    paint(29, 94, 0x303030);
}

unsafe extern "system" fn mock_sub_proc(w: HWND, m: u32, wp: usize, lp: isize) -> isize {
    let parent = GetParent(w);
    let has_dot = !parent.is_null() && GetWindowLongPtrW(parent, GWLP_USERDATA) != 0;
    match m {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(w, &mut ps);
            paint_mock_badge(w, dc, has_dot);
            EndPaint(w, &ps);
            0
        }
        WM_PRINTCLIENT | WM_PRINT => {
            if GetWindowLongPtrW(w, GWLP_USERDATA) == 0 {
                paint_mock_badge(w, wp as HDC, has_dot);
            }
            0
        }
        _ => DefWindowProcW(w, m, wp, lp),
    }
}

unsafe extern "system" fn mock_proc(w: HWND, m: u32, wp: usize, lp: isize) -> isize {
    match m {
        WM_ACTIVATE => {
            let state = if (wp as u16) == (WA_INACTIVE as u16) {
                1usize
            } else {
                2usize
            };
            SetPropW(w, w!("MOW_ACT"), state as HANDLE);
            DefWindowProcW(w, m, wp, lp)
        }
        MOCK_ACTIVE_STATE => GetPropW(w, w!("MOW_ACT")) as isize,
        WM_LBUTTONUP => {
            // 模拟真实微信 4.x 主窗接收客户区坐标点击切换会话（验证 post_client_click 路径）。
            if GetPropW(w, w!("MOW_WX_CLICK")) as usize != 0 {
                let x = (lp & 0xffff) as i16 as i32;
                let y = ((lp >> 16) & 0xffff) as i16 as i32;
                if (68..308).contains(&x) && (80..340).contains(&y) {
                    let row = (y - 80) / 65;
                    let id = match row {
                        0 => 101usize,
                        1 => 104usize,
                        2 => 102usize,
                        3 => 103usize,
                        _ => 0,
                    };
                    if id != 0 {
                        SetPropW(w, w!("MOW_SESSION"), id as HANDLE);
                    }
                }
            }
            DefWindowProcW(w, m, wp, lp)
        }
        WM_NCCALCSIZE if wp != 0 && !GetPropW(w, w!("MOW_NC")).is_null() => {
            let params = &mut *(lp as *mut NCCALCSIZE_PARAMS);
            params.rgrc[0].left += 8;
            params.rgrc[0].right -= 8;
            params.rgrc[0].bottom -= 8;
            0
        }
        WM_NCPAINT if !GetPropW(w, w!("MOW_NC")).is_null() => {
            let dc = GetWindowDC(w);
            if !dc.is_null() {
                let mut r = RECT::default();
                GetWindowRect(w, &mut r);
                let local = RECT {
                    left: 0,
                    top: 0,
                    right: r.right - r.left,
                    bottom: r.bottom - r.top,
                };
                FillRect(dc, &local, GetStockObject(BLACK_BRUSH));
                ReleaseDC(w, dc);
            }
            0
        }
        MOCK_NC_FRAME => {
            SetPropW(w, w!("MOW_NC"), wp as HANDLE);
            SetWindowPos(
                w,
                null_mut(),
                0,
                0,
                0,
                0,
                SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
            0
        }
        WM_CREATE => {
            CreateWindowExW(
                0,
                w!("EDIT"),
                null(),
                WS_VISIBLE | WS_CHILD | WS_BORDER,
                120,
                120,
                280,
                40,
                w,
                42 as _,
                GetModuleHandleW(null()),
                null(),
            );
            0
        }
        WM_SETFOCUS => {
            SetFocus(GetDlgItem(w, 42));
            0
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(w, &mut ps);
            SendMessageW(w, WM_PRINTCLIENT, dc as usize, 0);
            EndPaint(w, &ps);
            0
        }
        WM_PRINTCLIENT | WM_PRINT => {
            let dc = wp as HDC;
            if !GetPropW(w, w!("MOW_BLACK")).is_null() {
                let mut r = RECT::default();
                GetClientRect(w, &mut r);
                FillRect(dc, &r, GetStockObject(BLACK_BRUSH));
                return 0;
            }
            paint_mock_badge(w, dc, GetWindowLongPtrW(w, GWLP_USERDATA) != 0);
            if GetPropW(w, w!("MOW_WX_CLICK")) as usize != 0 {
                // 按与真实微信 4.x 会话列表相同的客户区坐标绘制：第 0/1 行 8x8 纯小红点，第 2 行 16x16 红底白字「1」。
                let bg = CreateSolidBrush(0x00242020);
                let red = CreateSolidBrush(0x005151fa);
                let white = CreateSolidBrush(0x00ffffff);
                FillRect(
                    dc,
                    &RECT {
                        left: 68,
                        top: 80,
                        right: 308,
                        bottom: 340,
                    },
                    bg,
                );
                for row in [0i32, 1] {
                    let y = 80 + row * 65;
                    FillRect(
                        dc,
                        &RECT {
                            left: 68 + 44,
                            top: y + 10,
                            right: 68 + 52,
                            bottom: y + 18,
                        },
                        red,
                    );
                }
                let y2 = 80 + 2 * 65;
                FillRect(
                    dc,
                    &RECT {
                        left: 68 + 40,
                        top: y2 + 6,
                        right: 68 + 56,
                        bottom: y2 + 22,
                    },
                    red,
                );
                FillRect(
                    dc,
                    &RECT {
                        left: 68 + 47,
                        top: y2 + 9,
                        right: 68 + 50,
                        bottom: y2 + 19,
                    },
                    white,
                );
                DeleteObject(bg);
                DeleteObject(red);
                DeleteObject(white);
            }
            0
        }
        MOCK_ACCOUNT => {
            // 创建真实 Win32 头像子控件，让 IUIAutomation 走与真实微信/QQ 完全一致的跨进程识别路径。
            let old = GetPropW(w, w!("MOW_ACC")) as HWND;
            if !old.is_null() {
                DestroyWindow(old);
                RemovePropW(w, w!("MOW_ACC"));
            }
            let spec: Option<(*const u16, *const u16)> = match wp {
                1 => Some((w!("mmui::ContactHeadView"), w!("Alice"))),
                2 => Some((w!("mmui::ContactHeadView"), w!("Bob"))),
                3 => Some((
                    w!("avatar user-avatar user-avatar--clip"),
                    w!("Alice的头像"),
                )),
                _ => None,
            };
            if let Some((cls, text)) = spec {
                let inst = GetModuleHandleW(null());
                let wc = WNDCLASSW {
                    lpfnWndProc: Some(DefWindowProcW),
                    hInstance: inst,
                    lpszClassName: cls,
                    ..Default::default()
                };
                RegisterClassW(&wc);
                let child = CreateWindowExW(
                    0,
                    cls,
                    text,
                    WS_CHILD | WS_VISIBLE,
                    8,
                    8,
                    24,
                    24,
                    w,
                    null_mut(),
                    inst,
                    null(),
                );
                SetPropW(w, w!("MOW_ACC"), child as HANDLE);
            }
            0
        }
        MOCK_SESSIONS => {
            let old = GetPropW(w, w!("MOW_LIST")) as HWND;
            if !old.is_null() {
                DestroyWindow(old);
                RemovePropW(w, w!("MOW_LIST"));
            }
            RemovePropW(w, w!("MOW_SESSION"));
            let inst = GetModuleHandleW(null());
            if wp == 1 {
                SetPropW(w, w!("MOW_WX_CLICK"), 1 as HANDLE);
                let list_cls = w!("mmui::XTableView");
                let wc = WNDCLASSW {
                    lpfnWndProc: Some(mock_list_proc),
                    hInstance: inst,
                    lpszClassName: list_cls,
                    ..Default::default()
                };
                RegisterClassW(&wc);
                let cell_cls = w!("mmui::ChatSessionCell");
                let cwc = WNDCLASSW {
                    lpfnWndProc: Some(mock_wx_cell_proc),
                    hInstance: inst,
                    lpszClassName: cell_cls,
                    ..Default::default()
                };
                RegisterClassW(&cwc);
                let list = CreateWindowExW(
                    0,
                    list_cls,
                    w!("会话"),
                    WS_CHILD | WS_VISIBLE,
                    68,
                    80,
                    240,
                    260,
                    w,
                    null_mut(),
                    inst,
                    null(),
                );
                // 第 0 行：免打扰群（跳过）；第 1 行：服务号 8x8 纯小红点（跳过）；
                // 第 2 行：普通单聊无 UIA "条未读" 文本但有头像右上角红数字角标（必须经像素兜底 + WM_LBUTTONDOWN/UP 命中 102！）；
                // 第 3 行：普通已读。
                for (idx, (id, text, badge_mode)) in [
                    (101usize, "工作群\n[4条] 收到\n11:22\n消息免打扰", 1isize),
                    (104usize, "服务号\n[3条] 账单提醒\n11:23", 1isize),
                    (102usize, "Alice\n你好\n11:24", 2isize),
                    (103usize, "Bob\n收到\n11:20", 0isize),
                ]
                .into_iter()
                .enumerate()
                {
                    let label = utf(text);
                    let cell = CreateWindowExW(
                        0,
                        cell_cls,
                        label.as_ptr(),
                        WS_CHILD | WS_VISIBLE,
                        0,
                        (idx as i32) * 65,
                        240,
                        60,
                        list,
                        id as _,
                        inst,
                        null(),
                    );
                    SetWindowLongPtrW(cell, GWLP_USERDATA, badge_mode);
                }
                SetPropW(w, w!("MOW_LIST"), list as HANDLE);
            } else if wp == 2 {
                let list_cls = w!("recent-contact-list");
                let wc = WNDCLASSW {
                    lpfnWndProc: Some(mock_list_proc),
                    hInstance: inst,
                    lpszClassName: list_cls,
                    ..Default::default()
                };
                RegisterClassW(&wc);
                let list = CreateWindowExW(
                    0,
                    list_cls,
                    w!("会话列表"),
                    WS_CHILD | WS_VISIBLE,
                    56,
                    92,
                    250,
                    260,
                    w,
                    null_mut(),
                    inst,
                    null(),
                );
                register_button_superclass(inst, w!("recent-contact-item"));
                for cls in [w!("q-badge__grey"), w!("q-badge__red")] {
                    let bwc = WNDCLASSW {
                        lpfnWndProc: Some(DefWindowProcW),
                        hInstance: inst,
                        lpszClassName: cls,
                        ..Default::default()
                    };
                    RegisterClassW(&bwc);
                }
                for (idx, (id, badge_cls, badge_text)) in [
                    (201usize, Some(w!("q-badge__grey")), Some("1条未读")),
                    (202usize, Some(w!("q-badge__red")), Some("2条未读")),
                    (203usize, None, None),
                ]
                .into_iter()
                .enumerate()
                {
                    let item = CreateWindowExW(
                        0,
                        w!("recent-contact-item"),
                        w!(""),
                        WS_CHILD | WS_VISIBLE | BS_PUSHBUTTON as u32,
                        0,
                        (idx as i32) * 64,
                        250,
                        60,
                        list,
                        id as _,
                        inst,
                        null(),
                    );
                    if let (Some(cls), Some(text)) = (badge_cls, badge_text) {
                        let label = utf(text);
                        CreateWindowExW(
                            0,
                            cls,
                            label.as_ptr(),
                            WS_CHILD | WS_VISIBLE,
                            210,
                            30,
                            20,
                            16,
                            item,
                            null_mut(),
                            inst,
                            null(),
                        );
                    }
                }
                SetPropW(w, w!("MOW_LIST"), list as HANDLE);
            }
            0
        }
        MOCK_LAST_SESSION => {
            let v = GetPropW(w, w!("MOW_SESSION")) as isize;
            if wp != 0 {
                RemovePropW(w, w!("MOW_SESSION"));
            }
            v
        }
        MOCK_SUB_RENDER => {
            // wp=1: 主窗口返回全黑且通过 MMUIRenderSubWindow 独立渲染角标（模拟真实微信 4.x 软件渲染子窗）；
            // wp=2: 全黑无子窗；wp=3/4: 微信/QQ 只绘制到合成表面，不响应 WM_PRINT。
            let old = GetPropW(w, w!("MOW_SUB")) as HWND;
            if !old.is_null() {
                DestroyWindow(old);
                RemovePropW(w, w!("MOW_SUB"));
            }
            SetPropW(w, w!("MOW_BLACK"), (wp != 0) as usize as HANDLE);
            if matches!(wp, 1 | 3 | 4) {
                let inst = GetModuleHandleW(null());
                let cls = match wp {
                    3 => w!("MMUIRenderSubWindowHW"),
                    4 => w!("Intermediate D3D Window"),
                    _ => w!("MMUIRenderSubWindow"),
                };
                let wc = WNDCLASSW {
                    lpfnWndProc: Some(mock_sub_proc),
                    hInstance: inst,
                    lpszClassName: cls,
                    ..Default::default()
                };
                RegisterClassW(&wc);
                let mut r = RECT::default();
                GetClientRect(w, &mut r);
                let sub = CreateWindowExW(
                    0,
                    cls,
                    cls,
                    WS_CHILD | WS_VISIBLE,
                    0,
                    0,
                    r.right.max(200),
                    r.bottom.max(200),
                    w,
                    null_mut(),
                    inst,
                    null(),
                );
                if sub.is_null() {
                    return -(GetLastError() as isize);
                }
                if wp >= 3 {
                    SetWindowLongPtrW(sub, GWLP_USERDATA, 1);
                }
                SetPropW(w, w!("MOW_SUB"), sub as HANDLE);
            }
            InvalidateRect(w, null(), 0);
            0
        }
        WM_APP => {
            SetWindowLongPtrW(w, GWLP_USERDATA, wp as _);
            InvalidateRect(w, null(), 0);
            let sub = GetPropW(w, w!("MOW_SUB")) as HWND;
            if !sub.is_null() {
                InvalidateRect(sub, null(), 0);
            }
            0
        }
        MOCK_RESTORE => {
            // QQ 响应原生图标时可能重新请求任务栏按钮。
            if wp != 0 {
                let ex = GetWindowLongW(w, GWL_EXSTYLE) as u32;
                SetWindowLongW(
                    w,
                    GWL_EXSTYLE,
                    ((ex | WS_EX_APPWINDOW) & !WS_EX_TOOLWINDOW) as i32,
                );
            }
            // 模拟响应原生图标后发送的还原事件，走真实的跨进程 WinEvent。
            if wp != 2 {
                NotifyWinEvent(EVENT_SYSTEM_MINIMIZEEND, w, OBJID_WINDOW, 0);
            }
            0
        }
        MOCK_MINIMIZE => {
            ShowWindow(w, SW_MINIMIZE);
            0
        }
        MOCK_MAXIMIZE => {
            ShowWindow(w, SW_MAXIMIZE);
            0
        }
        MOCK_HIDE => {
            ShowWindow(w, SW_HIDE);
            0
        }
        MOCK_TRAY => {
            let wc = WNDCLASSW {
                hInstance: GetModuleHandleW(null()),
                lpfnWndProc: Some(DefWindowProcW),
                lpszClassName: if wp == 1 {
                    w!("Electron_NotifyIconHostWindow")
                } else {
                    w!("Qt51514WxTrayIconMessageWindowClass")
                },
                ..Default::default()
            };
            RegisterClassW(&wc);
            CreateWindowExW(
                0,
                wc.lpszClassName,
                null(),
                WS_POPUP,
                0,
                0,
                1,
                1,
                null_mut(),
                null_mut(),
                wc.hInstance,
                null(),
            ) as _
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(w, m, wp, lp),
    }
}

#[test]
fn mock_window() {
    if std::env::current_exe().unwrap().file_name().unwrap() != "Weixin.exe" {
        return;
    }
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let inst = GetModuleHandleW(null());
        let class = w!("Qt51514QWindowIcon");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(mock_proc),
            hInstance: inst,
            lpszClassName: class,
            hbrBackground: GetStockObject(WHITE_BRUSH),
            ..Default::default()
        };
        assert_ne!(RegisterClassW(&wc), 0);
        let x = 40 + (std::process::id() % 130) as i32;
        let dpi = GetDpiForSystem() as i32;
        let hwnd = CreateWindowExW(
            0,
            class,
            w!("微信"),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            x,
            70,
            760 * dpi / 96,
            480 * dpi / 96,
            null_mut(),
            null_mut(),
            inst,
            null(),
        );
        assert!(!hwnd.is_null());
        // 相同标题、类名的扫码框，以及不同标题的辅助窗口都不能出现在列表。
        for (title, width) in [(w!("微信"), 290), (w!("辅助窗口"), 720)] {
            CreateWindowExW(
                0,
                class,
                title,
                WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                0,
                0,
                width,
                410,
                null_mut(),
                null_mut(),
                inst,
                null(),
            );
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

#[test]
fn mock_qq() {
    if std::env::current_exe().unwrap().file_name().unwrap() != "QQ.exe" {
        return;
    }
    unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE);
        let inst = GetModuleHandleW(null());
        let class = w!("Chrome_WidgetWin_1");
        let renderer = w!("Chrome_RenderWidgetHostHWND");
        for name in [class, renderer] {
            assert_ne!(
                RegisterClassW(&WNDCLASSW {
                    lpfnWndProc: Some(if name == class {
                        mock_proc
                    } else {
                        DefWindowProcW
                    }),
                    hInstance: inst,
                    lpszClassName: name,
                    ..Default::default()
                }),
                0
            );
        }
        let dpi = GetDpiForSystem() as i32;
        let style =
            (WS_OVERLAPPEDWINDOW & !WS_SYSMENU) | WS_VISIBLE | WS_CLIPCHILDREN | WS_CLIPSIBLINGS;
        // 同进程同线程两个主窗口，另有小窗、设置窗、无渲染子窗的辅助窗。
        for (title, width, render) in [
            (w!("QQ (0)"), 860, true),
            (w!("[0] QQ"), 920, true),
            (w!("QQ"), 320, true),
            (w!("QQ 设置"), 800, true),
            (w!("QQ"), 800, false),
        ] {
            let w = CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP,
                class,
                title,
                style,
                45,
                66,
                width * dpi / 96,
                540 * dpi / 96,
                null_mut(),
                null_mut(),
                inst,
                null(),
            );
            assert!(!w.is_null());
            if render {
                assert!(!CreateWindowExW(
                    0,
                    renderer,
                    null(),
                    WS_CHILD | WS_VISIBLE,
                    0,
                    0,
                    1,
                    1,
                    w,
                    null_mut(),
                    inst,
                    null()
                )
                .is_null());
            }
            if width == 920 {
                ShowWindow(w, SW_MINIMIZE);
            }
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

struct Process(PROCESS_INFORMATION);
impl Drop for Process {
    fn drop(&mut self) {
        unsafe {
            if WaitForSingleObject(self.0.hProcess, 500) != WAIT_OBJECT_0 {
                TerminateProcess(self.0.hProcess, 1);
                WaitForSingleObject(self.0.hProcess, 2000);
            }
            CloseHandle(self.0.hProcess);
        }
    }
}
unsafe fn spawn(path: &Path, args: &str, desktop: &str) -> Process {
    let mut desktop = utf(desktop);
    let si = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        lpDesktop: desktop.as_mut_ptr(),
        ..Default::default()
    };
    let mut pi = PROCESS_INFORMATION::default();
    let mut cmd = utf(&format!("\"{}\" {args}", path.display()));
    assert_ne!(
        CreateProcessW(
            null(),
            cmd.as_mut_ptr(),
            null(),
            null(),
            0,
            CREATE_NO_WINDOW,
            null(),
            null(),
            &si,
            &mut pi
        ),
        0,
        "{:?}",
        std::io::Error::last_os_error()
    );
    CloseHandle(pi.hThread);
    Process(pi)
}
fn wait_for(label: &str, mut check: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(8);
    while !check() {
        assert!(Instant::now() < end, "timeout: {label}");
        thread::sleep(Duration::from_millis(30));
    }
}
unsafe fn find(process: &Process, cls: *const u16) -> HWND {
    let mut w = null_mut();
    wait_for("test window", || {
        w = null_mut();
        loop {
            w = FindWindowExW(null_mut(), w, cls, null());
            if w.is_null() {
                return false;
            }
            let mut pid = 0;
            GetWindowThreadProcessId(w, &mut pid);
            if pid == process.0.dwProcessId
                && (!GetDlgItem(w, 101).is_null()
                    || (rect(w).right - rect(w).left > 500
                        && SendMessageW(w, WM_GETTEXTLENGTH, 0, 0) == 2))
            {
                return true;
            }
        }
    });
    w
}
unsafe fn rect(w: HWND) -> RECT {
    let mut r = RECT::default();
    assert_ne!(GetWindowRect(w, &mut r), 0);
    r
}
unsafe fn send(w: HWND, m: u32, wp: usize, lp: isize) -> usize {
    let mut result = 0;
    assert_ne!(
        SendMessageTimeoutW(w, m, wp, lp, SMTO_ABORTIFHUNG, 4000, &mut result),
        0,
        "message {m}"
    );
    result
}
unsafe fn focus(w: HWND) -> HWND {
    let mut info = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as _,
        ..Default::default()
    };
    GetGUIThreadInfo(GetWindowThreadProcessId(w, null_mut()), &mut info);
    info.hwndFocus
}
unsafe fn in_host(host: HWND, w: HWND) -> bool {
    let mut bounds = RECT::default();
    GetClientRect(host, &mut bounds);
    let mut origin = POINT::default();
    ClientToScreen(host, &mut origin);
    OffsetRect(&mut bounds, origin.x, origin.y);
    let mut overlap = RECT::default();
    if IsWindowVisible(w) == 0 || IntersectRect(&mut overlap, &bounds, &rect(w)) == 0 {
        return false;
    }
    let pt = POINT {
        x: (overlap.left + overlap.right) / 2 - origin.x,
        y: (overlap.top + overlap.bottom) / 2 - origin.y,
    };
    ChildWindowFromPointEx(host, pt, CWP_SKIPINVISIBLE) == GetParent(w)
}
unsafe fn capture_client(host: HWND) -> (i32, i32, Vec<u32>) {
    let mut r = RECT::default();
    GetClientRect(host, &mut r);
    let (w, h) = (r.right, r.bottom);
    let dc = CreateCompatibleDC(null_mut());
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as _,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = null_mut();
    let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    assert!(!bmp.is_null());
    let old = SelectObject(dc, bmp);
    PrintWindow(host, dc, 1);
    GdiFlush();
    let pixels = std::slice::from_raw_parts(bits as *const u32, (w * h) as usize).to_vec();
    SelectObject(dc, old);
    DeleteObject(bmp);
    DeleteDC(dc);
    (w, h, pixels)
}

unsafe fn client_box(host: HWND, child: HWND) -> RECT {
    let mut r = rect(child);
    let mut tl = POINT {
        x: r.left,
        y: r.top,
    };
    let mut br = POINT {
        x: r.right,
        y: r.bottom,
    };
    ScreenToClient(host, &mut tl);
    ScreenToClient(host, &mut br);
    r.left = tl.x;
    r.top = tl.y;
    r.right = br.x;
    r.bottom = br.y;
    r
}

fn near_rgb(px: u32, rgb: u32, tol: u8) -> bool {
    let [b, g, r, _] = px.to_le_bytes();
    let er = ((rgb >> 16) & 255) as u8;
    let eg = ((rgb >> 8) & 255) as u8;
    let eb = (rgb & 255) as u8;
    r.abs_diff(er) <= tol && g.abs_diff(eg) <= tol && b.abs_diff(eb) <= tol
}

unsafe fn render_and_control_checks(host: HWND, active: HWND) {
    let list = GetDlgItem(host, 101);
    let scan = GetDlgItem(host, 103);
    let locate = GetDlgItem(host, 106);
    let pop = GetDlgItem(host, 108);
    // 反复高频拖拽边缘（模拟 WM_ENTERSIZEMOVE -> 30 帧快速 WM_SIZE -> WM_EXITSIZEMOVE）验证无卡顿。
    send(host, WM_ENTERSIZEMOVE, 0, 0);
    let drag_start = Instant::now();
    for step in 0..30 {
        let w = 980 + (step % 15) * 20;
        let h = 620 + (step % 10) * 18;
        SetWindowPos(host, null_mut(), 50, 30, w, h, SWP_NOZORDER);
    }
    send(host, WM_EXITSIZEMOVE, 0, 0);
    assert!(
        drag_start.elapsed() < Duration::from_secs(3),
        "edge resize lagged: {:?}",
        drag_start.elapsed()
    );
    thread::sleep(Duration::from_millis(160));
    ShowWindowAsync(host, SW_MAXIMIZE);
    wait_for("maximized", || IsZoomed(host) != 0);
    thread::sleep(Duration::from_millis(160));
    // 校验最大化状态微信右/底零缝隙。
    let dpi = GetDpiForWindow(host).max(96) as i32;
    let scale = |n: i32| (n * dpi + 48) / 96;
    let assert_fit = || {
        let mut c = RECT::default();
        GetClientRect(host, &mut c);
        let mut tl = POINT {
            x: scale(214),
            y: scale(68),
        };
        let mut br = POINT {
            x: c.right,
            y: c.bottom,
        };
        ClientToScreen(host, &mut tl);
        ClientToScreen(host, &mut br);
        wait_for("embedded fills host without edge gap", || {
            let mut cr = RECT::default();
            let mut origin = POINT::default();
            GetClientRect(active, &mut cr);
            ClientToScreen(active, &mut origin);
            (
                origin.x,
                origin.y,
                origin.x + cr.right,
                origin.y + cr.bottom,
            ) == (tl.x, tl.y, br.x, br.y)
        });
    };
    // 模拟真实微信 4.x 的 WM_NCCALCSIZE=(8,0,8,8) 非客户区黑边，验证客户区仍严丝合缝铺满容器。
    send(active, MOCK_NC_FRAME, 1, 0);
    send(host, WM_EXITSIZEMOVE, 0, 0);
    assert_fit();
    frame(host, "dark_max");

    let (cw, ch, pixels) = capture_client(host);
    let at = |x: i32, y: i32| pixels[(y * cw + x) as usize];

    // 1) 左侧列表账号下方空白区必须为深色 side(0x1d242b)，绝不能出现白块。
    let lb = client_box(host, list);
    let row = send(list, LB_GETITEMHEIGHT, 0, 0) as i32;
    let blank_top = lb.top + row * 2 + 12;
    let blank_bottom = (lb.bottom - 12).min(ch - 1);
    assert!(blank_bottom > blank_top + 20);
    let mut white_in_list = 0usize;
    let mut dark_side_in_list = 0usize;
    for y in (blank_top..blank_bottom).step_by(4) {
        for x in ((lb.left + 8)..(lb.right - 24)).step_by(4) {
            let px = at(x, y);
            let [b, g, r, _] = px.to_le_bytes();
            if r > 200 && g > 200 && b > 200 {
                white_in_list += 1;
            }
            if near_rgb(px, 0x1d242b, 8) {
                dark_side_in_list += 1;
            }
        }
    }
    assert_eq!(white_in_list, 0, "dark listbox blank area turned white");
    assert!(
        dark_side_in_list > 50,
        "dark listbox blank area missing side fill"
    );

    // 2) 刷新按钮绝无上方主按钮的绿色重影(0x08765d)，且包含清晰文字像素。
    let sb = client_box(host, scan);
    let mut scan_green = 0usize;
    let mut scan_text = 0usize;
    for y in (sb.top + 4)..(sb.bottom - 4) {
        for x in (sb.left + 4)..(sb.right - 4) {
            let px = at(x, y);
            if near_rgb(px, 0x08765d, 14) {
                scan_green += 1;
            }
            let [b, g, r, _] = px.to_le_bytes();
            if r > 140 && g > 140 && b > 140 {
                scan_text += 1;
            }
        }
    }
    assert_eq!(scan_green, 0, "scan button has green ghosting");
    assert!(scan_text >= 20, "scan button label missing ({scan_text})");

    // 3) 弹出按钮独立可见（定位按钮隐藏），且包含清晰文字像素。
    assert_eq!(IsWindowVisible(locate), 0, "locate button overlaps pop");
    assert_ne!(IsWindowVisible(pop), 0, "pop button hidden");
    let pb = client_box(host, pop);
    let mut pop_text = 0usize;
    for y in (pb.top + 4)..(pb.bottom - 4) {
        for x in (pb.left + 4)..(pb.right - 4) {
            let [b, g, r, _] = at(x, y).to_le_bytes();
            if r > 140 && g > 140 && b > 140 {
                pop_text += 1;
            }
        }
    }
    assert!(pop_text >= 30, "pop button label missing ({pop_text})");

    ShowWindowAsync(host, SW_RESTORE);
    wait_for("restored after maximize", || IsZoomed(host) == 0);
    thread::sleep(Duration::from_millis(160));
    assert_fit();
    frame(host, "dark_restored");
    send(active, MOCK_NC_FRAME, 0, 0);
    send(host, WM_EXITSIZEMOVE, 0, 0);
    assert_fit();

    // 验证精致 Direct2D 设置悬浮卡片可打开、渲染并按 Esc 干净关闭。
    PostMessageW(host, WM_COMMAND, 104, 0);
    let mut pop_wnd = null_mut();
    wait_for("settings popover", || {
        pop_wnd = FindWindowW(w!("FocusWindow.Popover"), null());
        !pop_wnd.is_null() && IsWindowVisible(pop_wnd) != 0
    });
    thread::sleep(Duration::from_millis(60));
    frame(pop_wnd, "popover_dark");
    send(pop_wnd, WM_KEYDOWN, VK_ESCAPE as usize, 0);
    wait_for("settings popover closed", || IsWindow(pop_wnd) == 0);

    // 4) 微信内部自绘控制栏联动：最大化/还原 + 最小化。
    PostMessageW(active, MOCK_MAXIMIZE, 0, 0);
    wait_for("child maximize zooms host", || {
        IsZoomed(host) != 0 && IsZoomed(active) == 0
    });
    assert_fit();
    thread::sleep(Duration::from_millis(300));
    PostMessageW(active, MOCK_MAXIMIZE, 0, 0);
    wait_for("second child maximize restores host", || {
        IsZoomed(host) == 0 && IsZoomed(active) == 0
    });
    assert_fit();
    thread::sleep(Duration::from_millis(300));
    PostMessageW(active, MOCK_MINIMIZE, 0, 0);
    wait_for("child minimize iconifies host", || {
        IsIconic(host) != 0 && IsIconic(active) == 0
    });
    ShowWindowAsync(host, SW_RESTORE);
    wait_for("host restored with visible child", || {
        IsIconic(host) == 0 && IsWindowVisible(active) != 0
    });
    assert_fit();
    println!("PASS: dark listbox, buttons without ghosting, zero edge gap, child min/max sync");
}

unsafe fn frame(host: HWND, name: &str) {
    if std::env::var_os("MOW_TEST_FRAMES").is_none() {
        return;
    }
    let mut r = RECT::default();
    GetClientRect(host, &mut r);
    let dc = CreateCompatibleDC(null_mut());
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as _,
            biWidth: r.right,
            biHeight: -r.bottom,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = null_mut();
    let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    assert!(!bmp.is_null());
    let old = SelectObject(dc, bmp);
    PrintWindow(host, dc, 1);
    GdiFlush();
    let mut file = Vec::new();
    let len = (r.right * r.bottom * 4) as u32;
    file.extend_from_slice(b"BM");
    for x in [
        54 + len,
        0u32,
        54,
        40,
        r.right as u32,
        (-r.bottom) as u32,
        0x200001,
        0,
        len,
        0,
        0,
        0,
        0,
    ] {
        file.extend_from_slice(&x.to_le_bytes());
    }
    file.extend_from_slice(std::slice::from_raw_parts(bits as *const u8, len as usize));
    fs::write(format!("work/{name}.bmp"), file).unwrap();
    SelectObject(dc, old);
    DeleteObject(bmp);
    DeleteDC(dc);
}

unsafe fn notification_routes(host: HWND, first: HWND, second: HWND) {
    let icon = || send(host, WM_GETICON, ICON_BIG as _, 0);
    let normal = icon();
    let list = GetDlgItem(host, 101);
    let current = || send(list, LB_GETCURSEL, 0, 0);
    let tray = || send(host, WM_APP + 1, 1, WM_LBUTTONUP as _);
    let shell = RegisterWindowMessageW(w!("SHELLHOOK"));
    let attention = |w: HWND| send(host, shell, (HSHELL_HIGHBIT | HSHELL_REDRAW) as _, w as _);
    let pulse_state = || send(host, WM_APP + 7, 0, 0);
    let total_unread = || (pulse_state() >> 8) as u32;
    // 验证托盘真闪烁交替，且任务栏主图标全程不闪灭（始终等于 normal）。
    let blinking = || {
        wait_for("tray pulse running", || (pulse_state() & 1) != 0);
        wait_for("tray blank frame", || (pulse_state() & 2) != 0);
        assert_eq!(icon(), normal, "taskbar icon must not flash");
        wait_for("tray normal frame", || (pulse_state() & 2) == 0);
        assert_eq!(icon(), normal, "taskbar icon must not flash");
        wait_for("tray next blank frame", || (pulse_state() & 2) != 0);
        assert_eq!(icon(), normal, "taskbar icon must not flash");
    };
    let stopped = || {
        assert_eq!(pulse_state() & 1, 0);
        assert_eq!(icon(), normal);
        thread::sleep(Duration::from_millis(520));
        assert_eq!(pulse_state() & 1, 0);
        assert_eq!(icon(), normal);
    };

    // 验证切走账号及宿主最小化时，嵌入微信均收到 WM_ACTIVATE(WA_INACTIVE) 失活通知（状态 1）。
    wait_for("inactive first received WA_INACTIVE", || {
        send(first, MOCK_ACTIVE_STATE, 0, 0) == 1
    });

    // 关闭到托盘隐藏后，来消息不弹回最小化任务栏按钮，但托盘闪烁且总未读角标至少保底计 1。
    ShowWindowAsync(host, SW_HIDE);
    wait_for("hidden", || IsWindowVisible(host) == 0);
    let owner = send(first, MOCK_TRAY, 0, 0) as HWND;
    assert!(!owner.is_null());
    attention(owner);
    assert_eq!(IsWindowVisible(host), 0);
    assert_eq!(current(), 1);
    assert_eq!(total_unread(), 1);
    blinking();
    tray();
    wait_for("tray opens first", || {
        current() == 0 && IsIconic(host) == 0 && in_host(host, first)
    });
    assert_eq!(total_unread(), 0);
    stopped();

    ShowWindowAsync(host, SW_MINIMIZE);
    wait_for("minimized for taskbar", || IsIconic(host) != 0);
    wait_for("minimized host deactivates embedded weixin", || {
        send(first, MOCK_ACTIVE_STATE, 0, 0) == 1 && send(second, MOCK_ACTIVE_STATE, 0, 0) == 1
    });
    attention(second);
    assert_eq!(total_unread(), 1);
    send(host, WM_SYSCOMMAND, SC_RESTORE as usize, 0);
    wait_for("taskbar restores newest account", || {
        current() == 1 && IsIconic(host) == 0 && in_host(host, second)
    });
    assert_eq!(total_unread(), 0);
    stopped();
    println!("PASS: taskbar restore selects newest account and deactivates child on minimize");

    // 后到的消息优先，另一个账号继续闪烁。两账号均有未读信号时总未读数相加为 2。
    attention(first);
    attention(second);
    attention(first);
    assert_eq!(current(), 1);
    assert_eq!(total_unread(), 2);
    tray();
    assert_eq!(current(), 1);
    assert_eq!(total_unread(), 1);
    blinking();
    tray();
    assert_eq!(current(), 0);
    assert_eq!(total_unread(), 0);
    stopped();

    // 明确的微信窗口激活比最新账号优先。
    ShowWindowAsync(host, SW_MINIMIZE);
    wait_for("minimized for native restore", || IsIconic(host) != 0);
    attention(second);
    attention(first);
    send(second, MOCK_RESTORE, 0, 0);
    wait_for("native activation of older account", || {
        current() == 1 && IsIconic(host) == 0 && in_host(host, second)
    });
    blinking();
    tray();
    assert_eq!(current(), 0);
    stopped();

    // 验证跨账号总未读消息条数累加（3 + 2 = 5），以及单账号新增消息重新触发托盘闪烁。
    send(second, WM_SETTEXT, 0, w!("微信 (3)") as _);
    wait_for("total unread 3", || total_unread() == 3);
    send(first, WM_SETTEXT, 0, w!("微信 (2)") as _);
    wait_for("total unread 5", || total_unread() == 5);
    blinking();
    tray();
    assert_eq!(current(), 0);
    blinking();
    tray();
    assert_eq!(current(), 1);
    stopped();
    send(second, WM_SETTEXT, 0, w!("微信 (4)") as _);
    wait_for("total unread 6", || total_unread() == 6);
    blinking();
    send(first, WM_SETTEXT, 0, w!("微信") as _);
    send(second, WM_SETTEXT, 0, w!("微信") as _);
    wait_for("count reset", || {
        GetWindowTextLengthW(host) <= 16 && total_unread() == 0
    });
    stopped();
    println!("PASS: tray-only pulse, Kettu-style total unread taskbar badge, child deactivation sync, native activation priority");
}

fn test_desktop(tag: &str, test: impl FnOnce(&Path, &Path, &str)) {
    unsafe {
        let label = format!("FocusWindowTest-{tag}-{}", std::process::id());
        let desktop = CreateDesktopW(utf(&label).as_ptr(), null(), null(), 0, GENERIC_ALL, null());
        assert!(
            !desktop.is_null(),
            "desktop: {:?}",
            std::io::Error::last_os_error()
        );
        let old = GetThreadDesktop(GetCurrentThreadId());
        assert_ne!(SetThreadDesktop(desktop), 0);
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let dir = PathBuf::from("work").join(&label);
        fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        let exe = dir.join("FocusWindow.exe");
        let mock = dir.join("Weixin.exe");
        fs::copy(env!("CARGO_BIN_EXE_FocusWindow"), &exe).unwrap();
        fs::copy(std::env::current_exe().unwrap(), &mock).unwrap();
        test(&exe, &mock, &label);
        fs::remove_file(exe).unwrap();
        fs::remove_file(mock).unwrap();
        fs::remove_dir(dir).unwrap();
        SetThreadDesktop(old);
        CloseDesktop(desktop);
    }
}

unsafe fn qq_fills_pane(w: HWND) -> bool {
    let p = rect(GetParent(w));
    let mut origin = POINT::default();
    let mut client = RECT::default();
    ClientToScreen(w, &mut origin);
    GetClientRect(w, &mut client);
    let edge = (4 * GetDpiForWindow(w) as i32 + 48) / 96;
    (
        origin.x + edge,
        origin.y,
        origin.x + client.right - edge,
        origin.y + client.bottom - edge,
    ) == (p.left, p.top, p.right, p.bottom)
}

#[test]
fn qq_native_restore() {
    test_desktop("qq-tray", |exe, mock, label| unsafe {
        let qq = exe.with_file_name("QQ.exe");
        fs::copy(mock, &qq).unwrap();
        let process = spawn(&qq, "--exact mock_qq", label);
        let mut q = null_mut();
        let mut other = null_mut();
        wait_for("two QQ windows ready", || {
            q = FindWindowW(w!("Chrome_WidgetWin_1"), w!("QQ (0)"));
            other = FindWindowW(w!("Chrome_WidgetWin_1"), w!("[0] QQ"));
            !q.is_null() && IsIconic(other) != 0
        });
        let style = |w| GetWindowLongW(w, GWL_EXSTYLE) as u32;
        let tab_bits = WS_EX_APPWINDOW | WS_EX_TOOLWINDOW;
        let original = style(q);
        let independent = style(other);
        let app = spawn(exe, "", label);
        let host = find(&app, w!("FocusWindow.Host"));
        let list = GetDlgItem(host, 101);
        wait_for("QQ only", || send(list, LB_GETCOUNT, 0, 0) == 2);
        let index = usize::from(q > other);
        send(host, WM_APP + 4, index, 0);
        send(host, WM_COMMAND, 107, 0);
        wait_for("one QQ docked", || in_host(host, q));
        assert_eq!(style(q) & tab_bits, WS_EX_TOOLWINDOW);
        ShowWindowAsync(host, SW_MINIMIZE);
        wait_for("minimized", || IsIconic(host) != 0);
        send(q, WM_SETTEXT, 0, w!("QQ (1)") as _);
        wait_for("QQ notification", || send(host, WM_APP + 7, 0, 0) >> 8 == 1);
        send(q, MOCK_RESTORE, 1, 0);
        wait_for("native QQ restore", || {
            IsIconic(host) == 0 && in_host(host, q)
        });
        assert_eq!(style(q) & tab_bits, WS_EX_TOOLWINDOW);
        let shell = RegisterWindowMessageW(w!("SHELLHOOK"));
        let created = |w: HWND| send(host, shell, HSHELL_WINDOWCREATED as _, w as _);
        // 单独模拟唤醒后延迟到达的任务栏注册，不带还原事件。
        send(q, MOCK_RESTORE, 2, 0);
        created(q);
        created(other);
        assert_eq!(style(q) & tab_bits, WS_EX_TOOLWINDOW);
        assert_eq!(style(other), independent);
        assert!(GetParent(other).is_null());
        assert_eq!(send(list, LB_GETCURSEL, 0, 0), index);
        send(host, WM_COMMAND, 108, 0);
        created(q);
        assert!(GetParent(q).is_null());
        assert_eq!(style(q), original);
        send(host, WM_COMMAND, 202, 0);
        assert_eq!(WaitForSingleObject(app.0.hProcess, 4000), WAIT_OBJECT_0);
        PostMessageW(q, WM_CLOSE, 0, 0);
        drop(process);
        fs::remove_file(qq).unwrap();
        fs::remove_file(exe.with_extension("json")).unwrap();
        println!("PASS: QQ-only restore, delayed taskbar request, independent account and detach");
    });
}

#[test]
fn first_dock_qq_notification() {
    test_desktop("cold", |exe, mock, label| unsafe {
        let qq = exe.with_file_name("QQ.exe");
        fs::copy(mock, &qq).unwrap();
        let wx = spawn(mock, "--exact mock_window", label);
        let wechat = find(&wx, w!("Qt51514QWindowIcon"));
        let qq_process = spawn(&qq, "--exact mock_qq", label);
        let mut q = null_mut();
        wait_for("minimized QQ mock ready", || {
            q = FindWindowW(w!("Chrome_WidgetWin_1"), w!("[0] QQ"));
            let mut pid = 0;
            GetWindowThreadProcessId(q, &mut pid);
            pid == qq_process.0.dwProcessId && IsIconic(q) != 0
        });
        assert_eq!(send(q, MOCK_SUB_RENDER, 4, 0), 0);
        let app = spawn(exe, "", label);
        let host = find(&app, w!("FocusWindow.Host"));
        let list = GetDlgItem(host, 101);
        let pulse = || send(host, WM_APP + 7, 0, 0);
        wait_for("QQ + WeChat ready", || {
            IsWindowVisible(host) != 0 && send(list, LB_GETCOUNT, 0, 0) == 3
        });
        send(host, WM_COMMAND, 206, 0);
        send(host, WM_COMMAND, 109, 0);
        assert!(in_host(host, wechat));
        let area = rect(GetParent(wechat));
        ShowWindowAsync(host, SW_MINIMIZE);
        wait_for("first QQ already laid out on minimize", || {
            let p = rect(GetParent(q));
            IsIconic(host) != 0
                && GetAncestor(q, GA_ROOT) != host
                && p.right - p.left == area.right - area.left
                && p.bottom - p.top == area.bottom - area.top
                && qq_fills_pane(q)
        });
        assert_eq!(send(list, LB_GETCURSEL, 0, 0), 0);
        assert_eq!(pulse(), 0);
        send(q, WM_APP, 1, 0);
        wait_for("first unread without ever selecting QQ", || {
            pulse() >> 8 == 1 && pulse() & 1 != 0
        });
        assert_ne!(IsIconic(host), 0);
        assert_eq!(send(list, LB_GETCURSEL, 0, 0), 0);
        send(host, WM_APP + 1, 1, WM_LBUTTONUP as _);
        wait_for("first QQ notification opens matching pane", || {
            in_host(host, q) && qq_fills_pane(q)
        });
        send(q, WM_APP, 0, 0);
        wait_for("first QQ notification clears", || pulse() == 0);
        let index = send(list, LB_GETCURSEL, 0, 0);
        let dpi = GetDpiForWindow(host) as i32;
        let px = |n: i32| (n * dpi + 48) / 96;
        for collapsed in [false, true] {
            if collapsed {
                send(host, WM_COMMAND, 111, 0);
            }
            let row = send(list, LB_GETITEMHEIGHT, 0, 0) as isize;
            let sidebar = px(if collapsed { 68 } else { 214 });
            let controls = client_box(host, GetDlgItem(host, 109));
            let (cw, ch, before) = capture_client(host);
            for i in 0..8 {
                let (item, w) = if i % 2 == 0 { (0, wechat) } else { (index, q) };
                let point = ((item as isize * row + row / 2) << 16) | px(20) as isize;
                send(list, WM_LBUTTONDOWN, 1, point);
                send(list, WM_LBUTTONUP, 0, point);
                wait_for("switch without sidebar overlap", || {
                    in_host(host, w)
                        && client_box(host, GetParent(w)).left == sidebar
                        && (w != q || qq_fills_pane(q))
                });
                let (_, _, frame) = capture_client(host);
                for y in controls.top..ch {
                    let start = (y * cw) as usize;
                    let end = start + sidebar as usize;
                    assert_eq!(
                        &frame[start..end],
                        &before[start..end],
                        "sidebar controls changed at row {y}"
                    );
                }
            }
        }
        send(host, WM_COMMAND, 202, 0);
        assert_eq!(WaitForSingleObject(app.0.hProcess, 4000), WAIT_OBJECT_0);
        assert!(GetParent(q).is_null() && IsIconic(q) != 0);
        PostMessageW(q, WM_CLOSE, 0, 0);
        PostMessageW(wechat, WM_CLOSE, 0, 0);
        drop(qq_process);
        fs::remove_file(qq).unwrap();
        fs::remove_file(exe.with_extension("json")).unwrap();
        println!("PASS: cold QQ dock -> minimize -> unread, clipped edges, expanded and collapsed sidebar stability");
    });
}

#[test]
fn mixed_desktop() {
    test_desktop("mixed", |exe, mock, label| unsafe {
        let qq = exe.with_file_name("QQ.exe");
        fs::copy(mock, &qq).unwrap();
        let wx = spawn(mock, "--exact mock_window", label);
        let wechat = find(&wx, w!("Qt51514QWindowIcon"));
        let qq_process = spawn(&qq, "--exact mock_qq", label);
        let qq_window = |name| {
            let mut w = null_mut();
            wait_for("QQ mock", || {
                w = FindWindowW(w!("Chrome_WidgetWin_1"), name);
                let mut pid = 0;
                GetWindowThreadProcessId(w, &mut pid);
                pid == qq_process.0.dwProcessId
                    && !FindWindowExW(w, null_mut(), w!("Chrome_RenderWidgetHostHWND"), null())
                        .is_null()
            });
            w
        };
        let a = qq_window(w!("QQ (0)"));
        let b = qq_window(w!("[0] QQ"));
        wait_for("QQ starts minimized", || IsIconic(b) != 0);
        let before = rect(a);
        let style = GetWindowLongW(a, GWL_STYLE);
        let exstyle = GetWindowLongW(a, GWL_EXSTYLE);
        let app = spawn(exe, "", label);
        let host = find(&app, w!("FocusWindow.Host"));
        let list = GetDlgItem(host, 101);
        let action = |id| send(host, WM_COMMAND, id, 0);
        let select = |i| send(host, WM_APP + 4, i, 0);
        let pulse = || send(host, WM_APP + 7, 0, 0);
        let tray = || send(host, WM_APP + 1, 1, WM_LBUTTONUP as _);
        let shell = RegisterWindowMessageW(w!("SHELLHOOK"));
        let flash = |w: HWND| send(host, shell, (HSHELL_HIGHBIT | HSHELL_REDRAW) as _, w as _);
        wait_for("one WeChat, two QQ main windows only", || {
            IsWindowVisible(host) != 0 && send(list, LB_GETCOUNT, 0, 0) == 3
        });
        PostMessageW(host, WM_COMMAND, 102, 0);
        let mut pop = null_mut();
        wait_for("application picker", || {
            pop = FindWindowW(w!("FocusWindow.Popover"), w!("添加窗口"));
            !pop.is_null() && IsWindowVisible(pop) != 0 && GetWindow(pop, GW_OWNER) == host
        });
        send(pop, WM_KEYDOWN, VK_DOWN as usize, 0);
        send(pop, WM_KEYDOWN, VK_DOWN as usize, 0);
        frame(pop, "qq_picker");
        send(pop, WM_KEYDOWN, VK_ESCAPE as usize, 0);
        wait_for("picker canceled", || IsWindow(pop) == 0);
        send(a, WM_SETTEXT, 0, w!("QQ (7)") as _);
        flash(b);
        thread::sleep(Duration::from_millis(700));
        assert_eq!(pulse(), 0, "independent QQ notified");
        send(a, WM_SETTEXT, 0, w!("QQ") as _);
        select(1);
        action(107);
        let (first, second) = if GetAncestor(a, GA_ROOT) == host {
            (a, b)
        } else {
            (b, a)
        };
        assert!(in_host(host, first) && GetParent(second).is_null() && GetParent(wechat).is_null());
        action(109);
        for w in [first, second, wechat] {
            assert_eq!(GetAncestor(w, GA_ROOT), host);
            let expected = if w == wechat {
                DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2
            } else {
                DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE
            };
            for child in [w, GetParent(w)] {
                assert_ne!(
                    AreDpiAwarenessContextsEqual(GetWindowDpiAwarenessContext(child), expected),
                    0
                );
            }
        }
        println!("PASS: QQ picker, single + mixed dock, PMv1 and PMv2 retained");
        for (i, w) in [(2, second), (0, wechat), (1, first), (2, second)] {
            select(i);
            let edit = GetDlgItem(w, 42);
            wait_for("mixed focus", || {
                in_host(host, w) && focus(w) == edit && send(list, LB_GETCURSEL, 0, 0) == i
            });
            send(edit, WM_CHAR, b'x' as usize, 1);
        }
        for (w, n) in [(first, 1), (second, 2), (wechat, 1)] {
            assert_eq!(send(GetDlgItem(w, 42), WM_GETTEXTLENGTH, 0, 0), n);
        }
        SetWindowPos(host, null_mut(), 30, 30, 1200, 780, SWP_NOZORDER);
        wait_for("QQ resizes", || qq_fills_pane(second));
        // 即使出现微信样式红点、伪造的角标结果或同线程托盘事件，也不能给 QQ 计数。
        send(second, WM_APP, 1, 0);
        send(host, WM_APP + 2, GetParent(second) as usize, 9);
        flash(send(first, MOCK_TRAY, 0, 0) as HWND);
        flash(send(first, MOCK_TRAY, 1, 0) as HWND);
        thread::sleep(Duration::from_millis(1000));
        assert_eq!(pulse(), 0);
        send(second, WM_APP, 0, 0);
        flash(first);
        assert_eq!(pulse() & 1, 1);
        assert_eq!(pulse() >> 8, 1, "QQ flash without count");
        tray();
        assert!(in_host(host, first));
        assert_eq!(pulse(), 0);
        // 模拟 QQ 的 D3D 消息角标，主窗口标题始终没有数字。
        assert_eq!(send(first, MOCK_SUB_RENDER, 4, 0), 0);
        assert_eq!(send(second, MOCK_SUB_RENDER, 4, 0), 0);
        select(0);
        wait_for("QQ independent surfaces", || {
            let x = GetAncestor(first, GA_ROOT);
            let y = GetAncestor(second, GA_ROOT);
            x != host && y != host && x != y && in_host(host, wechat)
        });
        send(second, WM_APP, 1, 0);
        wait_for("QQ background dot", || {
            pulse() >> 8 == 1 && pulse() & 1 == 1
        });
        thread::sleep(Duration::from_millis(580));
        assert_eq!(pulse() >> 8, 1, "QQ dot leaked to another window");
        tray();
        wait_for("QQ tray target", || {
            in_host(host, second) && pulse() & 1 == 0
        });
        send(second, WM_APP, 0, 0);
        wait_for("read QQ dot clears", || pulse() == 0);
        ShowWindowAsync(host, SW_MINIMIZE);
        wait_for("QQ parked on minimize", || {
            IsIconic(host) != 0 && GetAncestor(second, GA_ROOT) != host
        });
        send(first, WM_APP, 1, 0);
        wait_for("QQ minimized pulse", || {
            pulse() >> 8 == 1 && pulse() & 1 == 1
        });
        assert_ne!(IsIconic(host), 0);
        send(first, WM_SETTEXT, 0, w!("QQ (4)") as _);
        wait_for("QQ count replaces dot", || pulse() >> 8 == 4);
        tray();
        wait_for("QQ restored from minimized", || {
            IsIconic(host) == 0 && in_host(host, first)
        });
        send(first, WM_APP, 0, 0);
        send(first, WM_SETTEXT, 0, w!("QQ") as _);
        wait_for("QQ cleared", || pulse() == 0);
        // 此时后台 QQ 的 D3D 窗口在独立容器里。微信消息更新，也要服从明确的 QQ 还原事件。
        ShowWindowAsync(host, SW_MINIMIZE);
        wait_for("QQ native restore from parked pane", || {
            IsIconic(host) != 0 && GetAncestor(second, GA_ROOT) != host
        });
        flash(second);
        flash(wechat);
        send(second, MOCK_RESTORE, 1, 0);
        wait_for("native QQ wins over newer WeChat", || {
            IsIconic(host) == 0 && in_host(host, second) && send(list, LB_GETCURSEL, 0, 0) == 2
        });
        assert_eq!(pulse() >> 8, 1, "only WeChat should still be pending");
        assert_eq!(
            GetWindowLongW(second, GWL_EXSTYLE) as u32 & (WS_EX_TOOLWINDOW | WS_EX_APPWINDOW),
            WS_EX_TOOLWINDOW
        );
        tray();
        wait_for("remaining WeChat alert", || {
            in_host(host, wechat) && pulse() == 0
        });
        send(first, MOCK_SUB_RENDER, 0, 0);
        send(second, MOCK_SUB_RENDER, 0, 0);
        wait_for("QQ panes returned", || GetAncestor(second, GA_ROOT) == host);
        println!("PASS: QQ D3D badge in background and minimized, correct same-thread account, clear on read");
        ShowWindowAsync(host, SW_MINIMIZE);
        wait_for("mixed host minimized", || IsIconic(host) != 0);
        send(wechat, WM_SETTEXT, 0, w!("微信 (3)") as _);
        wait_for("wechat count", || pulse() >> 8 == 3);
        send(second, WM_SETTEXT, 0, w!("[5] QQ") as _);
        wait_for("QQ count", || pulse() >> 8 == 8);
        tray();
        wait_for("latest QQ restored", || {
            IsIconic(host) == 0 && in_host(host, second)
        });
        assert_eq!(pulse() & 1, 1);
        tray();
        assert!(in_host(host, wechat));
        assert_eq!(pulse() & 1, 0);
        send(wechat, WM_SETTEXT, 0, w!("微信") as _);
        wait_for("only QQ count", || pulse() >> 8 == 5);
        select(2);
        action(108);
        assert!(GetParent(second).is_null());
        assert_eq!(pulse(), 0);
        send(second, WM_SETTEXT, 0, w!("QQ") as _);
        action(107);
        assert_eq!(GetAncestor(second, GA_ROOT), host);
        println!("PASS: same-process QQ focus, resize, mixed unread routing and detach");
        let row = send(list, LB_GETITEMHEIGHT, 0, 0) as isize;
        let point = |n: isize| ((n * row + row / 2) << 16) | 52;
        send(list, WM_LBUTTONDOWN, 1, point(2));
        send(list, WM_MOUSEMOVE, 1, point(0));
        send(list, WM_LBUTTONUP, 0, point(0));
        PostMessageW(host, WM_COMMAND, 105, 0);
        let mut dlg = null_mut();
        wait_for("QQ rename", || {
            dlg = FindWindowW(w!("FocusWindow.Rename"), w!("修改备注"));
            !dlg.is_null() && GetWindow(dlg, GW_OWNER) == host && !GetDlgItem(dlg, 103).is_null()
        });
        send(GetDlgItem(dlg, 103), WM_SETTEXT, 0, w!("工作") as _);
        send(dlg, WM_COMMAND, IDOK as usize, 0);
        let config = exe.with_extension("json");
        wait_for("QQ renamed", || {
            IsWindow(dlg) == 0
                && fs::read_to_string(&config)
                    .unwrap_or_default()
                    .contains("工作")
        });
        let saved: serde_json::Value = serde_json::from_slice(&fs::read(&config).unwrap()).unwrap();
        assert_eq!(saved["order"][0][1], "工作");
        assert_ne!(saved["order"][0][0], saved["order"][2][0]);
        assert!(saved["order"][0][0]
            .as_str()
            .unwrap()
            .ends_with(&format!("-{second:p}")));
        send(second, WM_SETTEXT, 0, w!("QQ (12)") as _);
        wait_for("renamed QQ count", || pulse() >> 8 == 12);
        frame(host, "qq_mixed");
        action(111);
        frame(host, "qq_collapsed");
        action(111);
        send(second, WM_SETTEXT, 0, w!("QQ") as _);
        action(202);
        assert_eq!(WaitForSingleObject(app.0.hProcess, 4000), WAIT_OBJECT_0);
        for w in [a, b, wechat] {
            assert!(GetParent(w).is_null());
        }
        assert_ne!(IsIconic(b), 0);
        assert_eq!(GetWindowLongW(a, GWL_STYLE), style);
        assert_eq!(GetWindowLongW(a, GWL_EXSTYLE), exstyle);
        let after = rect(a);
        assert_eq!(
            (before.left, before.top, before.right, before.bottom),
            (after.left, after.top, after.right, after.bottom)
        );
        let again = spawn(exe, "--startup", label);
        let other = find(&again, w!("FocusWindow.Host"));
        wait_for("mixed startup", || {
            [a, b, wechat]
                .iter()
                .all(|&w| GetAncestor(w, GA_ROOT) == other)
        });
        send(other, WM_COMMAND, 201, 0);
        wait_for("saved QQ order", || in_host(other, second));
        let mut text = [0u16; 128];
        let len = send(
            GetDlgItem(other, 101),
            LB_GETTEXT,
            0,
            text.as_mut_ptr() as _,
        );
        assert!(String::from_utf16_lossy(&text[..len]).starts_with("工作"));
        send(other, WM_COMMAND, 202, 0);
        assert_eq!(WaitForSingleObject(again.0.hProcess, 4000), WAIT_OBJECT_0);
        PostMessageW(a, WM_CLOSE, 0, 0);
        PostMessageW(wechat, WM_CLOSE, 0, 0);
        drop(qq_process);
        fs::remove_file(qq).unwrap();
        fs::remove_file(config).unwrap();
        println!("PASS: QQ drag, note, restart and original window restoration");
    });
}

#[test]
fn isolated_desktop() {
    test_desktop("wechat", |exe, mock, label| {
        unsafe {
            let app = spawn(exe, "", label);
            let host = find(&app, w!("FocusWindow.Host"));
            let list = GetDlgItem(host, 101);
            let action = |id| send(host, WM_COMMAND, id, 0);
            wait_for("host visible", || IsWindowVisible(host) != 0);
            assert_eq!(send(list, LB_GETCOUNT, 0, 0), 0);
            action(205);
            frame(host, "light");
            let a = spawn(mock, "--exact mock_window", label);
            let b = spawn(mock, "--exact mock_window", label);
            let wa = find(&a, w!("Qt51514QWindowIcon"));
            let wb = find(&b, w!("Qt51514QWindowIcon"));
            let orig = [
                (wa, rect(wa), GetWindowLongW(wa, GWL_STYLE)),
                (wb, rect(wb), GetWindowLongW(wb, GWL_STYLE)),
            ];
            action(103);
            wait_for("two main windows", || send(list, LB_GETCOUNT, 0, 0) == 2);
            action(206);
            frame(host, "dark");
            let unread = || GetWindowTextLengthW(host) > 16;
            let pulse = || send(host, WM_APP + 7, 0, 0);
            send(wa, WM_SETTEXT, 0, w!("微信 (6)") as _);
            send(wb, WM_APP, 1, 0);
            thread::sleep(Duration::from_millis(1100));
            assert!(!unread());
            assert_eq!(
                pulse(),
                0,
                "unattached title and dot leaked into notifications"
            );
            send(wa, WM_SETTEXT, 0, w!("微信") as _);
            send(wb, WM_APP, 0, 0);
            println!("PASS: unattached windows excluded from notifications");
            let row = send(list, LB_GETITEMHEIGHT, 0, 0) as isize;
            let point = |n: isize| ((n * row + row / 2) << 16) | 52;
            let click = |i| {
                send(list, WM_LBUTTONDOWN, 1, point(i));
                send(list, WM_LBUTTONUP, 0, point(i));
            };
            // 验证左侧一键接入按钮(109)与添加窗口(102)可见，且多开按钮(110)已移除。
            assert_ne!(IsWindowVisible(GetDlgItem(host, 109)), 0);
            assert_ne!(IsWindowVisible(GetDlgItem(host, 102)), 0);
            assert!(GetDlgItem(host, 110).is_null());
            action(109);
            wait_for("dock all attaches both windows", || {
                GetAncestor(wa, GA_ROOT) == host && GetAncestor(wb, GA_ROOT) == host
            });
            let (first, second) = if in_host(host, wa) {
                (wa, wb)
            } else {
                (wb, wa)
            };
            // 切到第二个账号验证双击/单独接入与切换路径。
            click(1);
            assert!(in_host(host, second));
            println!("PASS: dock all button attaches all free windows at once");
            send(first, WM_SETTEXT, 0, w!("微信 (7)") as _);
            wait_for("inactive title", unread);
            send(first, WM_SETTEXT, 0, w!("微信") as _);
            wait_for("inactive title cleared", || !unread());
            println!("PASS: inactive embedded title");
            send(first, WM_APP, 1, 0);
            wait_for("inactive embedded dot", unread);
            send(first, WM_APP, 0, 0);
            wait_for("inactive embedded dot cleared", || !unread());
            // 验证防串帧：当前选中 second 有红点、底层 first 主窗全黑无红点时，总未读必为 1 绝不串成 2。
            let total_unread = || (send(host, WM_APP + 7, 0, 0) >> 8) as u32;
            send(first, MOCK_SUB_RENDER, 2, 0);
            send(second, WM_APP, 1, 0);
            wait_for("active dot without bleed", || total_unread() == 1);
            thread::sleep(Duration::from_millis(650));
            assert_eq!(total_unread(), 1, "active badge bled onto inactive account");
            send(second, WM_APP, 0, 0);
            wait_for("active dot cleared", || total_unread() == 0);
            // 验证底层 MMUIRenderSubWindow 独立采样：主窗全黑、压在底层非选中（allow_full=false）仍通过子窗独立抓到红点并触发托盘闪烁。
            send(first, MOCK_SUB_RENDER, 1, 0);
            send(first, WM_APP, 1, 0);
            wait_for("sub render dot while buried", || {
                total_unread() == 1 && (send(host, WM_APP + 7, 0, 0) & 1) != 0
            });
            send(first, WM_APP, 0, 0);
            wait_for("sub render dot cleared", || total_unread() == 0);
            send(first, MOCK_SUB_RENDER, 0, 0);
            println!("PASS: inactive embedded red dot, zero cross-pane bleed, buried MMUIRenderSubWindow sampling");
            assert_eq!(
                send(first, MOCK_SUB_RENDER, 3, 0),
                0,
                "create hardware subwindow"
            );
            assert!(
                !FindWindowExW(first, null_mut(), w!("MMUIRenderSubWindowHW"), null()).is_null()
            );
            wait_for("independent background surface", || {
                GetAncestor(first, GA_ROOT) != host
            });
            let surface = GetAncestor(first, GA_ROOT);
            assert_ne!(surface, first);
            assert!(rect(surface).right <= GetSystemMetrics(SM_XVIRTUALSCREEN));
            assert!(in_host(host, second));
            send(first, WM_APP, 1, 0);
            wait_for("hardware dot without native tray flash", || {
                total_unread() == 1 && pulse() & 1 != 0
            });
            send(first, WM_APP, 0, 0);
            wait_for("hardware dot clear", || pulse() == 0);
            click(0);
            wait_for("hardware window restored", || {
                in_host(host, first) && IsWindow(surface) == 0
            });
            ShowWindowAsync(host, SW_MINIMIZE);
            wait_for("minimized hardware isolation", || {
                IsIconic(host) != 0 && GetAncestor(first, GA_ROOT) != host
            });
            assert_eq!(send(second, MOCK_SUB_RENDER, 1, 0), 0);
            send(second, WM_APP, 1, 0);
            wait_for("distinct surfaces while minimized", || {
                GetAncestor(second, GA_ROOT) != host
                    && GetAncestor(first, GA_ROOT) != GetAncestor(second, GA_ROOT)
            });
            wait_for("minimized software unread", || {
                total_unread() == 1 && pulse() & 1 != 0
            });
            send(first, WM_APP, 1, 0);
            wait_for("both accounts unread", || {
                total_unread() == 2 && pulse() & 1 != 0
            });
            send(host, WM_APP + 1, 1, WM_LBUTTONUP as _);
            wait_for("open newest hardware account", || {
                in_host(host, first) && pulse() & 1 != 0
            });
            send(host, WM_APP + 1, 1, WM_LBUTTONUP as _);
            wait_for("open remaining software account", || {
                in_host(host, second) && pulse() & 1 == 0
            });
            send(first, WM_APP, 0, 0);
            send(second, WM_APP, 0, 0);
            wait_for("both samples cleared", || total_unread() == 0);
            for _ in 0..6 {
                click(0);
                assert!(in_host(host, first));
                click(1);
                assert!(in_host(host, second));
            }
            assert_eq!(pulse(), 0);
            send(second, MOCK_SUB_RENDER, 0, 0);
            send(first, MOCK_SUB_RENDER, 0, 0);
            wait_for("reset hardware surface", || {
                GetAncestor(first, GA_ROOT) == host
            });
            println!(
                "PASS: hardware child isolated while inactive/minimized, tray click restores it"
            );
            notification_routes(host, first, second);
            for i in 0..40 {
                click(i % 2);
                let (active, other) = if i % 2 == 0 {
                    (first, second)
                } else {
                    (second, first)
                };
                assert!(in_host(host, active));
                assert!(!in_host(host, other));
                let edit = GetDlgItem(active, 42);
                wait_for("edit focus", || focus(active) == edit);
                send(edit, WM_CHAR, b'x' as usize, 1);
            }
            for w in [first, second] {
                assert_eq!(send(GetDlgItem(w, 42), WM_GETTEXTLENGTH, 0, 0), 20);
            }
            println!("PASS: discovery, 40 switches, input focus + edit isolation");
            let mut bounds = RECT::default();
            for n in 0..8 {
                SetWindowPos(
                    host,
                    null_mut(),
                    60 + n * 5,
                    40 + n * 3,
                    1110 + n * 11,
                    740 + n * 4,
                    SWP_NOZORDER,
                );
                GetClientRect(host, &mut bounds);
                let mut corner = POINT {
                    x: bounds.right,
                    y: bounds.bottom,
                };
                ClientToScreen(host, &mut corner);
                wait_for("fit to host", || {
                    let s = rect(second);
                    (s.right, s.bottom) == (corner.x, corner.y)
                });
            }
            ShowWindowAsync(host, SW_MINIMIZE);
            wait_for("minimize", || IsIconic(host) != 0);
            ShowWindowAsync(host, SW_RESTORE);
            wait_for("restore", || {
                IsIconic(host) == 0 && IsWindowVisible(second) != 0
            });
            render_and_control_checks(host, second);
            send(list, WM_LBUTTONDOWN, 1, point(1));
            send(list, WM_MOUSEMOVE, 1, point(0));
            send(list, WM_LBUTTONUP, 0, point(0));
            assert_eq!(send(list, LB_GETCURSEL, 0, 0), 0);
            let config = exe.with_extension("json");
            let saved: serde_json::Value =
                serde_json::from_slice(&fs::read(&config).unwrap()).unwrap();
            assert_eq!(saved["theme"], 206);
            let mut second_pid = 0u32;
            GetWindowThreadProcessId(second, &mut second_pid);
            assert!(saved["order"][0][0]
                .as_str()
                .unwrap()
                .starts_with(&format!("{second_pid}-")));
            println!("PASS: move, resize, minimize, restore, drag and theme");
            PostMessageW(host, WM_COMMAND, 105, 0);
            let mut dlg = null_mut();
            wait_for("rename dialog", || {
                dlg = FindWindowW(w!("FocusWindow.Rename"), w!("修改备注"));
                !dlg.is_null() && GetWindow(dlg, GW_OWNER) == host
            });
            thread::sleep(Duration::from_millis(60));
            frame(dlg, "rename_dark");
            send(GetDlgItem(dlg, 103), WM_SETTEXT, 0, w!("工作") as _);
            send(dlg, WM_COMMAND, IDOK as usize, 0);
            wait_for("note saved", || {
                fs::read_to_string(&config)
                    .unwrap_or_default()
                    .contains("工作")
            });
            // 导出已设备注（显示「工」与「01」）的展开态截图，以及点击折叠按钮(111)后的折叠态截图并验证微信自动向左扩宽。
            thread::sleep(Duration::from_millis(80));
            frame(host, "sidebar_expanded");
            send(first, WM_SETTEXT, 0, w!("微信 (3)") as _);
            wait_for("unread before collapse", unread);
            action(111);
            let dpi_c = GetDpiForWindow(host).max(96) as i32;
            let collapsed_left = (68 * dpi_c + 48) / 96;
            wait_for("embedded expands left when collapsed", || {
                let mut pt = POINT {
                    x: collapsed_left,
                    y: (68 * dpi_c + 48) / 96,
                };
                ClientToScreen(host, &mut pt);
                let s = rect(second);
                s.left == pt.x
            });
            // 验证折叠后底部 4 个按钮竖直排成一列（x 坐标相同且 y 依次递增）。
            let b_dock_all = client_box(host, GetDlgItem(host, 109));
            let b_launch = client_box(host, GetDlgItem(host, 102));
            let b_scan = client_box(host, GetDlgItem(host, 103));
            let b_menu = client_box(host, GetDlgItem(host, 104));
            assert_eq!(b_dock_all.left, b_launch.left);
            assert_eq!(b_launch.left, b_scan.left);
            assert_eq!(b_scan.left, b_menu.left);
            assert!(b_dock_all.bottom < b_launch.top);
            assert!(b_launch.bottom < b_scan.top);
            assert!(b_scan.bottom < b_menu.top);
            thread::sleep(Duration::from_millis(80));
            frame(host, "sidebar_collapsed");
            send(first, WM_SETTEXT, 0, w!("微信") as _);
            wait_for("unread cleared after collapse", || !unread());
            // 恢复展开态以继续后续测试
            action(111);
            let open_left = (214 * dpi_c + 48) / 96;
            wait_for("embedded returns to expanded width", || {
                let mut pt = POINT {
                    x: open_left,
                    y: (68 * dpi_c + 48) / 96,
                };
                ClientToScreen(host, &mut pt);
                let s = rect(second);
                s.left == pt.x
            });
            println!("PASS: sidebar collapse/expand, note initial badge, vertical icon buttons");
            send(second, WM_SETTEXT, 0, w!("微信 (4)") as _);
            wait_for("pre-detach unread", || total_unread() == 4);
            let old_pane = GetParent(second);
            action(108);
            assert!(GetParent(second).is_null());
            send(host, WM_APP + 2, old_pane as usize, 7);
            thread::sleep(Duration::from_millis(550));
            assert_eq!(pulse(), 0, "stale result after detach");
            send(second, WM_SETTEXT, 0, w!("微信") as _);
            action(107);
            assert_eq!(GetAncestor(second, GA_ROOT), host);
            send(host, WM_APP + 2, old_pane as usize, 7);
            assert_eq!(pulse(), 0, "previous attachment must not affect new one");
            println!("PASS: detach clears unread and rejects stale samples across reattachment");
            send(host, WM_APP + 1, 1, WM_LBUTTONUP as _);
            assert_ne!(IsWindowVisible(host), 0);
            let saved_bounds = rect(host);
            send(first, MOCK_SUB_RENDER, 3, 0);
            wait_for("park before exit", || GetAncestor(first, GA_ROOT) != host);
            let old_surface = GetAncestor(first, GA_ROOT);
            action(202);
            assert_eq!(WaitForSingleObject(app.0.hProcess, 4000), WAIT_OBJECT_0);
            assert_eq!(IsWindow(old_surface), 0);
            send(first, MOCK_SUB_RENDER, 0, 0);
            for (w, r, style) in orig {
                assert!(GetParent(w).is_null());
                let after = rect(w);
                assert_eq!(
                    (after.left, after.top, after.right, after.bottom),
                    (r.left, r.top, r.right, r.bottom)
                );
                assert_eq!(GetWindowLongW(w, GWL_STYLE), style);
            }
            let again = spawn(exe, "--startup", label);
            let other = find(&again, w!("FocusWindow.Host"));
            wait_for("startup attach", || {
                GetAncestor(first, GA_ROOT) == other && GetAncestor(second, GA_ROOT) == other
            });
            send(other, WM_COMMAND, 201, 0);
            wait_for("order and window bounds preserved", || {
                let r = rect(other);
                in_host(other, second)
                    && !in_host(other, first)
                    && (r.left, r.top, r.right, r.bottom)
                        == (
                            saved_bounds.left,
                            saved_bounds.top,
                            saved_bounds.right,
                            saved_bounds.bottom,
                        )
            });
            PostMessageW(first, WM_CLOSE, 0, 0);
            wait_for("closed client removed", || {
                send(GetDlgItem(other, 101), LB_GETCOUNT, 0, 0) == 1
            });
            send(other, WM_COMMAND, 202, 0);
            assert_eq!(WaitForSingleObject(again.0.hProcess, 4000), WAIT_OBJECT_0);
            assert!(GetParent(second).is_null());
            let tray_app = spawn(exe, "", label);
            let tray_host = find(&tray_app, w!("FocusWindow.Host"));
            wait_for("tray test host", || IsWindowVisible(tray_host) != 0);
            send(tray_host, WM_COMMAND, 103, 0);
            wait_for("tray test discovers second", || {
                send(GetDlgItem(tray_host, 101), LB_GETCOUNT, 0, 0) == 1
            });
            send(tray_host, WM_COMMAND, 107, 0);
            wait_for("tray test attaches second", || {
                GetAncestor(second, GA_ROOT) == tray_host
            });
            thread::sleep(Duration::from_millis(300));
            PostMessageW(second, MOCK_HIDE, 0, 0);
            wait_for("child hide triggers host close", || {
                IsWindow(tray_host) == 0 || IsWindowVisible(tray_host) == 0
            });
            if IsWindow(tray_host) != 0 {
                assert_ne!(GetWindowLongW(second, GWL_STYLE) as u32 & WS_VISIBLE, 0);
                send(tray_host, WM_APP + 1, 1, WM_LBUTTONUP as _);
                assert_ne!(IsWindowVisible(tray_host), 0);
                send(tray_host, WM_COMMAND, 202, 0);
                println!("PASS: child close hides host to tray, restores child and exits");
            } else {
                println!("No tray on this desktop: verified child close -> host exit fallback");
            }
            assert_eq!(
                WaitForSingleObject(tray_app.0.hProcess, 4000),
                WAIT_OBJECT_0
            );
            assert!(GetParent(second).is_null());
            assert_ne!(GetWindowLongW(second, GWL_STYLE) as u32 & WS_VISIBLE, 0);
            PostMessageW(second, WM_CLOSE, 0, 0);
            println!(
                "PASS: pop out, reattach, tray callback, exit, startup, ordering, client exit"
            );
            fs::remove_file(config).unwrap();
        }
    });
}

#[test]
fn account_note_and_number_reuse() {
    test_desktop("acct-reuse", |exe, mock, label| unsafe {
        let list_text = |list: HWND, idx: usize| -> String {
            let mut buf = [0u16; 128];
            let len = send(list, LB_GETTEXT, idx, buf.as_mut_ptr() as _);
            String::from_utf16_lossy(&buf[..len.min(buf.len())])
        };
        let a = spawn(mock, "--exact mock_window", label);
        let b = spawn(mock, "--exact mock_window", label);
        let wa = find(&a, w!("Qt51514QWindowIcon"));
        let wb = find(&b, w!("Qt51514QWindowIcon"));
        send(wa, MOCK_ACCOUNT, 1, 0);
        send(wb, MOCK_ACCOUNT, 2, 0);

        let qq = exe.with_file_name("QQ.exe");
        fs::copy(mock, &qq).unwrap();
        let q1_proc = spawn(&qq, "--exact mock_qq", label);
        let mut q1 = null_mut();
        let mut q1_extra = null_mut();
        wait_for("first QQ ready", || {
            q1 = FindWindowW(w!("Chrome_WidgetWin_1"), w!("QQ (0)"));
            q1_extra = FindWindowW(w!("Chrome_WidgetWin_1"), w!("[0] QQ"));
            !q1.is_null() && !q1_extra.is_null()
        });
        ShowWindowAsync(q1_extra, SW_HIDE);
        wait_for("first QQ extra hidden", || IsWindowVisible(q1_extra) == 0);
        send(q1, MOCK_ACCOUNT, 3, 0);

        let app = spawn(exe, "", label);
        let host = find(&app, w!("FocusWindow.Host"));
        let list = GetDlgItem(host, 101);
        wait_for("three clients discovered", || {
            send(list, LB_GETCOUNT, 0, 0) == 3
        });
        assert!(list_text(list, 2).starts_with("QQ 3，"));

        // 等待异步 UIA 识别完成后，给第 3 项（QQ，账号 Alice）改备注为「主力QQ」。
        thread::sleep(Duration::from_millis(500));
        send(host, WM_APP + 4, 2, 0);
        PostMessageW(host, WM_COMMAND, 105, 0);
        let mut dlg = null_mut();
        wait_for("rename dialog", || {
            dlg = FindWindowW(w!("FocusWindow.Rename"), w!("修改备注"));
            !dlg.is_null() && !GetDlgItem(dlg, 103).is_null()
        });
        send(GetDlgItem(dlg, 103), WM_SETTEXT, 0, w!("主力QQ") as _);
        send(dlg, WM_COMMAND, IDOK as usize, 0);
        let config = exe.with_extension("json");
        wait_for("account note saved", || {
            IsWindow(dlg) == 0
                && fs::read_to_string(&config)
                    .unwrap_or_default()
                    .contains("qq:account:Alice")
        });

        // 1) 关闭旧 QQ 进程 -> 剩余 2 个微信；再新开一个无备注微信，默认编号必须复用空闲的 3（不涨成 4）。
        drop(q1_proc);
        wait_for("old QQ removed", || send(list, LB_GETCOUNT, 0, 0) == 2);
        let c = spawn(mock, "--exact mock_window", label);
        let wc = find(&c, w!("Qt51514QWindowIcon"));
        send(host, WM_COMMAND, 103, 0);
        wait_for("third wechat reuses number 3", || {
            send(list, LB_GETCOUNT, 0, 0) == 3 && list_text(list, 2).starts_with("微信 3，")
        });
        drop(c);
        wait_for("third wechat removed", || {
            send(list, LB_GETCOUNT, 0, 0) == 2
        });

        // 2) 全新进程重登同一个 QQ 账号（全新 PID 与 HWND），自动恢复备注「主力QQ」，且不串到同名微信 Alice。
        let q2_proc = spawn(&qq, "--exact mock_qq", label);
        let mut q2 = null_mut();
        let mut q2_extra = null_mut();
        wait_for("relogged QQ ready", || {
            q2 = FindWindowW(w!("Chrome_WidgetWin_1"), w!("QQ (0)"));
            q2_extra = FindWindowW(w!("Chrome_WidgetWin_1"), w!("[0] QQ"));
            !q2.is_null() && !q2_extra.is_null()
        });
        ShowWindowAsync(q2_extra, SW_HIDE);
        wait_for("relogged QQ extra hidden", || {
            IsWindowVisible(q2_extra) == 0
        });
        send(q2, MOCK_ACCOUNT, 3, 0);
        send(host, WM_COMMAND, 103, 0);
        wait_for("relogged QQ auto-restores saved account note", || {
            send(list, LB_GETCOUNT, 0, 0) == 3 && list_text(list, 2).starts_with("主力QQ，")
        });
        assert!(!list_text(list, 0).starts_with("主力QQ，"));
        assert!(!list_text(list, 1).starts_with("主力QQ，"));

        send(host, WM_COMMAND, 202, 0);
        assert_eq!(WaitForSingleObject(app.0.hProcess, 4000), WAIT_OBJECT_0);
        let _ = (wa, wb, wc);
        drop(q2_proc);
        drop(a);
        drop(b);
        fs::remove_file(qq).unwrap();
        fs::remove_file(config).unwrap();
        println!("PASS: free smallest number reuse and cross-restart UIA account note memory");
    });
}

#[test]
fn tray_click_focuses_unread_session() {
    test_desktop("tray-session", |exe, mock, label| unsafe {
        let wx_proc = spawn(mock, "--exact mock_window", label);
        let wx = find(&wx_proc, w!("Qt51514QWindowIcon"));
        send(wx, MOCK_SESSIONS, 1, 0);

        let qq = exe.with_file_name("QQ.exe");
        fs::copy(mock, &qq).unwrap();
        let qq_proc = spawn(&qq, "--exact mock_qq", label);
        let mut qq_w = null_mut();
        let mut qq_extra = null_mut();
        wait_for("QQ mock ready", || {
            qq_w = FindWindowW(w!("Chrome_WidgetWin_1"), w!("QQ (0)"));
            qq_extra = FindWindowW(w!("Chrome_WidgetWin_1"), w!("[0] QQ"));
            !qq_w.is_null() && !qq_extra.is_null()
        });
        ShowWindowAsync(qq_extra, SW_HIDE);
        wait_for("QQ extra hidden", || IsWindowVisible(qq_extra) == 0);
        send(qq_w, MOCK_SESSIONS, 2, 0);

        let app = spawn(exe, "", label);
        let host = find(&app, w!("FocusWindow.Host"));
        let list = GetDlgItem(host, 101);
        wait_for("two clients discovered", || {
            send(list, LB_GETCOUNT, 0, 0) == 2
        });
        send(host, WM_COMMAND, 109, 0);
        wait_for("both attached", || {
            GetAncestor(wx, GA_ROOT) == host && GetAncestor(qq_w, GA_ROOT) == host
        });

        // 1) 无新消息时点击托盘或手动切侧栏，不自动改当前对话。
        send(host, WM_APP + 1, 1, WM_LBUTTONUP as _);
        send(host, WM_APP + 4, 1, 0);
        wait_for("switched to QQ manually", || in_host(host, qq_w));
        thread::sleep(Duration::from_millis(320));
        assert_eq!(send(wx, MOCK_LAST_SESSION, 0, 0), 0);
        assert_eq!(send(qq_w, MOCK_LAST_SESSION, 0, 0), 0);

        // 2) 微信来新消息，点击 Focus Window 托盘图标后跳过免打扰(101)并切到首个普通未读(102)。
        send(wx, WM_SETTEXT, 0, w!("微信 (1)") as _);
        wait_for("wechat pending unread", || {
            send(host, WM_APP + 7, 0, 0) & 1 != 0
        });
        send(host, WM_APP + 1, 1, WM_LBUTTONUP as _);
        wait_for("wechat focuses first normal unread session", || {
            in_host(host, wx) && send(wx, MOCK_LAST_SESSION, 0, 0) == 102
        });
        send(wx, WM_SETTEXT, 0, w!("微信") as _);
        wait_for("wechat unread cleared", || {
            send(host, WM_APP + 7, 0, 0) == 0
        });

        // 3) QQ 来新消息，点击 Focus Window 托盘图标后跳过灰角标(201)并切到红角标普通未读(202)。
        send(qq_w, WM_SETTEXT, 0, w!("QQ (2)") as _);
        wait_for("qq pending unread", || {
            send(host, WM_APP + 7, 0, 0) & 1 != 0
        });
        send(host, WM_APP + 1, 1, WM_LBUTTONUP as _);
        wait_for("qq focuses red-badge unread session", || {
            in_host(host, qq_w) && send(qq_w, MOCK_LAST_SESSION, 0, 0) == 202
        });
        send(qq_w, WM_SETTEXT, 0, w!("QQ (0)") as _);
        wait_for("qq unread cleared", || send(host, WM_APP + 7, 0, 0) == 0);

        // 4) 有新消息时通过侧栏手动切账号，不触发自动跳转会话。
        send(wx, MOCK_LAST_SESSION, 1, 0);
        send(wx, WM_SETTEXT, 0, w!("微信 (3)") as _);
        wait_for("wechat unread again", || {
            send(host, WM_APP + 7, 0, 0) & 1 != 0
        });
        send(host, WM_APP + 4, 0, 0);
        wait_for("switched to wechat via sidebar", || in_host(host, wx));
        thread::sleep(Duration::from_millis(320));
        assert_eq!(send(wx, MOCK_LAST_SESSION, 0, 0), 0);

        send(host, WM_COMMAND, 202, 0);
        assert_eq!(WaitForSingleObject(app.0.hProcess, 4000), WAIT_OBJECT_0);
        drop(qq_proc);
        drop(wx_proc);
        fs::remove_file(qq).unwrap();
        let config = exe.with_extension("json");
        let _ = fs::remove_file(config);
        println!("PASS: tray click jumps to normal unread session on WeChat & QQ");
    });
}
