use super::*;
use std::collections::VecDeque;
use std::ffi::OsString;
use std::mem::ManuallyDrop;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::time::{Duration, Instant};
use windows_sys::Win32::System::Threading::*;

pub const ACCOUNT_READY: u32 = WM_APP + 9;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    WeChat,
    Qq,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Self::WeChat => "微信",
            Self::Qq => "QQ",
        }
    }

    pub fn matches_path(self, path: &std::path::Path) -> bool {
        path.file_name().is_some_and(|n| match self {
            Self::WeChat => {
                n.eq_ignore_ascii_case("Weixin.exe") || n.eq_ignore_ascii_case("WeChat.exe")
            }
            Self::Qq => n.eq_ignore_ascii_case("QQ.exe"),
        })
    }
}

pub struct Client {
    pub kind: Kind,
    pub hwnd: HWND,
    pub pid: u32,
    pub start_time: u64,
    pub key: String,
    pub account: Option<String>,
    pub account_probes: u8,
    pub number: usize,
    pub note: String,
    pub focus: HWND,
    pub badge: bool,
    pub badge_count: u32,
    pub flash: bool,
    pub tray_flash: bool,
    pub count: u32,
    // 按窗口记录本次尚未查看的提醒，拖拽改变顺序不会改变目标。
    pub pending: Option<Instant>,
    pub embedded: Option<Embedded>,
}

pub struct Embedded {
    pub pane: HWND,
    pub surface: HWND,
    pub attached_at: u64,
    placement: WINDOWPLACEMENT,
    style: u32,
    exstyle: u32,
}

fn parse_title(kind: Kind, s: &str) -> Option<u32> {
    let s = s.to_lowercase().replace(char::is_whitespace, "");
    let bases: &[&str] = match kind {
        Kind::WeChat => &["微信", "wechat", "weixin"],
        Kind::Qq => &["qq"],
    };
    for &base in bases {
        let Some(extra) = s.strip_prefix(base).or_else(|| s.strip_suffix(base)) else {
            continue;
        };
        if extra.is_empty() {
            return Some(0);
        }
        for (a, b) in [('(', ')'), ('[', ']'), ('（', '）'), ('【', '】')] {
            if let Some(n) = extra.strip_prefix(a).and_then(|n| n.strip_suffix(b)) {
                let n = n.strip_suffix('+').unwrap_or(n);
                if n.bytes().all(|b| b.is_ascii_digit()) {
                    return n.parse().ok();
                }
            }
        }
    }
    None
}

unsafe fn window_count(kind: Kind, w: HWND) -> Option<u32> {
    let mut buf = [0; 96];
    let len = GetWindowTextW(w, buf.as_mut_ptr(), buf.len() as i32);
    parse_title(kind, &String::from_utf16_lossy(&buf[..len as usize]))
}

#[test]
fn titles_and_paths() {
    for (s, n) in [
        ("微信", 0),
        ("[18] 微信", 18),
        ("WeChat (3)", 3),
        ("微信（99+）", 99),
        ("【6】Weixin", 6),
    ] {
        assert_eq!(parse_title(Kind::WeChat, s), Some(n));
        assert_eq!(parse_title(Kind::Qq, s), None);
    }
    for s in [
        "微信登录",
        "WeChat Login",
        "文件传输助手",
        "微信读书",
        "微信(1) 来信",
    ] {
        assert!(parse_title(Kind::WeChat, s).is_none());
    }
    for (s, n) in [("QQ", 0), ("[7] QQ", 7), ("QQ (99+)", 99), ("（4）QQ", 4)] {
        assert_eq!(parse_title(Kind::Qq, s), Some(n));
        assert_eq!(parse_title(Kind::WeChat, s), None);
    }
    for s in [
        "QQ 登录",
        "QQ音乐",
        "QQ (1) 设置",
        "QQ浏览器",
        "QQ (x)",
        "QQ (2++)",
        "QQ (99999999999)",
    ] {
        assert!(parse_title(Kind::Qq, s).is_none());
    }
    assert!(Kind::WeChat.matches_path(std::path::Path::new(r"C:\Program Files\Tencent\Weixin.exe")));
    assert!(!Kind::WeChat.matches_path(std::path::Path::new(r"C:\FakeWeixin.exe")));
    assert!(Kind::Qq.matches_path(std::path::Path::new(r"D:\QQ\qq.EXE")));
    assert!(!Kind::Qq.matches_path(std::path::Path::new(r"D:\QQ\QQMusic.exe")));
}

// 只查询程序路径和启动时间，不请求读取进程内存的权限。
unsafe fn identity(kind: Kind, w: HWND, pid: u32) -> Option<(String, u64)> {
    let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    if process.is_null() {
        return None;
    }
    let mut path = [0; 1024];
    let mut len = path.len() as u32;
    let mut start = FILETIME::default();
    let ok = QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut len) != 0
        && GetProcessTimes(
            process,
            &mut start,
            &mut FILETIME::default(),
            &mut FILETIME::default(),
            &mut FILETIME::default(),
        ) != 0;
    CloseHandle(process);
    if !ok || !kind.matches_path(&PathBuf::from(OsString::from_wide(&path[..len as usize]))) {
        return None;
    }
    let ts = ((start.dwHighDateTime as u64) << 32) | start.dwLowDateTime as u64;
    // 保留旧微信配置键。QQ 的不同主窗口可以共用同一个进程和线程。
    let key = match kind {
        Kind::WeChat => format!("{pid}-{ts:016x}"),
        Kind::Qq => format!("qq-{pid}-{ts:016x}-{w:p}"),
    };
    Some((key, ts))
}

unsafe fn window_kind(w: HWND) -> Option<Kind> {
    let style = GetWindowLongW(w, GWL_STYLE) as u32;
    if IsWindowVisible(w) == 0
        || !GetWindow(w, GW_OWNER).is_null()
        || style & WS_CHILD != 0
        || GetWindowLongW(w, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0
    {
        return None;
    }
    let mut class = [0; 128];
    let n = GetClassNameW(w, class.as_mut_ptr(), class.len() as i32);
    let class = String::from_utf16_lossy(&class[..n as usize]);
    let kind = if (class.starts_with("Qt") && class.ends_with("QWindowIcon"))
        || class == "WeChatMainWndForPC"
    {
        Kind::WeChat
    } else if class == "Chrome_WidgetWin_1"
        && style & (WS_THICKFRAME | WS_MAXIMIZEBOX) == (WS_THICKFRAME | WS_MAXIMIZEBOX)
        && !FindWindowExW(w, null_mut(), w!("Chrome_RenderWidgetHostHWND"), null()).is_null()
    {
        Kind::Qq
    } else {
        return None;
    };
    let mut wp = WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as _,
        ..Default::default()
    };
    if GetWindowPlacement(w, &mut wp) == 0 {
        return None;
    }
    let mut r = wp.rcNormalPosition;
    if IsZoomed(w) != 0 {
        GetWindowRect(w, &mut r);
    }
    let dpi = GetDpiForWindow(w).max(96) as i32;
    ((r.right - r.left) >= 540 * dpi / 96 && (r.bottom - r.top) >= 350 * dpi / 96).then_some(kind)
}

pub unsafe fn discover() -> Vec<Client> {
    unsafe extern "system" fn visit(w: HWND, data: LPARAM) -> i32 {
        if let Some(kind) = window_kind(w) {
            let mut pid = 0;
            GetWindowThreadProcessId(w, &mut pid);
            if let Some((key, start_time)) = identity(kind, w, pid) {
                // Chrome 类名也用于浏览器等程序，先确认可执行文件再检查标题。
                if window_count(kind, w).is_none() {
                    return 1;
                }
                let found = &mut *(data as *mut Vec<Client>);
                found.push(Client {
                    kind,
                    hwnd: w,
                    pid,
                    start_time,
                    key,
                    account: None,
                    account_probes: 0,
                    number: 0,
                    note: String::new(),
                    focus: null_mut(),
                    count: 0,
                    badge: false,
                    badge_count: 0,
                    flash: false,
                    tray_flash: false,
                    pending: None,
                    embedded: None,
                });
            }
        }
        1
    }
    let mut found = Vec::new();
    EnumWindows(Some(visit), &mut found as *mut Vec<Client> as _);
    found
}

unsafe fn set_style(w: HWND, index: i32, value: u32) -> bool {
    SetLastError(0);
    SetWindowLongW(w, index, value as i32) != 0 || GetLastError() == 0
}

pub unsafe fn nc_insets(w: HWND) -> RECT {
    let (mut wr, mut cr) = (RECT::default(), RECT::default());
    let mut origin = POINT::default();
    if GetWindowRect(w, &mut wr) == 0
        || GetClientRect(w, &mut cr) == 0
        || ClientToScreen(w, &mut origin) == 0
    {
        return RECT::default();
    }
    RECT {
        left: (origin.x - wr.left).clamp(0, 32),
        top: (origin.y - wr.top).clamp(0, 32),
        right: (wr.right - (origin.x + cr.right)).clamp(0, 32),
        bottom: (wr.bottom - (origin.y + cr.bottom)).clamp(0, 32),
    }
}

unsafe fn client_screen_rect(w: HWND) -> Option<RECT> {
    let mut cr = RECT::default();
    let mut origin = POINT::default();
    if GetClientRect(w, &mut cr) == 0 || ClientToScreen(w, &mut origin) == 0 {
        return None;
    }
    Some(RECT {
        left: origin.x,
        top: origin.y,
        right: origin.x + cr.right,
        bottom: origin.y + cr.bottom,
    })
}

impl Embedded {
    unsafe fn restore(&self, w: HWND) {
        let policy = 0i32; // DWMNCRP_USEWINDOWSTYLE
        windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute(
            w,
            2,
            (&policy as *const i32).cast(),
            4,
        );
        set_style(w, GWL_STYLE, self.style);
        set_style(w, GWL_EXSTYLE, self.exstyle);
        SetWindowPos(
            w,
            null_mut(),
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
        if SetWindowPlacement(w, &self.placement) == 0 {
            ShowWindow(w, SW_SHOW);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ControlAction {
    Minimize,
    Maximize,
    Close,
    Refit,
}

impl Client {
    pub fn name(&self) -> String {
        if self.note.is_empty() {
            format!("{} {}", self.kind.label(), self.number)
        } else {
            self.note.clone()
        }
    }
    pub unsafe fn title_count(&self) -> Option<u32> {
        window_count(self.kind, self.hwnd)
    }
    pub fn unread_count(&self) -> u32 {
        if self.embedded.is_some() {
            self.count.max(self.badge_count)
        } else {
            0
        }
    }
    pub fn unread(&self) -> bool {
        self.embedded.is_some()
            && (self.unread_count() > 0 || self.flash || self.badge || self.tray_flash)
    }
    pub fn effective_unread_count(&self) -> u32 {
        let n = self.unread_count();
        if n > 0 {
            n
        } else if self.unread() {
            // 宿主最小化无法采样具体数字或仅有红点/托盘闪动时，该账号至少保底计 1。
            1
        } else {
            0
        }
    }
    pub fn notify(&mut self) {
        if self.embedded.is_some() {
            self.pending = Some(Instant::now());
        }
    }
    pub fn acknowledge(&mut self) {
        self.pending = None;
        self.flash = false;
        self.tray_flash = false;
    }
    pub fn set_count(&mut self, count: u32) -> bool {
        if self.count == count {
            return false;
        }
        if count > self.count {
            self.notify();
        } else if count == 0 && !self.badge && self.badge_count == 0 && !self.tray_flash {
            self.acknowledge();
        }
        self.count = count;
        true
    }
    pub fn set_badge(&mut self, value: badge::Badge) -> (bool, bool) {
        let (red, n) = match value {
            badge::Badge::None => (false, 0),
            // 已有精确数字时，单帧偶发识别为纯红点不清空数字，避免侧栏数字闪烁跳动。
            badge::Badge::Dot => (true, self.badge_count),
            badge::Badge::Count(k) => (true, k),
        };
        if self.badge == red && self.badge_count == n {
            return (false, false);
        }
        let mut notify = false;
        if n > self.badge_count || (red && !self.unread()) {
            self.notify();
            notify = true;
        } else if !red && self.count == 0 && !self.tray_flash {
            self.acknowledge();
        }
        self.badge = red;
        self.badge_count = n;
        (true, notify)
    }
    pub fn set_tray_flash(&mut self, active: bool) -> bool {
        if self.tray_flash == active {
            return false;
        }
        if active {
            self.notify();
        } else if self.unread_count() == 0 && !self.badge && !self.flash {
            self.acknowledge();
        }
        self.tray_flash = active;
        true
    }
    pub unsafe fn valid(&self) -> bool {
        let mut pid = 0;
        GetWindowThreadProcessId(self.hwnd, &mut pid) != 0
            && pid == self.pid
            && match &self.embedded {
                Some(e) => GetParent(self.hwnd) == e.pane,
                None => window_kind(self.hwnd) == Some(self.kind) && self.title_count().is_some(),
            }
    }
    pub unsafe fn attach(&mut self, host: HWND) -> Result<(), &'static str> {
        let w = self.hwnd;
        if self.embedded.is_some() {
            return Ok(());
        }
        if !self.valid()
            || identity(self.kind, w, self.pid).map(|(k, _)| k).as_ref() != Some(&self.key)
            || IsHungAppWindow(w) != 0
        {
            return Err("窗口不存在或无响应，请刷新后重试。");
        }
        let mut placement = WINDOWPLACEMENT {
            length: size_of::<WINDOWPLACEMENT>() as _,
            ..Default::default()
        };
        if GetWindowPlacement(w, &mut placement) == 0 {
            return Err("无法记录窗口位置，未接入。");
        }
        // QQ NT 通常为 PMv1。只在创建本进程的容器时临时切换线程上下文。
        let dpi = GetWindowDpiAwarenessContext(w);
        let previous = if self.kind == Kind::Qq
            && AreDpiAwarenessContextsEqual(dpi, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE) != 0
            && AreDpiAwarenessContextsEqual(
                GetWindowDpiAwarenessContext(host),
                DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
            ) != 0
        {
            SetThreadDpiAwarenessContext(dpi)
        } else {
            null_mut()
        };
        let pane = CreateWindowExW(
            0,
            w!("STATIC"),
            null(),
            WS_CHILD | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
            0,
            0,
            1,
            1,
            host,
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        if !previous.is_null() {
            SetThreadDpiAwarenessContext(previous);
        }
        if pane.is_null() {
            return Err("无法创建窗口容器。");
        }
        if AreDpiAwarenessContextsEqual(GetWindowDpiAwarenessContext(pane), dpi) == 0 {
            DestroyWindow(pane);
            return Err("窗口与容器的 DPI 模式不一致，已保留独立窗口。请检查应用兼容性设置。");
        }
        let style = GetWindowLongW(w, GWL_STYLE) as u32 & !(WS_MINIMIZE | WS_MAXIMIZE);
        let exstyle = GetWindowLongW(w, GWL_EXSTYLE) as u32;
        let mut saved = Embedded {
            pane,
            surface: null_mut(),
            attached_at: 0,
            placement,
            style,
            exstyle,
        };
        let mut gui = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as _,
            ..Default::default()
        };
        if GetGUIThreadInfo(GetWindowThreadProcessId(w, null_mut()), &mut gui) != 0
            && IsChild(w, gui.hwndFocus) != 0
        {
            self.focus = gui.hwndFocus;
        }
        if IsIconic(w) != 0 || IsZoomed(w) != 0 {
            ShowWindow(w, SW_RESTORE);
        }
        let child = (style
            & !(WS_POPUP
                | WS_CAPTION
                | WS_THICKFRAME
                | WS_SYSMENU
                | WS_MINIMIZEBOX
                | WS_MAXIMIZEBOX
                | WS_BORDER
                | WS_DLGFRAME))
            | WS_CHILD
            | WS_VISIBLE;
        if set_style(w, GWL_STYLE, child)
            && set_style(
                w,
                GWL_EXSTYLE,
                exstyle
                    & !(WS_EX_APPWINDOW
                        | WS_EX_WINDOWEDGE
                        | WS_EX_CLIENTEDGE
                        | WS_EX_DLGMODALFRAME
                        | WS_EX_STATICEDGE),
            )
        {
            SetParent(w, pane);
            if GetParent(w) == pane {
                let policy = 1i32; // DWMNCRP_DISABLED
                windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute(
                    w,
                    2,
                    (&policy as *const i32).cast(),
                    4,
                );
                SetWindowPos(
                    w,
                    null_mut(),
                    0,
                    0,
                    0,
                    0,
                    SWP_FRAMECHANGED | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
                saved.attached_at = GetTickCount64();
                self.embedded = Some(saved);
                return Ok(());
            }
        }
        saved.restore(w);
        DestroyWindow(pane);
        Err("接入失败。请确认两个程序以相同权限运行，且窗口已从其他管理器弹出。")
    }
    pub unsafe fn hide_qq_tab(&self, taskbar: &mut notify::TaskbarBadge, force: bool) {
        if self.kind != Kind::Qq || self.embedded.is_none() || !self.valid() {
            return;
        }
        let ex = GetWindowLongW(self.hwnd, GWL_EXSTYLE) as u32;
        let docked = (ex & !WS_EX_APPWINDOW) | WS_EX_TOOLWINDOW;
        if ex != docked && IsHungAppWindow(self.hwnd) == 0 {
            set_style(self.hwnd, GWL_EXSTYLE, docked);
        }
        if force || ex != docked {
            taskbar.set_tab(self.hwnd, false);
        }
    }
    pub unsafe fn detach(&mut self, taskbar: &mut notify::TaskbarBadge) -> bool {
        let Some(e) = &self.embedded else { return true };
        if self.valid() {
            SetParent(self.hwnd, null_mut());
            // 有外部窗口仍在容器内时，绝不能销毁容器。
            if GetParent(self.hwnd) == e.pane {
                return false;
            }
            e.restore(self.hwnd);
            if self.kind == Kind::Qq && IsWindowVisible(self.hwnd) != 0 {
                taskbar.set_tab(self.hwnd, true);
            }
        }
        DestroyWindow(e.pane);
        if !e.surface.is_null() {
            DestroyWindow(e.surface);
        }
        self.embedded = None;
        self.count = 0;
        self.badge_count = 0;
        self.badge = false;
        self.acknowledge();
        true
    }
    pub fn parked(&self) -> bool {
        self.embedded.as_ref().is_some_and(|e| !e.surface.is_null())
    }
    // 硬件渲染子窗或最小化的子窗可能不响应 WM_PRINT。给它们独立的合成表面，
    // 只移动本进程的容器，客户端的直接父窗口不变。返回是否需要重新布局。
    pub unsafe fn sync_surface(
        &mut self,
        host: HWND,
        live: bool,
        selected: bool,
        area: RECT,
    ) -> bool {
        let Some(e) = &mut self.embedded else {
            return false;
        };
        // 新接入的 QQ 先在当前账号后方按实际尺寸显示一次，初始化 D3D 子窗。
        // 等下一次采样再移入独立表面，不激活 QQ，也不改变选中的账号。
        if self.kind == Kind::Qq
            && live
            && !selected
            && e.surface.is_null()
            && GetWindowLongW(e.pane, GWL_STYLE) as u32 & WS_VISIBLE == 0
        {
            return false;
        }
        let has_child = |class| !FindWindowExW(self.hwnd, null_mut(), class, null()).is_null();
        let park = !(live && selected)
            && match self.kind {
                Kind::Qq => has_child(w!("Intermediate D3D Window")),
                Kind::WeChat => {
                    has_child(w!("MMUIRenderSubWindowHW"))
                        || (!live && has_child(w!("MMUIRenderSubWindow")))
                }
            };
        if !park {
            if e.surface.is_null() {
                return false;
            }
            // 屏幕外容器的原点是 (0,0)，先隐藏再换父窗口，避免短暂盖住侧栏。
            ShowWindow(e.pane, SW_HIDE);
            SetParent(e.pane, host);
            if GetParent(e.pane) != host {
                ShowWindow(e.pane, SW_SHOWNA);
                return false;
            }
            DestroyWindow(e.surface);
            e.surface = null_mut();
            return true;
        }
        let mut r = RECT::default();
        if GetClientRect(self.hwnd, &mut r) == 0 || r.right < 100 || r.bottom < 100 {
            return false;
        }
        let (width, height) = if self.kind == Kind::Qq {
            // 直接最小化时宿主客户区为零，保留已排好的大小。隐藏自启则取正常布局。
            let mut pane = RECT::default();
            GetClientRect(e.pane, &mut pane);
            if pane.right >= 100 && pane.bottom >= 100 {
                (pane.right, pane.bottom)
            } else if area.right - area.left >= 100 && area.bottom - area.top >= 100 {
                (area.right - area.left, area.bottom - area.top)
            } else {
                (r.right, r.bottom)
            }
        } else {
            (r.right, r.bottom)
        };
        let x = GetSystemMetrics(SM_XVIRTUALSCREEN) - width - 64;
        if !e.surface.is_null() {
            // 显示器增减或位置变化后保持在虚拟桌面之外。
            let mut pos = RECT::default();
            if GetWindowRect(e.surface, &mut pos) != 0 && pos.left != x {
                SetWindowPos(e.surface, HWND_BOTTOM, x, 0, width, height, SWP_NOACTIVATE);
            }
            return false;
        }
        // 后台宿主也必须与 QQ 的 PMv1 容器同模式，否则 SetParent 会失败。
        let dpi = GetWindowDpiAwarenessContext(e.pane);
        let previous = SetThreadDpiAwarenessContext(dpi);
        if previous.is_null() {
            return false;
        }
        let surface = CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            w!("STATIC"),
            null(),
            WS_POPUP | WS_CLIPCHILDREN,
            x,
            0,
            width,
            height,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        SetThreadDpiAwarenessContext(previous);
        if surface.is_null() {
            return false;
        }
        if AreDpiAwarenessContextsEqual(GetWindowDpiAwarenessContext(surface), dpi) == 0 {
            DestroyWindow(surface);
            return false;
        }
        SetParent(e.pane, surface);
        if GetParent(e.pane) != surface {
            DestroyWindow(surface);
            return false;
        }
        e.surface = surface;
        SetWindowPos(
            e.pane,
            null_mut(),
            0,
            0,
            width,
            height,
            SWP_NOACTIVATE | SWP_NOZORDER | SWP_SHOWWINDOW,
        );
        SetWindowPos(
            surface,
            HWND_BOTTOM,
            x,
            0,
            width,
            height,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        if self.kind == Kind::Qq {
            self.fit_child();
            RedrawWindow(
                self.hwnd,
                null(),
                null_mut(),
                RDW_INVALIDATE | RDW_ALLCHILDREN,
            );
        }
        false
    }
    // QQ NT 的左、右、下三边各有 4 DIP 的客户区内边框，不在 Win32 非客户区中。
    unsafe fn frame_padding(&self) -> i32 {
        if self.kind == Kind::Qq {
            ui::scale(4, GetDpiForWindow(self.hwnd).max(96) as i32)
        } else {
            0
        }
    }
    unsafe fn content_rect(&self) -> Option<RECT> {
        let mut r = client_screen_rect(self.hwnd)?;
        let pad = self.frame_padding();
        r.left += pad;
        r.right -= pad;
        r.bottom -= pad;
        Some(r)
    }
    pub unsafe fn fit_child(&self) {
        let Some(e) = &self.embedded else { return };
        let mut pane_r = RECT::default();
        if (self.parked() && self.kind != Kind::Qq)
            || !self.valid()
            || GetWindowRect(e.pane, &mut pane_r) == 0
            || pane_r.right <= pane_r.left
            || pane_r.bottom <= pane_r.top
            || IsHungAppWindow(self.hwnd) != 0
        {
            return;
        }
        if IsIconic(self.hwnd) != 0 || IsZoomed(self.hwnd) != 0 {
            ShowWindowAsync(self.hwnd, SW_RESTORE);
        }
        if GetWindowLongW(self.hwnd, GWL_STYLE) as u32 & WS_VISIBLE == 0 {
            ShowWindowAsync(self.hwnd, SW_SHOWNOACTIVATE);
        }
        if self
            .content_rect()
            .is_some_and(|cr| EqualRect(&cr, &pane_r) != 0)
        {
            return;
        }
        let (width, height) = (pane_r.right - pane_r.left, pane_r.bottom - pane_r.top);
        let ins = nc_insets(self.hwnd);
        let pad = self.frame_padding();
        // 永远使用纯异步 SWP_ASYNCWINDOWPOS 且不传 SWP_FRAMECHANGED，彻底杜绝跨进程 SetParent 缩放死锁。
        SetWindowPos(
            self.hwnd,
            null_mut(),
            -ins.left - pad,
            -ins.top,
            width + ins.left + ins.right + 2 * pad,
            height + ins.top + ins.bottom + pad,
            SWP_NOACTIVATE | SWP_NOZORDER | SWP_ASYNCWINDOWPOS,
        );
    }
    pub unsafe fn inspect_control(&self, resizing: bool) -> Option<ControlAction> {
        let e = self.embedded.as_ref()?;
        if resizing || !self.valid() || IsHungAppWindow(self.hwnd) != 0 {
            return None;
        }
        if IsIconic(self.hwnd) != 0 {
            return Some(ControlAction::Minimize);
        }
        if IsZoomed(self.hwnd) != 0 {
            return Some(ControlAction::Maximize);
        }
        if GetWindowLongW(self.hwnd, GWL_STYLE) as u32 & WS_VISIBLE == 0 {
            return Some(ControlAction::Close);
        }
        // 用户按住鼠标左键拖动微信边缘时不抢尺寸，松手后再自动贴合容器。
        let button = if GetSystemMetrics(SM_SWAPBUTTON) != 0 {
            VK_RBUTTON
        } else {
            VK_LBUTTON
        };
        if GetAsyncKeyState(button as i32) < 0 {
            return None;
        }
        let mut pane_r = RECT::default();
        if GetWindowRect(e.pane, &mut pane_r) != 0
            && (pane_r.right - pane_r.left) > 0
            && (pane_r.bottom - pane_r.top) > 0
            && self
                .content_rect()
                .is_some_and(|cr| EqualRect(&cr, &pane_r) == 0)
        {
            return Some(ControlAction::Refit);
        }
        None
    }
    pub unsafe fn place(
        &self,
        area: RECT,
        active: bool,
        visible: bool,
        resizing: bool,
        reorder: bool,
    ) {
        let Some(e) = &self.embedded else { return };
        if self.parked() || !self.valid() {
            return;
        }
        if resizing && !active {
            return;
        }
        let (width, height) = (area.right - area.left, area.bottom - area.top);
        if !visible {
            ShowWindow(e.pane, SW_HIDE);
            return;
        }
        // 缩放期间不改 Z-order 且不发跨进程 SetWindowPos，松手后再一次性异步贴合，彻底防止 AB-BA 死锁。
        let z_flags = if reorder && !resizing {
            SWP_NOACTIVATE | SWP_NOCOPYBITS
        } else {
            SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOCOPYBITS
        };
        SetWindowPos(
            e.pane,
            if active { HWND_TOP } else { HWND_BOTTOM },
            area.left,
            area.top,
            width,
            height,
            z_flags,
        );
        if !resizing {
            self.fit_child();
        }
        if GetWindowLongW(e.pane, GWL_STYLE) as u32 & WS_VISIBLE == 0 {
            ShowWindow(e.pane, SW_SHOWNA);
        }
    }
    pub unsafe fn deactivate(&self) {
        if self.embedded.is_some() && self.valid() && IsHungAppWindow(self.hwnd) == 0 {
            // Win32 不会给 WS_CHILD 窗口发送 WM_ACTIVATE：异步通知微信主窗口失活，
            // 避免微信 Qt 误以为自身仍在活跃前台而吞掉新消息红点或停止闪烁原生托盘。
            PostMessageW(self.hwnd, WM_NCACTIVATE, 0, 0);
            PostMessageW(self.hwnd, WM_ACTIVATE, WA_INACTIVE as usize, 0);
        }
    }
    pub unsafe fn activate(&mut self) {
        if !self.valid() {
            return;
        }
        self.acknowledge();
        if IsIconic(self.hwnd) != 0 || (self.embedded.is_some() && IsZoomed(self.hwnd) != 0) {
            ShowWindow(self.hwnd, SW_RESTORE);
        }
        if self.embedded.is_none() {
            SetForegroundWindow(self.hwnd);
            return;
        }
        if IsWindowVisible(self.hwnd) == 0 {
            ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
        }
        let target = if IsChild(self.hwnd, self.focus) != 0 && IsWindowVisible(self.focus) != 0 {
            self.focus
        } else {
            self.hwnd
        };
        SetFocus(target);
        PostMessageW(self.hwnd, WM_NCACTIVATE, 1, 0);
        PostMessageW(self.hwnd, WM_ACTIVATE, WA_ACTIVE as usize, 0);
    }
}

pub fn parse_account_name(kind: Kind, raw: &str) -> Option<String> {
    let mut name = raw.trim();
    if kind == Kind::Qq {
        for suffix in ["的头像", "的个人头像", " avatar", "'s avatar"] {
            if let Some(stripped) = name.strip_suffix(suffix) {
                name = stripped.trim();
                break;
            }
        }
    }
    if name.is_empty() {
        return None;
    }
    let prefix = match kind {
        Kind::WeChat => "wechat:account:",
        Kind::Qq => "qq:account:",
    };
    Some(format!("{prefix}{name}"))
}

pub enum UiaRequest {
    ProbeAccount {
        hwnd: usize,
        pid: u32,
        kind: Kind,
    },
    FocusUnread {
        hwnd: usize,
        pid: u32,
        kind: Kind,
        pane: usize,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WeChatCellStatus {
    Muted,
    NormalUnread,
    NormalRead,
}

fn class_has_token(class_name: &str, token: &str) -> bool {
    class_name.split_whitespace().any(|t| t == token)
}

// 匹配独立未读标注（如 "1条未读"、"99+条未读"、"3 unread"），避免把摘要里的 "[3条]" 误当普通未读。
fn parse_unread_label(text: &str) -> bool {
    let s = text.trim();
    if s.is_empty() {
        return false;
    }
    if let Some(prefix) = s
        .strip_suffix("条未读")
        .or_else(|| s.strip_suffix("条新消息"))
    {
        let num = prefix.trim().strip_suffix('+').unwrap_or(prefix.trim());
        return !num.is_empty()
            && num.bytes().all(|b| b.is_ascii_digit())
            && num.bytes().any(|b| b != b'0');
    }
    let lower = s.to_ascii_lowercase();
    if let Some(prefix) = lower
        .strip_suffix("unread messages")
        .or_else(|| lower.strip_suffix("unread message"))
        .or_else(|| lower.strip_suffix("unread"))
    {
        let num = prefix.trim().strip_suffix('+').unwrap_or(prefix.trim());
        return !num.is_empty()
            && num.bytes().all(|b| b.is_ascii_digit())
            && num.bytes().any(|b| b != b'0');
    }
    false
}

fn wechat_cell_status(name: &str) -> WeChatCellStatus {
    let mut unread = false;
    for raw in name.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if line == "消息免打扰"
            || line == "免打扰"
            || line.eq_ignore_ascii_case("muted")
            || line.contains("消息免打扰")
        {
            return WeChatCellStatus::Muted;
        }
        if parse_unread_label(line) {
            unread = true;
        }
    }
    if unread {
        WeChatCellStatus::NormalUnread
    } else {
        WeChatCellStatus::NormalRead
    }
}

fn qq_item_is_normal_unread(
    has_red_badge: bool,
    has_grey_badge: bool,
    has_unread_label: bool,
    has_no_disturb: bool,
) -> bool {
    has_red_badge || (has_unread_label && !has_grey_badge && !has_no_disturb)
}

unsafe fn variant_bstr(text: &str) -> windows::Win32::System::Variant::VARIANT {
    use windows::Win32::System::Variant::{VARIANT, VARIANT_0_0, VARIANT_0_0_0, VT_BSTR};
    let mut v = VARIANT::default();
    v.Anonymous.Anonymous = ManuallyDrop::new(VARIANT_0_0 {
        vt: VT_BSTR,
        wReserved1: 0,
        wReserved2: 0,
        wReserved3: 0,
        Anonymous: VARIANT_0_0_0 {
            bstrVal: ManuallyDrop::new(windows::core::BSTR::from(text)),
        },
    });
    v
}

unsafe fn variant_i4(val: i32) -> windows::Win32::System::Variant::VARIANT {
    use windows::Win32::System::Variant::{VARIANT, VARIANT_0_0, VARIANT_0_0_0, VT_I4};
    let mut v = VARIANT::default();
    v.Anonymous.Anonymous = ManuallyDrop::new(VARIANT_0_0 {
        vt: VT_I4,
        wReserved1: 0,
        wReserved2: 0,
        wReserved3: 0,
        Anonymous: VARIANT_0_0_0 { lVal: val },
    });
    v
}

// 仅通过 Windows 标准 UIA 读取窗口左上角头像按钮的公开 Name，绝不读进程内存或聊天数据库。
unsafe fn probe_account(
    uia: &windows::Win32::UI::Accessibility::IUIAutomation,
    hwnd: HWND,
    kind: Kind,
) -> Option<String> {
    use windows::Win32::System::Variant::VariantClear;
    use windows::Win32::UI::Accessibility::{
        TreeScope_Descendants, UIA_ButtonControlTypeId, UIA_ClassNamePropertyId,
        UIA_ControlTypePropertyId,
    };
    let root = uia
        .ElementFromHandle(windows::Win32::Foundation::HWND(hwnd))
        .ok()?;
    let find_by_class = |el: &windows::Win32::UI::Accessibility::IUIAutomationElement,
                         class_name: &str| {
        let mut val = variant_bstr(class_name);
        let cond = uia.CreatePropertyCondition(UIA_ClassNamePropertyId, &val);
        let _ = VariantClear(&mut val);
        cond.ok()
            .and_then(|c| el.FindFirst(TreeScope_Descendants, &c).ok())
    };
    let target = match kind {
        Kind::WeChat => find_by_class(&root, "mmui::ContactHeadView"),
        Kind::Qq => find_by_class(&root, "avatar user-avatar user-avatar--clip").or_else(|| {
            let card = find_by_class(&root, "user-profile-card topbar-profile")?;
            let val = variant_i4(UIA_ButtonControlTypeId.0);
            let cond = uia
                .CreatePropertyCondition(UIA_ControlTypePropertyId, &val)
                .ok()?;
            card.FindFirst(TreeScope_Descendants, &cond).ok()
        }),
    }?;
    let name = target.CurrentName().ok()?.to_string();
    parse_account_name(kind, &name)
}

unsafe fn find_by_str_prop(
    uia: &windows::Win32::UI::Accessibility::IUIAutomation,
    el: &windows::Win32::UI::Accessibility::IUIAutomationElement,
    prop: windows::Win32::UI::Accessibility::UIA_PROPERTY_ID,
    value: &str,
) -> Option<windows::Win32::UI::Accessibility::IUIAutomationElement> {
    use windows::Win32::System::Variant::VariantClear;
    use windows::Win32::UI::Accessibility::TreeScope_Descendants;
    let mut val = variant_bstr(value);
    let cond = uia.CreatePropertyCondition(prop, &val);
    let _ = VariantClear(&mut val);
    cond.ok()
        .and_then(|c| el.FindFirst(TreeScope_Descendants, &c).ok())
}

// 向目标窗口异步投递客户区坐标点击（不移动用户物理鼠标指针），解决微信 4.x Qt UIA Invoke/Select 为空实现的问题。
unsafe fn post_client_click(target: HWND, br: windows::Win32::Foundation::RECT) -> bool {
    if br.right <= br.left || br.bottom <= br.top || IsWindow(target) == 0 {
        return false;
    }
    let mut pt = POINT {
        x: (br.left + br.right) / 2,
        y: (br.top + br.bottom) / 2,
    };
    if ScreenToClient(target, &mut pt) == 0 {
        return false;
    }
    let mut cr = RECT::default();
    if GetClientRect(target, &mut cr) == 0
        || pt.x < 0
        || pt.y < 0
        || pt.x >= cr.right
        || pt.y >= cr.bottom
    {
        return false;
    }
    let lp = (((pt.y as u16) as usize) << 16 | (pt.x as u16) as usize) as isize;
    PostMessageW(target, WM_MOUSEMOVE, 0, lp);
    PostMessageW(target, WM_LBUTTONDOWN, 1, lp); // MK_LBUTTON
    std::thread::sleep(Duration::from_millis(25));
    PostMessageW(target, WM_LBUTTONUP, 0, lp);
    true
}

unsafe fn activate_uia_element(
    hwnd: HWND,
    kind: Kind,
    el: &windows::Win32::UI::Accessibility::IUIAutomationElement,
) -> bool {
    use windows::Win32::UI::Accessibility::{
        IUIAutomationInvokePattern, IUIAutomationLegacyIAccessiblePattern,
        IUIAutomationSelectionItemPattern, UIA_InvokePatternId, UIA_LegacyIAccessiblePatternId,
        UIA_SelectionItemPatternId,
    };
    let sel = el
        .GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId)
        .ok();
    let is_selected = || {
        sel.as_ref()
            .and_then(|p| p.CurrentIsSelected().ok())
            .is_some_and(|b| b.as_bool())
    };
    if is_selected() {
        return true;
    }
    let invoked = el
        .GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
        .ok()
        .is_some_and(|p| p.Invoke().is_ok());
    if invoked {
        if kind == Kind::WeChat {
            // 真实微信 4.x Qt 的 Invoke/Select 对外返回 S_OK 但不切换会话，校验未选中则改走客户区坐标点击。
            if sel.is_some() {
                std::thread::sleep(Duration::from_millis(45));
                if is_selected() {
                    return true;
                }
                if let Some(ref p) = sel {
                    let _ = p.Select();
                    std::thread::sleep(Duration::from_millis(45));
                    if is_selected() {
                        return true;
                    }
                }
                if let Ok(br) = el.CurrentBoundingRectangle() {
                    if post_client_click(hwnd, br) {
                        return true;
                    }
                }
            }
            return true;
        }
        return true;
    }
    if let Some(ref p) = sel {
        if p.Select().is_ok() {
            std::thread::sleep(Duration::from_millis(45));
            if is_selected() {
                return true;
            }
        }
    }
    if let Ok(br) = el.CurrentBoundingRectangle() {
        let click_target = if kind == Kind::Qq {
            let sub = FindWindowExW(hwnd, null_mut(), w!("Chrome_RenderWidgetHostHWND"), null());
            if sub.is_null() {
                hwnd
            } else {
                sub
            }
        } else {
            hwnd
        };
        if post_client_click(click_target, br) {
            return true;
        }
    }
    el.GetCurrentPatternAs::<IUIAutomationLegacyIAccessiblePattern>(UIA_LegacyIAccessiblePatternId)
        .ok()
        .is_some_and(|p| p.DoDefaultAction().is_ok())
}

unsafe fn is_active_embedded(host: HWND, pane: HWND, hwnd: HWND, pid: u32) -> bool {
    let mut cur_pid = 0;
    if GetWindowThreadProcessId(hwnd, &mut cur_pid) == 0
        || cur_pid != pid
        || IsHungAppWindow(hwnd) != 0
        || GetParent(hwnd) != pane
        || GetParent(pane) != host
        || IsWindowVisible(host) == 0
        || IsIconic(host) != 0
        || IsWindowVisible(pane) == 0
    {
        return false;
    }
    let mut r = RECT::default();
    if GetClientRect(pane, &mut r) == 0 || r.right <= 2 || r.bottom <= 2 {
        return false;
    }
    let mut pt = POINT {
        x: r.right / 2,
        y: r.bottom / 2,
    };
    ClientToScreen(pane, &mut pt) != 0
        && ScreenToClient(host, &mut pt) != 0
        && ChildWindowFromPointEx(host, pt, CWP_SKIPINVISIBLE) == pane
}

unsafe fn ensure_wechat_session_list(
    uia: &windows::Win32::UI::Accessibility::IUIAutomation,
    root: &windows::Win32::UI::Accessibility::IUIAutomationElement,
    hwnd: HWND,
) -> Option<windows::Win32::UI::Accessibility::IUIAutomationElement> {
    use windows::Win32::System::Variant::VariantClear;
    use windows::Win32::UI::Accessibility::{
        TreeScope_Descendants, UIA_AutomationIdPropertyId, UIA_ClassNamePropertyId,
    };
    let find_list = || {
        find_by_str_prop(uia, root, UIA_AutomationIdPropertyId, "session_list")
            .or_else(|| find_by_str_prop(uia, root, UIA_ClassNamePropertyId, "mmui::XTableView"))
            .filter(|el| {
                el.CurrentBoundingRectangle()
                    .is_ok_and(|r| r.right > r.left && r.bottom > r.top)
            })
    };
    if let Some(list) = find_list() {
        return Some(list);
    }
    // 当前可能停在通讯录/收藏等页，先点左侧「微信/聊天」导航项切回会话列表。
    let mut wr = RECT::default();
    if GetWindowRect(hwnd, &mut wr) == 0 {
        return None;
    }
    let max_x = wr.left + (100 * GetDpiForWindow(hwnd).clamp(96, 480) as i32 + 48) / 96;
    let mut val = variant_bstr("mmui::XTabBarItem");
    let cond = uia.CreatePropertyCondition(UIA_ClassNamePropertyId, &val);
    let _ = VariantClear(&mut val);
    if let Ok(all) = cond
        .ok()
        .and_then(|c| root.FindAll(TreeScope_Descendants, &c).ok())
        .ok_or(())
    {
        let len = all.Length().unwrap_or(0).min(12);
        let mut fallback = None;
        let mut best_y = i32::MAX;
        for idx in 0..len {
            let Ok(btn) = all.GetElement(idx) else {
                continue;
            };
            let Ok(br) = btn.CurrentBoundingRectangle() else {
                continue;
            };
            if br.right <= br.left || br.bottom <= br.top || br.left >= max_x {
                continue;
            }
            let name = btn.CurrentName().map(|s| s.to_string()).unwrap_or_default();
            let t = name.trim();
            if t == "微信" || t == "聊天" || t.eq_ignore_ascii_case("chats") {
                if !post_client_click(hwnd, br) {
                    activate_uia_element(hwnd, Kind::WeChat, &btn);
                }
                std::thread::sleep(Duration::from_millis(120));
                return find_list();
            }
            if br.top < best_y {
                best_y = br.top;
                fallback = Some((btn, br));
            }
        }
        if let Some((btn, br)) = fallback {
            if !post_client_click(hwnd, br) {
                activate_uia_element(hwnd, Kind::WeChat, &btn);
            }
            std::thread::sleep(Duration::from_millis(120));
            return find_list();
        }
    }
    None
}

unsafe fn focus_wechat_unread(
    uia: &windows::Win32::UI::Accessibility::IUIAutomation,
    hwnd: HWND,
    templates: &mut Option<badge::Templates>,
) -> bool {
    let Ok(root) = uia.ElementFromHandle(windows::Win32::Foundation::HWND(hwnd)) else {
        return false;
    };
    let Some(list) = ensure_wechat_session_list(uia, &root, hwnd) else {
        return false;
    };
    let Ok(list_rect) = list.CurrentBoundingRectangle() else {
        return false;
    };
    let Ok(walker) = uia.ControlViewWalker() else {
        return false;
    };
    let mut items = Vec::new();
    let mut cur = walker.GetFirstChildElement(&list).ok();
    while let Some(el) = cur {
        if items.len() >= 40 {
            break;
        }
        if let Ok(br) = el.CurrentBoundingRectangle() {
            if br.right > br.left
                && br.bottom > br.top
                && br.bottom > list_rect.top
                && br.top < list_rect.bottom
            {
                items.push((br.top, br, el.clone()));
            }
        }
        cur = walker.GetNextSiblingElement(&el).ok();
    }
    items.sort_by_key(|(top, _, _)| *top);

    let mut fallback_els = Vec::new();
    let mut fallback_rects = Vec::new();
    for (_, br, el) in items {
        let name = el.CurrentName().map(|s| s.to_string()).unwrap_or_default();
        match wechat_cell_status(&name) {
            WeChatCellStatus::Muted => continue,
            WeChatCellStatus::NormalUnread => return activate_uia_element(hwnd, Kind::WeChat, &el),
            WeChatCellStatus::NormalRead => {
                let mut tl = POINT {
                    x: br.left,
                    y: br.top,
                };
                let mut rb = POINT {
                    x: br.right,
                    y: br.bottom,
                };
                if ScreenToClient(hwnd, &mut tl) != 0 && ScreenToClient(hwnd, &mut rb) != 0 {
                    fallback_els.push(el);
                    fallback_rects.push((tl.x, tl.y, rb.x, rb.y));
                }
            }
        }
    }
    if fallback_rects.is_empty() {
        return false;
    }
    let tmpl = templates.get_or_insert_with(|| badge::Templates::build());
    let Some(idx) = badge::find_wechat_badge_row(hwnd, &fallback_rects, tmpl) else {
        return false;
    };
    activate_uia_element(hwnd, Kind::WeChat, &fallback_els[idx])
}

unsafe fn find_qq_session_list(
    walker: &windows::Win32::UI::Accessibility::IUIAutomationTreeWalker,
    scope: &windows::Win32::UI::Accessibility::IUIAutomationElement,
) -> Option<windows::Win32::UI::Accessibility::IUIAutomationElement> {
    let mut q = VecDeque::new();
    q.push_back(scope.clone());
    let mut visited = 0usize;
    while let Some(cur) = q.pop_front() {
        if visited >= 2000 {
            break;
        }
        visited += 1;
        if let Ok(cls) = cur.CurrentClassName() {
            let s = cls.to_string();
            if class_has_token(&s, "recent-contact-list")
                && cur
                    .CurrentBoundingRectangle()
                    .is_ok_and(|r| r.right > r.left && r.bottom > r.top)
            {
                return Some(cur);
            }
            if class_has_token(&s, "ml-list") || class_has_token(&s, "chat-msg-area") {
                continue;
            }
        }
        let mut child = walker.GetFirstChildElement(&cur).ok();
        while let Some(ch) = child {
            q.push_back(ch.clone());
            child = walker.GetNextSiblingElement(&ch).ok();
        }
    }
    None
}

unsafe fn switch_qq_to_messages_tab(
    hwnd: HWND,
    walker: &windows::Win32::UI::Accessibility::IUIAutomationTreeWalker,
    scope: &windows::Win32::UI::Accessibility::IUIAutomationElement,
) -> bool {
    use windows::Win32::UI::Accessibility::{
        IUIAutomationTogglePattern, ToggleState_On, UIA_ButtonControlTypeId, UIA_TogglePatternId,
    };
    let mut q = VecDeque::new();
    q.push_back(scope.clone());
    let mut visited = 0usize;
    while let Some(cur) = q.pop_front() {
        if visited >= 1200 {
            break;
        }
        visited += 1;
        let is_btn = cur
            .CurrentControlType()
            .is_ok_and(|t| t == UIA_ButtonControlTypeId);
        if is_btn {
            let cls = cur
                .CurrentClassName()
                .map(|s| s.to_string())
                .unwrap_or_default();
            let name = cur.CurrentName().map(|s| s.to_string()).unwrap_or_default();
            if class_has_token(&cls, "nav-item")
                && (name.contains("消息") || name.to_ascii_lowercase().contains("message"))
            {
                if let Ok(tp) =
                    cur.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
                {
                    if tp.CurrentToggleState().ok() != Some(ToggleState_On) && tp.Toggle().is_ok() {
                        return true;
                    }
                }
                return activate_uia_element(hwnd, Kind::Qq, &cur);
            }
        }
        let mut child = walker.GetFirstChildElement(&cur).ok();
        while let Some(ch) = child {
            q.push_back(ch.clone());
            child = walker.GetNextSiblingElement(&ch).ok();
        }
    }
    false
}

unsafe fn qq_contact_item_unread(
    raw: &windows::Win32::UI::Accessibility::IUIAutomationTreeWalker,
    item: &windows::Win32::UI::Accessibility::IUIAutomationElement,
) -> bool {
    let mut q = VecDeque::new();
    q.push_back(item.clone());
    let (mut visited, mut has_red, mut has_grey, mut has_label, mut has_no_disturb) =
        (0usize, false, false, false, false);
    while let Some(cur) = q.pop_front() {
        if visited >= 80 {
            break;
        }
        visited += 1;
        let cls = cur
            .CurrentClassName()
            .map(|s| s.to_string())
            .unwrap_or_default();
        let name = cur.CurrentName().map(|s| s.to_string()).unwrap_or_default();
        if class_has_token(&cls, "q-badge__grey") || class_has_token(&cls, "q-badge__gray") {
            has_grey = true;
        } else if class_has_token(&cls, "q-badge__red") || class_has_token(&cls, "red-dot") {
            has_red = true;
        }
        if class_has_token(&cls, "no-disturb-icon") || name.trim() == "免打扰" {
            has_no_disturb = true;
        }
        if parse_unread_label(&name) {
            has_label = true;
        }
        let mut child = raw.GetFirstChildElement(&cur).ok();
        while let Some(ch) = child {
            q.push_back(ch.clone());
            child = raw.GetNextSiblingElement(&ch).ok();
        }
    }
    qq_item_is_normal_unread(has_red, has_grey, has_label, has_no_disturb)
}

unsafe fn focus_qq_unread(
    uia: &windows::Win32::UI::Accessibility::IUIAutomation,
    hwnd: HWND,
) -> bool {
    use windows::Win32::UI::Accessibility::UIA_AutomationIdPropertyId;
    let Ok(root) = uia.ElementFromHandle(windows::Win32::Foundation::HWND(hwnd)) else {
        return false;
    };
    let scope =
        find_by_str_prop(uia, &root, UIA_AutomationIdPropertyId, "RootWebArea").unwrap_or(root);
    let Ok(walker) = uia.ControlViewWalker() else {
        return false;
    };
    let Ok(raw) = uia.RawViewWalker() else {
        return false;
    };
    let list = match find_qq_session_list(&walker, &scope) {
        Some(el) => el,
        None => {
            if !switch_qq_to_messages_tab(hwnd, &walker, &scope) {
                return false;
            }
            std::thread::sleep(Duration::from_millis(120));
            let Some(el) = find_qq_session_list(&walker, &scope) else {
                return false;
            };
            el
        }
    };
    let Ok(list_rect) = list.CurrentBoundingRectangle() else {
        return false;
    };
    let mut items = Vec::new();
    let mut q = VecDeque::new();
    q.push_back(list);
    let mut visited = 0usize;
    while let Some(cur) = q.pop_front() {
        if visited >= 400 || items.len() >= 40 {
            break;
        }
        visited += 1;
        let cls = cur
            .CurrentClassName()
            .map(|s| s.to_string())
            .unwrap_or_default();
        if class_has_token(&cls, "recent-contact-item") {
            if let Ok(br) = cur.CurrentBoundingRectangle() {
                if br.right > br.left
                    && br.bottom > br.top
                    && br.bottom > list_rect.top
                    && br.top < list_rect.bottom
                {
                    items.push((br.top, cls, cur));
                }
            }
            continue;
        }
        let mut child = walker.GetFirstChildElement(&cur).ok();
        while let Some(ch) = child {
            q.push_back(ch.clone());
            child = walker.GetNextSiblingElement(&ch).ok();
        }
    }
    items.sort_by_key(|(top, _, _)| *top);
    for (_, cls, item) in items {
        if qq_contact_item_unread(&raw, &item) {
            if class_has_token(&cls, "recent-contact-item--selected") {
                return true;
            }
            if activate_uia_element(hwnd, Kind::Qq, &item) {
                std::thread::sleep(Duration::from_millis(60));
                let selected_now = item
                    .CurrentClassName()
                    .map(|s| class_has_token(&s.to_string(), "recent-contact-item--selected"))
                    .unwrap_or(true);
                if !selected_now {
                    if let Ok(br) = item.CurrentBoundingRectangle() {
                        let sub = FindWindowExW(
                            hwnd,
                            null_mut(),
                            w!("Chrome_RenderWidgetHostHWND"),
                            null(),
                        );
                        post_client_click(if sub.is_null() { hwnd } else { sub }, br);
                    }
                }
                return true;
            }
            return false;
        }
    }
    false
}

unsafe fn focus_unread_with_retry(
    uia: &windows::Win32::UI::Accessibility::IUIAutomation,
    host: HWND,
    pane: HWND,
    hwnd: HWND,
    pid: u32,
    kind: Kind,
    templates: &mut Option<badge::Templates>,
) {
    // 窗口刚从离屏表面切回宿主时预留硬件渲染首帧时间，并做补试；若用户已切走账号则立刻放弃。
    for delay_ms in [100u64, 180, 260] {
        std::thread::sleep(Duration::from_millis(delay_ms));
        if !is_active_embedded(host, pane, hwnd, pid) {
            return;
        }
        let done = match kind {
            Kind::WeChat => focus_wechat_unread(uia, hwnd, templates),
            Kind::Qq => focus_qq_unread(uia, hwnd),
        };
        if done {
            return;
        }
    }
}

pub fn account_worker(host: HWND) -> (SyncSender<UiaRequest>, Receiver<(usize, String)>) {
    let owner = host as usize;
    let (tx, rx) = mpsc::sync_channel::<UiaRequest>(32);
    let (out_tx, out_rx) = mpsc::channel::<(usize, String)>();
    std::thread::spawn(move || unsafe {
        use windows::Win32::System::Com::{
            CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
            COINIT_MULTITHREADED,
        };
        use windows::Win32::UI::Accessibility::{CUIAutomation, IUIAutomation};
        let init = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
        let uia =
            CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok();
        let mut templates: Option<badge::Templates> = None;
        while let Ok(job) = rx.recv() {
            let Some(ref uia) = uia else {
                continue;
            };
            match job {
                UiaRequest::ProbeAccount { hwnd, pid, kind } => {
                    let hwnd_ptr = hwnd as HWND;
                    let mut cur_pid = 0;
                    if GetWindowThreadProcessId(hwnd_ptr, &mut cur_pid) == 0
                        || cur_pid != pid
                        || IsHungAppWindow(hwnd_ptr) != 0
                    {
                        continue;
                    }
                    if let Some(account) = probe_account(uia, hwnd_ptr, kind) {
                        if out_tx.send((hwnd, account)).is_ok() {
                            PostMessageW(owner as _, ACCOUNT_READY, 0, 0);
                        }
                    }
                }
                UiaRequest::FocusUnread {
                    hwnd,
                    pid,
                    kind,
                    pane,
                } => {
                    focus_unread_with_retry(
                        uia,
                        owner as HWND,
                        pane as HWND,
                        hwnd as HWND,
                        pid,
                        kind,
                        &mut templates,
                    );
                }
            }
        }
        if init {
            CoUninitialize();
        }
    });
    (tx, out_rx)
}

#[test]
fn account_name_parsing_and_platform_isolation() {
    assert_eq!(
        parse_account_name(Kind::WeChat, "Alice").as_deref(),
        Some("wechat:account:Alice")
    );
    assert_eq!(
        parse_account_name(Kind::Qq, "Alice的头像").as_deref(),
        Some("qq:account:Alice")
    );
    assert_eq!(
        parse_account_name(Kind::Qq, "Carol的个人头像").as_deref(),
        Some("qq:account:Carol")
    );
    assert_eq!(
        parse_account_name(Kind::Qq, "Bob avatar").as_deref(),
        Some("qq:account:Bob")
    );
    assert_ne!(
        parse_account_name(Kind::WeChat, "Alice"),
        parse_account_name(Kind::Qq, "Alice的头像")
    );
    assert_eq!(parse_account_name(Kind::WeChat, "   "), None);
    assert_eq!(parse_account_name(Kind::Qq, "的头像"), None);
}

#[test]
fn unread_session_filtering_rules() {
    assert!(parse_unread_label("1条未读"));
    assert!(parse_unread_label("99+条未读"));
    assert!(parse_unread_label("2条新消息"));
    assert!(parse_unread_label("3 unread"));
    assert!(parse_unread_label("1 unread message"));
    assert!(!parse_unread_label("0条未读"));
    assert!(!parse_unread_label("[3条] 通知内容"));
    assert!(!parse_unread_label("明天开会未读"));

    assert_eq!(
        wechat_cell_status("工作群\n[4条] 收到\n11:22\n消息免打扰\n"),
        WeChatCellStatus::Muted
    );
    assert_eq!(
        wechat_cell_status("通知群\n2条未读\n11:22\n消息免打扰"),
        WeChatCellStatus::Muted
    );
    assert_eq!(
        wechat_cell_status("Alice\n2条未读\n你好\n11:23"),
        WeChatCellStatus::NormalUnread
    );
    // 服务号摘要带 [3条] 但无独立未读行，交由后续头像红数字角标判定，避免误切纯红点服务号。
    assert_eq!(
        wechat_cell_status("服务号\n[3条] 账单提醒\n00:03"),
        WeChatCellStatus::NormalRead
    );

    assert!(qq_item_is_normal_unread(true, false, true, false));
    assert!(qq_item_is_normal_unread(true, false, false, false));
    assert!(qq_item_is_normal_unread(false, false, true, false));
    assert!(!qq_item_is_normal_unread(false, true, true, false));
    assert!(!qq_item_is_normal_unread(false, false, true, true));
    assert!(!qq_item_is_normal_unread(false, false, false, false));

    assert!(class_has_token(
        "q-badge-sub q-badge-num q-badge__red",
        "q-badge__red"
    ));
    assert!(!class_has_token(
        "q-badge-sub q-badge-num q-badge__grey",
        "q-badge__red"
    ));
    assert!(class_has_token(
        "recent-contact-item recent-contact-item--selected",
        "recent-contact-item"
    ));
}
