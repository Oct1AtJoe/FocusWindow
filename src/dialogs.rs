use super::*;
use client::Kind;
use ui::{
    apply_rounded_window, clamp_to_monitor, palette, rect, scale, Canvas, PopoverIcon, F_ACC,
    F_BTN, F_HEAD, F_MENU, F_SUB, F_SUB_C,
};

#[derive(Clone)]
pub struct ManageRow {
    pub id: u64,
    pub kind: Kind,
    pub name: String,
    pub pid: u32,
    pub embedded: bool,
    pub failed: Option<&'static str>,
}

#[derive(Clone)]
pub struct SettingsSnap {
    pub theme: usize,
    pub dark: bool,
    pub collapsed: bool,
    pub autostart: bool,
    pub auto_attach: bool,
    pub status: Option<String>,
}

pub enum SettingsAction {
    SetTheme(usize),
    ToggleSidebar,
    ToggleAutostart,
    ToggleAutoAttach,
    OpenManage,
    OpenShortcuts,
    RequestExit,
}

pub enum ManageAction {
    Refresh,
    OpenAdd,
    BackSettings,
    Attach(u64),
    Detach(u64),
    Locate(u64),
    AttachAll(Vec<u64>),
}

pub enum AddAction {
    Launch(Kind),
    Attach(u64),
    Locate(u64),
    Refresh,
}

// =========================================================================
// 1. 通用 400 DIP 显式二次确认弹窗（用于退出应用、开启自启、授权自启自动接入）
// =========================================================================
struct ConfirmState {
    dark: bool,
    title: String,
    body: String,
    confirm_label: String,
    danger: bool,
    hover: i32,
    accepted: bool,
    done: bool,
    canvas: Canvas,
}

fn confirm_hit(dx: f32, dy: f32) -> i32 {
    if (352.0..=384.0).contains(&dx) && (18.0..=50.0).contains(&dy) {
        1
    } else if (194.0..=278.0).contains(&dx) && (144.0..=182.0).contains(&dy) {
        2
    } else if (288.0..=376.0).contains(&dx) && (144.0..=182.0).contains(&dy) {
        3
    } else {
        0
    }
}

unsafe fn paint_confirm(w: HWND, dc: HDC, st: &mut ConfirmState) {
    let r = rect(w);
    let dpi = GetDpiForWindow(w).max(96);
    if !st.canvas.begin(dc, r, dpi) {
        return;
    }
    let s = 96.0 / dpi as f32;
    let (cw, ch) = (r.right as f32 * s, r.bottom as f32 * s);
    let p = palette(st.dark);
    st.canvas.clear(p.paper);
    if !p.dark || p.high_contrast {
        st.canvas
            .stroke([0.5, 0.5, (cw - 1.0).max(0.0), (ch - 1.0).max(0.0)], 16.0, 1.0, p.divider);
    }
    st.canvas.text(&st.title, [24.0, 20.0, 316.0, 28.0], F_HEAD, p.ink);
    if st.hover == 1 {
        st.canvas.fill([352.0, 18.0, 32.0, 32.0], 16.0, p.hover);
    }
    st.canvas.text("×", [352.0, 17.0, 32.0, 32.0], F_BTN, p.minor);
    let mut y = 62.0;
    for line in st.body.lines() {
        st.canvas.text(line, [24.0, y, cw - 48.0, 22.0], F_SUB, p.minor);
        y += 22.0;
    }
    st.canvas.fill(
        [194.0, 144.0, 84.0, 38.0],
        19.0,
        if st.hover == 2 { p.hover } else { p.muted },
    );
    st.canvas.text("取消", [194.0, 144.0, 84.0, 38.0], F_BTN, p.ink);
    let ok_bg = if st.danger {
        if st.hover == 3 { 0xD93654 } else { p.badge }
    } else if st.hover == 3 {
        p.indicator
    } else {
        p.accent
    };
    let ok_fg = if st.danger { 0xFFFFFF } else { p.on_accent };
    st.canvas.fill([288.0, 144.0, 88.0, 38.0], 19.0, ok_bg);
    st.canvas
        .text(&st.confirm_label, [288.0, 144.0, 88.0, 38.0], F_BTN, ok_fg);
    st.canvas.finish(w);
}

unsafe extern "system" fn confirm_proc(w: HWND, m: u32, wp: usize, lp: isize) -> isize {
    let ptr = GetWindowLongPtrW(w, GWLP_USERDATA) as *mut ConfirmState;
    if ptr.is_null() {
        return DefWindowProcW(w, m, wp, lp);
    }
    let st = &mut *ptr;
    match m {
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(w, &mut ps);
            paint_confirm(w, dc, st);
            EndPaint(w, &ps);
            return 0;
        }
        WM_PRINTCLIENT => {
            paint_confirm(w, wp as HDC, st);
            return 0;
        }
        WM_MOUSEMOVE => {
            let dpi = GetDpiForWindow(w).max(96) as f32;
            let hit = confirm_hit(
                (lp & 0xffff) as i16 as f32 * 96.0 / dpi,
                ((lp >> 16) as i16 as f32) * 96.0 / dpi,
            );
            if st.hover != hit {
                st.hover = hit;
                InvalidateRect(w, null(), 0);
            }
            return 0;
        }
        WM_LBUTTONUP => {
            let dpi = GetDpiForWindow(w).max(96) as f32;
            match confirm_hit(
                (lp & 0xffff) as i16 as f32 * 96.0 / dpi,
                ((lp >> 16) as i16 as f32) * 96.0 / dpi,
            ) {
                1 | 2 => {
                    st.done = true;
                    PostMessageW(w, WM_NULL, 0, 0);
                }
                3 => {
                    st.accepted = true;
                    st.done = true;
                    PostMessageW(w, WM_NULL, 0, 0);
                }
                _ => {}
            }
            return 0;
        }
        WM_COMMAND => match wp as u16 {
            x if x == IDOK as u16 => {
                st.accepted = true;
                st.done = true;
                PostMessageW(w, WM_NULL, 0, 0);
                return 0;
            }
            x if x == IDCANCEL as u16 => {
                st.done = true;
                PostMessageW(w, WM_NULL, 0, 0);
                return 0;
            }
            _ => {}
        },
        WM_KEYDOWN if wp as u16 == VK_RETURN => {
            st.accepted = true;
            st.done = true;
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
        _ => {}
    }
    DefWindowProcW(w, m, wp, lp)
}

pub unsafe fn show_confirm(
    owner: HWND,
    dark: bool,
    title: &str,
    body: &str,
    confirm_label: &str,
    danger: bool,
) -> bool {
    let Ok(canvas) = Canvas::new() else { return false };
    let module = GetModuleHandleW(null());
    let cls = w!("FocusWindow.Confirm");
    let wc = WNDCLASSW {
        hInstance: module,
        lpfnWndProc: Some(confirm_proc),
        lpszClassName: cls,
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        ..Default::default()
    };
    RegisterClassW(&wc);
    let dpi = GetDpiForWindow(owner).max(96) as i32;
    let (dw, dh) = (scale(400, dpi), scale(206, dpi));
    let mut hr = RECT::default();
    GetWindowRect(owner, &mut hr);
    let (x, y) = clamp_to_monitor(
        (hr.left + hr.right - dw) / 2,
        (hr.top + hr.bottom - dh) / 2,
        dw,
        dh,
        POINT {
            x: (hr.left + hr.right) / 2,
            y: (hr.top + hr.bottom) / 2,
        },
    );
    let mut state = ConfirmState {
        dark,
        title: title.to_owned(),
        body: body.to_owned(),
        confirm_label: confirm_label.to_owned(),
        danger,
        hover: 0,
        accepted: false,
        done: false,
        canvas,
    };
    let dlg = CreateWindowExW(
        0,
        cls,
        wide(title).as_ptr(),
        WS_POPUP | WS_CLIPCHILDREN,
        x,
        y,
        dw,
        dh,
        owner,
        null_mut(),
        module,
        null(),
    );
    if dlg.is_null() {
        return false;
    }
    SetWindowLongPtrW(dlg, GWLP_USERDATA, (&mut state as *mut ConfirmState) as isize);
    apply_rounded_window(dlg, dark, palette(dark));
    EnableWindow(owner, 0);
    ShowWindow(dlg, SW_SHOW);
    SetForegroundWindow(dlg);
    SetFocus(dlg);
    let mut msg = MSG::default();
    while !state.done && IsWindow(dlg) != 0 && GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    EnableWindow(owner, 1);
    if IsWindow(dlg) != 0 {
        SetWindowLongPtrW(dlg, GWLP_USERDATA, 0);
        DestroyWindow(dlg);
    }
    SetForegroundWindow(owner);
    state.accepted
}

// =========================================================================
// 2. 432 DIP 设置弹窗（对齐 orbit.html#settings，排除重置示例与模拟发送）
// =========================================================================
struct SettingsState<'a> {
    snap: SettingsSnap,
    hover: i32,
    done: bool,
    next: Option<SettingsAction>,
    canvas: Canvas,
    on_action: &'a mut dyn FnMut(HWND, SettingsAction) -> SettingsSnap,
}

unsafe fn draw_switch(c: &Canvas, x: f32, y: f32, on: bool, p: ui::Palette) {
    let (tw, th) = (38.0, 23.0);
    c.fill([x, y, tw, th], th / 2.0, if on { p.accent } else if p.dark { 0x757575 } else { p.minor });
    let knob_x = if on { x + tw - 11.5 } else { x + 11.5 };
    let knob_rgb = if on {
        p.on_accent
    } else if p.dark {
        0xE4E4E4
    } else {
        p.paper
    };
    c.dot(knob_x, y + th / 2.0, 8.5, knob_rgb);
}

// hit codes:
// 1=close, 2=done, 3=exit, 10=system, 11=light, 12=dark,
// 20=toggle sidebar, 21=toggle autostart, 22=toggle auto_attach,
// 30=manage windows, 31=shortcuts
fn settings_hit(dx: f32, dy: f32) -> i32 {
    if (380.0..=412.0).contains(&dx) && (18.0..=50.0).contains(&dy) {
        return 1;
    }
    if (86.0..=152.0).contains(&dy) {
        if (24.0..=146.0).contains(&dx) {
            return 10;
        }
        if (154.0..=276.0).contains(&dx) {
            return 11;
        }
        if (284.0..=408.0).contains(&dx) {
            return 12;
        }
    }
    if (168.0..=226.0).contains(&dy) && (24.0..=408.0).contains(&dx) {
        return 20;
    }
    if (226.0..=284.0).contains(&dy) && (24.0..=408.0).contains(&dx) {
        return 21;
    }
    if (284.0..=342.0).contains(&dy) && (24.0..=408.0).contains(&dx) {
        return 22;
    }
    if (356.0..=388.0).contains(&dy) {
        if (24.0..=112.0).contains(&dx) {
            return 30;
        }
        if (156.0..=236.0).contains(&dx) {
            return 31;
        }
    }
    if (456.0..=494.0).contains(&dy) {
        if (24.0..=110.0).contains(&dx) {
            return 3;
        }
        if (324.0..=408.0).contains(&dx) {
            return 2;
        }
    }
    0
}

unsafe fn paint_settings(w: HWND, dc: HDC, st: &mut SettingsState<'_>) {
    let r = rect(w);
    let dpi = GetDpiForWindow(w).max(96);
    if !st.canvas.begin(dc, r, dpi) {
        return;
    }
    let s = 96.0 / dpi as f32;
    let (cw, ch) = (r.right as f32 * s, r.bottom as f32 * s);
    let p = palette(st.snap.dark);
    st.canvas.clear(p.paper);
    if !p.dark || p.high_contrast {
        st.canvas
            .stroke([0.5, 0.5, (cw - 1.0).max(0.0), (ch - 1.0).max(0.0)], 18.0, 1.0, p.divider);
    }
    st.canvas.text("设置", [24.0, 20.0, 240.0, 28.0], F_HEAD, p.ink);
    if st.hover == 1 {
        st.canvas.fill([380.0, 18.0, 32.0, 32.0], 16.0, p.hover);
    }
    st.canvas.text("×", [380.0, 17.0, 32.0, 32.0], F_BTN, p.minor);

    st.canvas.text("颜色模式", [24.0, 58.0, 120.0, 22.0], F_MENU, p.ink);
    for (hit, x, label, icon, active) in [
        (
            10,
            24.0,
            "跟随系统",
            PopoverIcon::ThemeSystem,
            !matches!(st.snap.theme, desktop::LIGHT | desktop::DARK),
        ),
        (11, 154.0, "浅色", PopoverIcon::ThemeLight, st.snap.theme == desktop::LIGHT),
        (12, 284.0, "深色", PopoverIcon::ThemeDark, st.snap.theme == desktop::DARK),
    ] {
        let box_ = [x, 86.0, 122.0, 66.0];
        let bg = if active && p.dark {
            0x383C46
        } else if st.hover == hit {
            p.hover
        } else {
            p.muted
        };
        st.canvas.fill(box_, 16.0, bg);
        if active {
            st.canvas.stroke(
                [box_[0] + 0.75, box_[1] + 0.75, box_[2] - 1.5, box_[3] - 1.5],
                15.25,
                1.5,
                p.accent,
            );
        }
        let fg = if active { p.accent } else { p.ink };
        st.canvas.draw_menu_icon(icon, x + 61.0, 108.0, fg);
        st.canvas.text(label, [x + 4.0, 124.0, 114.0, 22.0], F_SUB_C, fg);
    }

    for (hit, y, title, desc, on) in [
        (20, 168.0, "展开账号侧栏", "显示备注、平台与窗口状态", !st.snap.collapsed),
        (21, 226.0, "开机自动启动", "登录 Windows 时在后台启动 Focus Window", st.snap.autostart),
        (
            22,
            284.0,
            "自启时自动接入候选窗口",
            "仅开机自启时自动接入新发现窗口（需确认授权）",
            st.snap.auto_attach,
        ),
    ] {
        if st.hover == hit {
            st.canvas.fill([18.0, y + 3.0, cw - 36.0, 52.0], 12.0, p.hover);
        }
        st.canvas.text(title, [24.0, y + 8.0, 326.0, 22.0], F_MENU, p.ink);
        st.canvas.text(desc, [24.0, y + 30.0, 326.0, 18.0], F_SUB, p.minor);
        draw_switch(&st.canvas, cw - 24.0 - 38.0, y + 17.0, on, p);
        st.canvas.fill([24.0, y + 57.0, cw - 48.0, 1.0], 0.0, p.divider);
    }

    for (hit, x, w_, label) in [(30, 24.0, 88.0, "窗口管理"), (31, 156.0, 80.0, "快捷键")] {
        if st.hover == hit {
            st.canvas.fill([x - 8.0, 356.0, w_ + 16.0, 32.0], 14.0, p.hover);
        }
        st.canvas.text(label, [x, 356.0, w_, 32.0], F_MENU, p.accent);
    }

    if let Some(msg) = &st.snap.status {
        st.canvas.text(msg, [24.0, 398.0, cw - 48.0, 20.0], F_SUB, p.danger);
    } else {
        st.canvas.text("Focus Window · 灵动悬浮", [24.0, 398.0, cw - 48.0, 20.0], F_SUB, p.minor);
        st.canvas.text(
            "配置保存于程序同目录 FocusWindow.json，不含聊天内容。",
            [24.0, 418.0, cw - 48.0, 20.0],
            F_SUB,
            p.minor,
        );
    }

    if st.hover == 3 {
        st.canvas.fill([18.0, 456.0, 96.0, 38.0], 19.0, p.hover);
    }
    st.canvas.text("退出应用", [24.0, 456.0, 84.0, 38.0], F_MENU, p.danger);
    st.canvas.fill(
        [324.0, 456.0, 84.0, 38.0],
        19.0,
        if st.hover == 2 { p.indicator } else { p.accent },
    );
    st.canvas.text("完成", [324.0, 456.0, 84.0, 38.0], F_BTN, p.on_accent);
    st.canvas.finish(w);
}

unsafe extern "system" fn settings_proc(w: HWND, m: u32, wp: usize, lp: isize) -> isize {
    let ptr = GetWindowLongPtrW(w, GWLP_USERDATA) as *mut SettingsState<'static>;
    if ptr.is_null() {
        return DefWindowProcW(w, m, wp, lp);
    }
    let st = &mut *ptr;
    match m {
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(w, &mut ps);
            paint_settings(w, dc, st);
            EndPaint(w, &ps);
            return 0;
        }
        WM_PRINTCLIENT => {
            paint_settings(w, wp as HDC, st);
            return 0;
        }
        WM_NCHITTEST => {
            let mut pt = POINT {
                x: (lp & 0xffff) as i16 as i32,
                y: ((lp >> 16) & 0xffff) as i16 as i32,
            };
            ScreenToClient(w, &mut pt);
            let dpi = GetDpiForWindow(w).max(96) as f32;
            let (dx, dy) = (pt.x as f32 * 96.0 / dpi, pt.y as f32 * 96.0 / dpi);
            if dy < 54.0 && settings_hit(dx, dy) == 0 {
                return HTCAPTION as isize;
            }
            return HTCLIENT as isize;
        }
        WM_MOUSEMOVE => {
            let dpi = GetDpiForWindow(w).max(96) as f32;
            let hit = settings_hit(
                (lp & 0xffff) as i16 as f32 * 96.0 / dpi,
                ((lp >> 16) as i16 as f32) * 96.0 / dpi,
            );
            if st.hover != hit {
                st.hover = hit;
                InvalidateRect(w, null(), 0);
            }
            return 0;
        }
        WM_LBUTTONUP => {
            let dpi = GetDpiForWindow(w).max(96) as f32;
            match settings_hit(
                (lp & 0xffff) as i16 as f32 * 96.0 / dpi,
                ((lp >> 16) as i16 as f32) * 96.0 / dpi,
            ) {
                1 | 2 => {
                    st.done = true;
                    PostMessageW(w, WM_NULL, 0, 0);
                }
                3 => {
                    st.next = Some(SettingsAction::RequestExit);
                    st.done = true;
                    PostMessageW(w, WM_NULL, 0, 0);
                }
                10 => {
                    st.snap = (st.on_action)(w, SettingsAction::SetTheme(desktop::SYSTEM));
                    apply_rounded_window(w, st.snap.dark, palette(st.snap.dark));
                    InvalidateRect(w, null(), 0);
                }
                11 => {
                    st.snap = (st.on_action)(w, SettingsAction::SetTheme(desktop::LIGHT));
                    apply_rounded_window(w, st.snap.dark, palette(st.snap.dark));
                    InvalidateRect(w, null(), 0);
                }
                12 => {
                    st.snap = (st.on_action)(w, SettingsAction::SetTheme(desktop::DARK));
                    apply_rounded_window(w, st.snap.dark, palette(st.snap.dark));
                    InvalidateRect(w, null(), 0);
                }
                20 => {
                    st.snap = (st.on_action)(w, SettingsAction::ToggleSidebar);
                    InvalidateRect(w, null(), 0);
                }
                21 => {
                    st.snap = (st.on_action)(w, SettingsAction::ToggleAutostart);
                    InvalidateRect(w, null(), 0);
                }
                22 => {
                    st.snap = (st.on_action)(w, SettingsAction::ToggleAutoAttach);
                    InvalidateRect(w, null(), 0);
                }
                30 => {
                    st.next = Some(SettingsAction::OpenManage);
                    st.done = true;
                    PostMessageW(w, WM_NULL, 0, 0);
                }
                31 => {
                    st.next = Some(SettingsAction::OpenShortcuts);
                    st.done = true;
                    PostMessageW(w, WM_NULL, 0, 0);
                }
                _ => {}
            }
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
        _ => {}
    }
    DefWindowProcW(w, m, wp, lp)
}

pub unsafe fn show_settings(
    host: HWND,
    init: SettingsSnap,
    on_action: &mut dyn FnMut(HWND, SettingsAction) -> SettingsSnap,
) -> Option<SettingsAction> {
    let Ok(canvas) = Canvas::new() else { return None };
    let module = GetModuleHandleW(null());
    let cls = w!("FocusWindow.Settings");
    let wc = WNDCLASSW {
        hInstance: module,
        lpfnWndProc: Some(settings_proc),
        lpszClassName: cls,
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        ..Default::default()
    };
    RegisterClassW(&wc);
    let dpi = GetDpiForWindow(host).max(96) as i32;
    let (dw, dh) = (scale(432, dpi), scale(518, dpi));
    let mut hr = RECT::default();
    GetWindowRect(host, &mut hr);
    let (x, y) = clamp_to_monitor(
        (hr.left + hr.right - dw) / 2,
        (hr.top + hr.bottom - dh) / 2,
        dw,
        dh,
        POINT {
            x: (hr.left + hr.right) / 2,
            y: (hr.top + hr.bottom) / 2,
        },
    );
    let dark = init.dark;
    let mut state = SettingsState {
        snap: init,
        hover: 0,
        done: false,
        next: None,
        canvas,
        on_action,
    };
    let dlg = CreateWindowExW(
        0,
        cls,
        w!("设置"),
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
    SetWindowLongPtrW(dlg, GWLP_USERDATA, (&mut state as *mut SettingsState<'_>) as isize);
    apply_rounded_window(dlg, dark, palette(dark));
    EnableWindow(host, 0);
    ShowWindow(dlg, SW_SHOW);
    SetForegroundWindow(dlg);
    SetFocus(dlg);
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
    state.next
}

// =========================================================================
// 3. 400 DIP 窗口管理弹窗（对齐 orbit.html#manage，含 PID、实时刷新与批量防重入）
// =========================================================================
struct ManageState<'a> {
    dark: bool,
    rows: Vec<ManageRow>,
    status: String,
    scroll: f32,
    hover: i32,
    busy: bool,
    done: bool,
    next: Option<ManageAction>,
    canvas: Canvas,
    on_action: &'a mut dyn FnMut(ManageAction) -> (Vec<ManageRow>, String),
}

// hit codes:
// 1=close, 2=refresh, 3=add, 4=back settings, 5=primary (attach all / done)
// 100 + i*2 = row primary (detach/attach/retry), 100 + i*2 + 1 = row locate
fn manage_hit(st: &ManageState<'_>, dx: f32, dy: f32) -> i32 {
    if (352.0..=384.0).contains(&dx) && (18.0..=50.0).contains(&dy) {
        return 1;
    }
    if (88.0..=334.0).contains(&dy) {
        for (i, row) in st.rows.iter().enumerate() {
            let y = 88.0 + i as f32 * 60.0 - st.scroll;
            if dy >= y && dy < y + 60.0 {
                if (312.0..=376.0).contains(&dx) && (y + 12.0..=y + 46.0).contains(&dy) {
                    return 100 + (i as i32) * 2;
                }
                if !row.embedded && (246.0..=304.0).contains(&dx) && (y + 12.0..=y + 46.0).contains(&dy)
                {
                    return 100 + (i as i32) * 2 + 1;
                }
            }
        }
    }
    if (348.0..=378.0).contains(&dy) {
        if (24.0..=114.0).contains(&dx) {
            return 2;
        }
        if (300.0..=376.0).contains(&dx) {
            return 3;
        }
    }
    if (398.0..=436.0).contains(&dy) {
        if (154.0..=244.0).contains(&dx) {
            return 4;
        }
        if (254.0..=376.0).contains(&dx) {
            return 5;
        }
    }
    0
}

unsafe fn paint_manage(w: HWND, dc: HDC, st: &mut ManageState<'_>) {
    let r = rect(w);
    let dpi = GetDpiForWindow(w).max(96);
    if !st.canvas.begin(dc, r, dpi) {
        return;
    }
    let s = 96.0 / dpi as f32;
    let (cw, ch) = (r.right as f32 * s, r.bottom as f32 * s);
    let p = palette(st.dark);
    st.canvas.clear(p.paper);
    if !p.dark || p.high_contrast {
        st.canvas
            .stroke([0.5, 0.5, (cw - 1.0).max(0.0), (ch - 1.0).max(0.0)], 18.0, 1.0, p.divider);
    }
    st.canvas.text("窗口管理", [24.0, 20.0, 280.0, 28.0], F_HEAD, p.ink);
    if st.hover == 1 {
        st.canvas.fill([352.0, 18.0, 32.0, 32.0], 16.0, p.hover);
    }
    st.canvas.text("×", [352.0, 17.0, 32.0, 32.0], F_BTN, p.minor);
    st.canvas.text(&st.status, [24.0, 56.0, cw - 48.0, 22.0], F_SUB, p.minor);

    if st.rows.is_empty() {
        st.canvas.text(
            "未发现微信或 QQ 窗口，点下方「刷新列表」或「添加账号」。",
            [24.0, 180.0, cw - 48.0, 28.0],
            F_SUB_C,
            p.minor,
        );
    } else {
        for (i, row) in st.rows.iter().enumerate() {
            let y = 88.0 + i as f32 * 60.0 - st.scroll;
            if y + 60.0 < 88.0 || y > 334.0 {
                continue;
            }
            st.canvas.draw_platform_badge(24.0, y + 15.0, 28.0, row.kind);
            let text_w = if row.embedded { 244.0 } else { 180.0 };
            st.canvas.text(&row.name, [62.0, y + 10.0, text_w, 22.0], F_ACC, p.ink);
            let state_str = if row.embedded {
                "已接入"
            } else if row.failed.is_some() {
                "接入失败"
            } else {
                "独立窗口"
            };
            let sub = format!("{} · {state_str} · PID {}", row.kind.label(), row.pid);
            st.canvas.text(
                &sub,
                [62.0, y + 32.0, text_w, 18.0],
                F_SUB,
                if row.failed.is_some() { p.danger } else { p.minor },
            );
            let pri_hit = 100 + (i as i32) * 2;
            let loc_hit = pri_hit + 1;
            if !row.embedded {
                st.canvas.fill(
                    [246.0, y + 13.0, 58.0, 32.0],
                    16.0,
                    if st.hover == loc_hit { p.hover } else { p.muted },
                );
                st.canvas.text("定位", [246.0, y + 13.0, 58.0, 32.0], F_SUB_C, p.ink);
            }
            let lbl = if row.embedded {
                "弹出"
            } else if row.failed.is_some() {
                "重试"
            } else {
                "接入"
            };
            st.canvas.fill(
                [312.0, y + 13.0, 64.0, 32.0],
                16.0,
                if st.hover == pri_hit { p.hover } else { p.muted },
            );
            st.canvas.text(lbl, [312.0, y + 13.0, 64.0, 32.0], F_SUB_C, p.ink);
            st.canvas.fill([24.0, y + 59.0, cw - 48.0, 1.0], 0.0, p.divider);
        }
    }

    // 底部遮挡带防止列表文字溢出覆盖底部动作栏
    st.canvas.fill([1.0, 336.0, cw - 2.0, ch - 337.0], 0.0, p.paper);
    if st.hover == 2 {
        st.canvas.fill([18.0, 348.0, 96.0, 30.0], 14.0, p.hover);
    }
    st.canvas.text("刷新列表", [24.0, 348.0, 84.0, 30.0], F_MENU, p.accent);
    if st.hover == 3 {
        st.canvas.fill([296.0, 348.0, 84.0, 30.0], 14.0, p.hover);
    }
    st.canvas.text("添加账号", [304.0, 348.0, 72.0, 30.0], F_MENU, p.accent);

    let pending: usize = st.rows.iter().filter(|r| !r.embedded).count();
    st.canvas.fill(
        [154.0, 398.0, 90.0, 38.0],
        19.0,
        if st.hover == 4 { p.hover } else { p.muted },
    );
    st.canvas.text("返回设置", [154.0, 398.0, 90.0, 38.0], F_BTN, p.ink);
    let ok_label = if pending > 0 {
        format!("一键接入 ({pending})")
    } else {
        "完成".to_owned()
    };
    st.canvas.fill(
        [254.0, 398.0, 122.0, 38.0],
        19.0,
        if st.busy {
            p.muted
        } else if st.hover == 5 {
            p.indicator
        } else {
            p.accent
        },
    );
    st.canvas.text(
        &ok_label,
        [254.0, 398.0, 122.0, 38.0],
        F_BTN,
        if st.busy { p.minor } else { p.on_accent },
    );
    st.canvas.finish(w);
}

unsafe extern "system" fn manage_proc(w: HWND, m: u32, wp: usize, lp: isize) -> isize {
    let ptr = GetWindowLongPtrW(w, GWLP_USERDATA) as *mut ManageState<'static>;
    if ptr.is_null() {
        return DefWindowProcW(w, m, wp, lp);
    }
    let st = &mut *ptr;
    match m {
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(w, &mut ps);
            paint_manage(w, dc, st);
            EndPaint(w, &ps);
            return 0;
        }
        WM_PRINTCLIENT => {
            paint_manage(w, wp as HDC, st);
            return 0;
        }
        ui::DIALOG_REFRESH => {
            let (rows, status) = (st.on_action)(ManageAction::Refresh);
            st.rows = rows;
            st.status = status;
            InvalidateRect(w, null(), 0);
            return 0;
        }
        WM_MOUSEWHEEL => {
            let delta = ((wp >> 16) as i16) as f32;
            let max_s = (st.rows.len() as f32 * 60.0 - 246.0).max(0.0);
            st.scroll = (st.scroll - delta * 0.35).clamp(0.0, max_s);
            InvalidateRect(w, null(), 0);
            return 0;
        }
        WM_MOUSEMOVE => {
            let dpi = GetDpiForWindow(w).max(96) as f32;
            let hit = manage_hit(
                st,
                (lp & 0xffff) as i16 as f32 * 96.0 / dpi,
                ((lp >> 16) as i16 as f32) * 96.0 / dpi,
            );
            if st.hover != hit {
                st.hover = hit;
                InvalidateRect(w, null(), 0);
            }
            return 0;
        }
        WM_LBUTTONUP => {
            if st.busy {
                return 0;
            }
            let dpi = GetDpiForWindow(w).max(96) as f32;
            let hit = manage_hit(
                st,
                (lp & 0xffff) as i16 as f32 * 96.0 / dpi,
                ((lp >> 16) as i16 as f32) * 96.0 / dpi,
            );
            match hit {
                1 => {
                    st.done = true;
                    PostMessageW(w, WM_NULL, 0, 0);
                }
                2 => {
                    let (rows, status) = (st.on_action)(ManageAction::Refresh);
                    st.rows = rows;
                    st.status = status;
                    InvalidateRect(w, null(), 0);
                }
                3 => {
                    st.next = Some(ManageAction::OpenAdd);
                    st.done = true;
                    PostMessageW(w, WM_NULL, 0, 0);
                }
                4 => {
                    st.next = Some(ManageAction::BackSettings);
                    st.done = true;
                    PostMessageW(w, WM_NULL, 0, 0);
                }
                5 => {
                    // 仅提交确认这一刻处于独立状态的候选窗口 ID，禁用重复提交
                    let ids: Vec<u64> = st
                        .rows
                        .iter()
                        .filter(|r| !r.embedded)
                        .map(|r| r.id)
                        .collect();
                    if ids.is_empty() {
                        st.done = true;
                        PostMessageW(w, WM_NULL, 0, 0);
                    } else {
                        st.busy = true;
                        InvalidateRect(w, null(), 0);
                        let (rows, status) = (st.on_action)(ManageAction::AttachAll(ids));
                        st.busy = false;
                        st.rows = rows;
                        st.status = status;
                        InvalidateRect(w, null(), 0);
                    }
                }
                h if h >= 100 => {
                    let idx = ((h - 100) / 2) as usize;
                    let is_locate = (h - 100) % 2 == 1;
                    if let Some(row) = st.rows.get(idx) {
                        let act = if is_locate {
                            ManageAction::Locate(row.id)
                        } else if row.embedded {
                            ManageAction::Detach(row.id)
                        } else {
                            ManageAction::Attach(row.id)
                        };
                        let (rows, status) = (st.on_action)(act);
                        st.rows = rows;
                        st.status = status;
                        InvalidateRect(w, null(), 0);
                    }
                }
                _ => {}
            }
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
        _ => {}
    }
    DefWindowProcW(w, m, wp, lp)
}

pub unsafe fn show_manage(
    host: HWND,
    dark: bool,
    rows: Vec<ManageRow>,
    status: String,
    on_open: impl FnOnce(HWND),
    on_action: &mut dyn FnMut(ManageAction) -> (Vec<ManageRow>, String),
) -> Option<ManageAction> {
    let Ok(canvas) = Canvas::new() else { return None };
    let module = GetModuleHandleW(null());
    let cls = w!("FocusWindow.Manage");
    let wc = WNDCLASSW {
        hInstance: module,
        lpfnWndProc: Some(manage_proc),
        lpszClassName: cls,
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        ..Default::default()
    };
    RegisterClassW(&wc);
    let dpi = GetDpiForWindow(host).max(96) as i32;
    let (dw, dh) = (scale(400, dpi), scale(458, dpi));
    let mut hr = RECT::default();
    GetWindowRect(host, &mut hr);
    let (x, y) = clamp_to_monitor(
        (hr.left + hr.right - dw) / 2,
        (hr.top + hr.bottom - dh) / 2,
        dw,
        dh,
        POINT {
            x: (hr.left + hr.right) / 2,
            y: (hr.top + hr.bottom) / 2,
        },
    );
    let mut state = ManageState {
        dark,
        rows,
        status,
        scroll: 0.0,
        hover: 0,
        busy: false,
        done: false,
        next: None,
        canvas,
        on_action,
    };
    let dlg = CreateWindowExW(
        0,
        cls,
        w!("窗口管理"),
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
    on_open(dlg);
    SetWindowLongPtrW(dlg, GWLP_USERDATA, (&mut state as *mut ManageState<'_>) as isize);
    apply_rounded_window(dlg, dark, palette(dark));
    EnableWindow(host, 0);
    ShowWindow(dlg, SW_SHOW);
    SetForegroundWindow(dlg);
    SetFocus(dlg);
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
    state.next
}

// =========================================================================
// 4. 400 DIP 添加账号与具体候选窗口选择弹窗（对齐 orbit.html#add）
// =========================================================================
struct AddState<'a> {
    dark: bool,
    candidates: Vec<ManageRow>,
    hover: i32,
    done: bool,
    canvas: Canvas,
    on_action: &'a mut dyn FnMut(AddAction) -> (Vec<ManageRow>, bool),
}

// 1=close, 2=launch wechat, 3=launch qq, 4=refresh, 5=done, 100+i*2=attach, 100+i*2+1=locate
fn add_hit(st: &AddState<'_>, dx: f32, dy: f32) -> i32 {
    if (352.0..=384.0).contains(&dx) && (18.0..=50.0).contains(&dy) {
        return 1;
    }
    if (92.0..=196.0).contains(&dy) {
        if (24.0..=194.0).contains(&dx) {
            return 2;
        }
        if (206.0..=376.0).contains(&dx) {
            return 3;
        }
    }
    for (i, _) in st.candidates.iter().take(3).enumerate() {
        let y = 238.0 + i as f32 * 52.0;
        if dy >= y && dy < y + 52.0 {
            if (312.0..=376.0).contains(&dx) && (y + 10.0..=y + 42.0).contains(&dy) {
                return 100 + (i as i32) * 2;
            }
            if (246.0..=304.0).contains(&dx) && (y + 10.0..=y + 42.0).contains(&dy) {
                return 100 + (i as i32) * 2 + 1;
            }
        }
    }
    if (404.0..=442.0).contains(&dy) {
        if (24.0..=114.0).contains(&dx) {
            return 4;
        }
        if (292.0..=376.0).contains(&dx) {
            return 5;
        }
    }
    0
}

unsafe fn paint_add(w: HWND, dc: HDC, st: &mut AddState<'_>) {
    let r = rect(w);
    let dpi = GetDpiForWindow(w).max(96);
    if !st.canvas.begin(dc, r, dpi) {
        return;
    }
    let s = 96.0 / dpi as f32;
    let (cw, ch) = (r.right as f32 * s, r.bottom as f32 * s);
    let p = palette(st.dark);
    st.canvas.clear(p.paper);
    if !p.dark || p.high_contrast {
        st.canvas
            .stroke([0.5, 0.5, (cw - 1.0).max(0.0), (ch - 1.0).max(0.0)], 18.0, 1.0, p.divider);
    }
    st.canvas.text("添加账号", [24.0, 20.0, 280.0, 28.0], F_HEAD, p.ink);
    if st.hover == 1 {
        st.canvas.fill([352.0, 18.0, 32.0, 32.0], 16.0, p.hover);
    }
    st.canvas.text("×", [352.0, 17.0, 32.0, 32.0], F_BTN, p.minor);
    st.canvas.text("启动应用，或从下方选择已发现的独立窗口接入。", [24.0, 56.0, cw - 48.0, 22.0], F_SUB, p.minor);

    for (hit, x, kind) in [(2, 24.0, Kind::WeChat), (3, 206.0, Kind::Qq)] {
        let box_ = [x, 92.0, 170.0, 104.0];
        st.canvas.fill(box_, 16.0, if st.hover == hit { p.hover } else { p.muted });
        st.canvas.draw_platform_badge(x + 67.0, 112.0, 36.0, kind);
        st.canvas.text(kind.label(), [x, 156.0, 170.0, 24.0], F_BTN, p.ink);
    }

    st.canvas.text("已发现的独立窗口", [24.0, 212.0, 240.0, 20.0], F_MENU, p.ink);
    if st.candidates.is_empty() {
        st.canvas.text(
            "暂无待接入窗口，登录后点下方「刷新发现」。",
            [24.0, 272.0, cw - 48.0, 24.0],
            F_SUB_C,
            p.minor,
        );
    } else {
        for (i, row) in st.candidates.iter().take(3).enumerate() {
            let y = 238.0 + i as f32 * 52.0;
            st.canvas.draw_platform_badge(24.0, y + 12.0, 26.0, row.kind);
            st.canvas.text(&row.name, [58.0, y + 6.0, 180.0, 22.0], F_ACC, p.ink);
            st.canvas.text(
                &format!("{} · PID {}", row.kind.label(), row.pid),
                [58.0, y + 28.0, 180.0, 18.0],
                F_SUB,
                p.minor,
            );
            let att = 100 + (i as i32) * 2;
            let loc = att + 1;
            st.canvas.fill([246.0, y + 10.0, 58.0, 30.0], 15.0, if st.hover == loc { p.hover } else { p.muted });
            st.canvas.text("定位", [246.0, y + 10.0, 58.0, 30.0], F_SUB_C, p.ink);
            st.canvas.fill([312.0, y + 10.0, 64.0, 30.0], 15.0, if st.hover == att { p.indicator } else { p.accent });
            st.canvas.text("接入", [312.0, y + 10.0, 64.0, 30.0], F_SUB_C, p.on_accent);
            st.canvas.fill([24.0, y + 51.0, cw - 48.0, 1.0], 0.0, p.divider);
        }
    }

    if st.hover == 4 {
        st.canvas.fill([18.0, 404.0, 96.0, 38.0], 19.0, p.hover);
    }
    st.canvas.text("刷新发现", [24.0, 404.0, 84.0, 38.0], F_MENU, p.accent);
    st.canvas.fill([292.0, 404.0, 84.0, 38.0], 19.0, if st.hover == 5 { p.hover } else { p.muted });
    st.canvas.text("完成", [292.0, 404.0, 84.0, 38.0], F_BTN, p.ink);
    st.canvas.finish(w);
}

unsafe extern "system" fn add_proc(w: HWND, m: u32, wp: usize, lp: isize) -> isize {
    let ptr = GetWindowLongPtrW(w, GWLP_USERDATA) as *mut AddState<'static>;
    if ptr.is_null() {
        return DefWindowProcW(w, m, wp, lp);
    }
    let st = &mut *ptr;
    match m {
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(w, &mut ps);
            paint_add(w, dc, st);
            EndPaint(w, &ps);
            return 0;
        }
        WM_PRINTCLIENT => {
            paint_add(w, wp as HDC, st);
            return 0;
        }
        ui::DIALOG_REFRESH => {
            let (rows, _) = (st.on_action)(AddAction::Refresh);
            st.candidates = rows;
            InvalidateRect(w, null(), 0);
            return 0;
        }
        WM_MOUSEMOVE => {
            let dpi = GetDpiForWindow(w).max(96) as f32;
            let hit = add_hit(
                st,
                (lp & 0xffff) as i16 as f32 * 96.0 / dpi,
                ((lp >> 16) as i16 as f32) * 96.0 / dpi,
            );
            if st.hover != hit {
                st.hover = hit;
                InvalidateRect(w, null(), 0);
            }
            return 0;
        }
        WM_LBUTTONUP => {
            let dpi = GetDpiForWindow(w).max(96) as f32;
            match add_hit(
                st,
                (lp & 0xffff) as i16 as f32 * 96.0 / dpi,
                ((lp >> 16) as i16 as f32) * 96.0 / dpi,
            ) {
                1 | 5 => {
                    st.done = true;
                    PostMessageW(w, WM_NULL, 0, 0);
                }
                2 => {
                    let (rows, close) = (st.on_action)(AddAction::Launch(Kind::WeChat));
                    st.candidates = rows;
                    if close {
                        st.done = true;
                        PostMessageW(w, WM_NULL, 0, 0);
                    } else {
                        InvalidateRect(w, null(), 0);
                    }
                }
                3 => {
                    let (rows, close) = (st.on_action)(AddAction::Launch(Kind::Qq));
                    st.candidates = rows;
                    if close {
                        st.done = true;
                        PostMessageW(w, WM_NULL, 0, 0);
                    } else {
                        InvalidateRect(w, null(), 0);
                    }
                }
                4 => {
                    let (rows, _) = (st.on_action)(AddAction::Refresh);
                    st.candidates = rows;
                    InvalidateRect(w, null(), 0);
                }
                h if h >= 100 => {
                    let idx = ((h - 100) / 2) as usize;
                    let is_locate = (h - 100) % 2 == 1;
                    if let Some(row) = st.candidates.get(idx) {
                        let act = if is_locate {
                            AddAction::Locate(row.id)
                        } else {
                            AddAction::Attach(row.id)
                        };
                        let (rows, close) = (st.on_action)(act);
                        st.candidates = rows;
                        if close {
                            st.done = true;
                            PostMessageW(w, WM_NULL, 0, 0);
                        } else {
                            InvalidateRect(w, null(), 0);
                        }
                    }
                }
                _ => {}
            }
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
        _ => {}
    }
    DefWindowProcW(w, m, wp, lp)
}

pub unsafe fn show_add(
    host: HWND,
    dark: bool,
    candidates: Vec<ManageRow>,
    on_open: impl FnOnce(HWND),
    on_action: &mut dyn FnMut(AddAction) -> (Vec<ManageRow>, bool),
) {
    let Ok(canvas) = Canvas::new() else { return };
    let module = GetModuleHandleW(null());
    let cls = w!("FocusWindow.Add");
    let wc = WNDCLASSW {
        hInstance: module,
        lpfnWndProc: Some(add_proc),
        lpszClassName: cls,
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        ..Default::default()
    };
    RegisterClassW(&wc);
    let dpi = GetDpiForWindow(host).max(96) as i32;
    let (dw, dh) = (scale(400, dpi), scale(462, dpi));
    let mut hr = RECT::default();
    GetWindowRect(host, &mut hr);
    let (x, y) = clamp_to_monitor(
        (hr.left + hr.right - dw) / 2,
        (hr.top + hr.bottom - dh) / 2,
        dw,
        dh,
        POINT {
            x: (hr.left + hr.right) / 2,
            y: (hr.top + hr.bottom) / 2,
        },
    );
    let mut state = AddState {
        dark,
        candidates,
        hover: 0,
        done: false,
        canvas,
        on_action,
    };
    let dlg = CreateWindowExW(
        0,
        cls,
        w!("添加窗口"),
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
        return;
    }
    on_open(dlg);
    SetWindowLongPtrW(dlg, GWLP_USERDATA, (&mut state as *mut AddState<'_>) as isize);
    apply_rounded_window(dlg, dark, palette(dark));
    EnableWindow(host, 0);
    ShowWindow(dlg, SW_SHOW);
    SetForegroundWindow(dlg);
    SetFocus(dlg);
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
}

// =========================================================================
// 5. 400 DIP 快捷键说明弹窗（对齐 orbit.html#keys）
// =========================================================================
struct ShortcutsState {
    dark: bool,
    hover: i32,
    back_to_settings: bool,
    done: bool,
    canvas: Canvas,
}

fn shortcuts_hit(dx: f32, dy: f32) -> i32 {
    if (352.0..=384.0).contains(&dx) && (18.0..=50.0).contains(&dy) {
        1
    } else if (188.0..=278.0).contains(&dx) && (418.0..=456.0).contains(&dy) {
        2
    } else if (288.0..=376.0).contains(&dx) && (418.0..=456.0).contains(&dy) {
        3
    } else {
        0
    }
}

unsafe fn paint_shortcuts(w: HWND, dc: HDC, st: &mut ShortcutsState) {
    let r = rect(w);
    let dpi = GetDpiForWindow(w).max(96);
    if !st.canvas.begin(dc, r, dpi) {
        return;
    }
    let s = 96.0 / dpi as f32;
    let (cw, ch) = (r.right as f32 * s, r.bottom as f32 * s);
    let p = palette(st.dark);
    st.canvas.clear(p.paper);
    if !p.dark || p.high_contrast {
        st.canvas
            .stroke([0.5, 0.5, (cw - 1.0).max(0.0), (ch - 1.0).max(0.0)], 18.0, 1.0, p.divider);
    }
    st.canvas.text("快捷键", [24.0, 20.0, 260.0, 28.0], F_HEAD, p.ink);
    if st.hover == 1 {
        st.canvas.fill([352.0, 18.0, 32.0, 32.0], 16.0, p.hover);
    }
    st.canvas.text("×", [352.0, 17.0, 32.0, 32.0], F_BTN, p.minor);
    st.canvas.text(
        "仅焦点在侧栏时生效，进入聊天后由客户端处理。",
        [24.0, 56.0, cw - 48.0, 20.0],
        F_SUB,
        p.minor,
    );

    let keys = [
        ("只看未读 / 显示全部", "Alt + U"),
        ("下一个未读", "Alt + ↓"),
        ("收展侧栏", "Alt + B"),
        ("打开账号菜单", "Shift + F10"),
        ("修改备注与标识", "F2"),
        ("移动账号顺序", "Ctrl + ↑ / ↓"),
        ("刷新发现窗口", "F5"),
        ("关闭浮层 / 取消", "Esc"),
    ];
    for (i, (label, combo)) in keys.iter().enumerate() {
        let y = 90.0 + i as f32 * 39.0;
        st.canvas.text(label, [24.0, y, 220.0, 38.0], F_MENU, p.ink);
        let kw = (st.canvas.measure_text(combo, F_SUB) + 18.0).max(46.0);
        let kx = cw - 24.0 - kw;
        st.canvas.fill([kx, y + 7.0, kw, 24.0], 6.0, p.muted);
        st.canvas.stroke([kx, y + 7.0, kw, 24.0], 6.0, 1.0, p.divider);
        st.canvas.text(combo, [kx, y + 7.0, kw, 24.0], F_SUB_C, p.ink);
        st.canvas.fill([24.0, y + 38.0, cw - 48.0, 1.0], 0.0, p.divider);
    }

    st.canvas.fill([188.0, 418.0, 90.0, 38.0], 19.0, if st.hover == 2 { p.hover } else { p.muted });
    st.canvas.text("返回设置", [188.0, 418.0, 90.0, 38.0], F_BTN, p.ink);
    st.canvas.fill([288.0, 418.0, 88.0, 38.0], 19.0, if st.hover == 3 { p.indicator } else { p.accent });
    st.canvas.text("完成", [288.0, 418.0, 88.0, 38.0], F_BTN, p.on_accent);
    st.canvas.finish(w);
}

unsafe extern "system" fn shortcuts_proc(w: HWND, m: u32, wp: usize, lp: isize) -> isize {
    let ptr = GetWindowLongPtrW(w, GWLP_USERDATA) as *mut ShortcutsState;
    if ptr.is_null() {
        return DefWindowProcW(w, m, wp, lp);
    }
    let st = &mut *ptr;
    match m {
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(w, &mut ps);
            paint_shortcuts(w, dc, st);
            EndPaint(w, &ps);
            return 0;
        }
        WM_PRINTCLIENT => {
            paint_shortcuts(w, wp as HDC, st);
            return 0;
        }
        WM_MOUSEMOVE => {
            let dpi = GetDpiForWindow(w).max(96) as f32;
            let hit = shortcuts_hit(
                (lp & 0xffff) as i16 as f32 * 96.0 / dpi,
                ((lp >> 16) as i16 as f32) * 96.0 / dpi,
            );
            if st.hover != hit {
                st.hover = hit;
                InvalidateRect(w, null(), 0);
            }
            return 0;
        }
        WM_LBUTTONUP => {
            let dpi = GetDpiForWindow(w).max(96) as f32;
            match shortcuts_hit(
                (lp & 0xffff) as i16 as f32 * 96.0 / dpi,
                ((lp >> 16) as i16 as f32) * 96.0 / dpi,
            ) {
                1 | 3 => {
                    st.done = true;
                    PostMessageW(w, WM_NULL, 0, 0);
                }
                2 => {
                    st.back_to_settings = true;
                    st.done = true;
                    PostMessageW(w, WM_NULL, 0, 0);
                }
                _ => {}
            }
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
        _ => {}
    }
    DefWindowProcW(w, m, wp, lp)
}

pub unsafe fn show_shortcuts(host: HWND, dark: bool) -> bool {
    let Ok(canvas) = Canvas::new() else { return false };
    let module = GetModuleHandleW(null());
    let cls = w!("FocusWindow.Shortcuts");
    let wc = WNDCLASSW {
        hInstance: module,
        lpfnWndProc: Some(shortcuts_proc),
        lpszClassName: cls,
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        ..Default::default()
    };
    RegisterClassW(&wc);
    let dpi = GetDpiForWindow(host).max(96) as i32;
    let (dw, dh) = (scale(400, dpi), scale(476, dpi));
    let mut hr = RECT::default();
    GetWindowRect(host, &mut hr);
    let (x, y) = clamp_to_monitor(
        (hr.left + hr.right - dw) / 2,
        (hr.top + hr.bottom - dh) / 2,
        dw,
        dh,
        POINT {
            x: (hr.left + hr.right) / 2,
            y: (hr.top + hr.bottom) / 2,
        },
    );
    let mut state = ShortcutsState {
        dark,
        hover: 0,
        back_to_settings: false,
        done: false,
        canvas,
    };
    let dlg = CreateWindowExW(
        0,
        cls,
        w!("快捷键"),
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
        return false;
    }
    SetWindowLongPtrW(dlg, GWLP_USERDATA, (&mut state as *mut ShortcutsState) as isize);
    apply_rounded_window(dlg, dark, palette(dark));
    EnableWindow(host, 0);
    ShowWindow(dlg, SW_SHOW);
    SetForegroundWindow(dlg);
    SetFocus(dlg);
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
    state.back_to_settings
}
