#![windows_subsystem = "windows"]

use std::mem::size_of;
use std::ptr::{null, null_mut};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::{LibraryLoader::GetModuleHandleW, SystemInformation::GetTickCount64},
        UI::{
            Controls::EM_SETLIMITTEXT, HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*,
        },
    },
};

mod badge;
mod client;
mod desktop;
mod notify;
mod ui;
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
use client::{Client, Kind};
use desktop::Settings;
use std::cell::RefCell;
use windows_sys::Win32::UI::{
    Accessibility::*,
    Controls::{DRAWITEMSTRUCT, MEASUREITEMSTRUCT},
    Shell::{NIM_ADD, NIM_DELETE, NIM_MODIFY},
};

const CLASS: *const u16 = w!("FocusWindow.Host");
const CLIENT_EVENT: u32 = WM_APP + 5;
const RESIZE: u32 = WM_APP + 6;
const SCAN_TIMER: usize = 1;
const BADGE_TIMER: usize = 2;
const FIT_TIMER: usize = 6;

struct Render {
    dark: bool,
    collapsed: bool,
    canvas: ui::Canvas,
    items: Vec<ui::ItemView>,
    selected: usize,
    side_brush: HBRUSH,
    paper_brush: HBRUSH,
}

impl Render {
    unsafe fn new(dark: bool, collapsed: bool, canvas: ui::Canvas) -> Self {
        let p = ui::palette(dark);
        Self {
            dark,
            collapsed,
            canvas,
            items: vec![],
            selected: 0,
            side_brush: CreateSolidBrush(ui::colorref(p.side)),
            paper_brush: CreateSolidBrush(ui::colorref(p.paper)),
        }
    }
    unsafe fn set_dark(&mut self, dark: bool) {
        if self.dark == dark {
            return;
        }
        self.dark = dark;
        let p = ui::palette(dark);
        let old_side =
            std::mem::replace(&mut self.side_brush, CreateSolidBrush(ui::colorref(p.side)));
        let old_paper = std::mem::replace(
            &mut self.paper_brush,
            CreateSolidBrush(ui::colorref(p.paper)),
        );
        if !old_side.is_null() {
            DeleteObject(old_side as _);
        }
        if !old_paper.is_null() {
            DeleteObject(old_paper as _);
        }
    }
}

impl Drop for Render {
    fn drop(&mut self) {
        unsafe {
            if !self.side_brush.is_null() {
                DeleteObject(self.side_brush as _);
            }
            if !self.paper_brush.is_null() {
                DeleteObject(self.paper_brush as _);
            }
        }
    }
}

struct App {
    host: HWND,
    list: HWND,
    tooltip: HWND,
    clients: Vec<Client>,
    selected: usize,
    settings: Settings,
    dark: bool,
    tray: bool,
    pulse: notify::Pulse,
    taskbar_badge: notify::TaskbarBadge,
    native_click: notify::NativeClick,
    tray_flash: notify::TrayFlash,
    startup: bool,
    shell: u32,
    taskbar: u32,
    taskbar_btn: u32,
    sampler: std::sync::mpsc::SyncSender<badge::Request>,
    account_tx: std::sync::mpsc::SyncSender<client::UiaRequest>,
    account_rx: std::sync::mpsc::Receiver<(usize, String)>,
    control_guard: Option<std::time::Instant>,
    resizing: bool,
}
thread_local! {
    // Win32 可在 ShowWindow / SetParent / DialogBox 内重入：绘制状态独立存放，永不因业务逻辑重入丢帧。
    static APP:RefCell<Option<App>>=const {RefCell::new(None)};
    static RENDER:RefCell<Option<Render>>=const {RefCell::new(None)};
}

unsafe fn alert(w: HWND, s: &str) {
    MessageBoxW(w, wide(s).as_ptr(), w!("Focus Window"), MB_ICONWARNING);
}

impl App {
    unsafe fn new(host: HWND, canvas: ui::Canvas, settings: Settings) -> Self {
        let dark = settings.dark();
        let collapsed = settings.collapsed;
        RENDER.with(|cell| *cell.borrow_mut() = Some(Render::new(dark, collapsed, canvas)));
        desktop::title_style(host, dark);
        let (list, tooltip) = ui::create(host);
        RegisterShellHookWindow(host);
        let pulse = notify::Pulse::new();
        let taskbar_badge = notify::TaskbarBadge::new();
        let (account_tx, account_rx) = client::account_worker(host);
        Self {
            host,
            list,
            tooltip,
            clients: vec![],
            selected: 0,
            settings,
            dark,
            tray: desktop::tray(host, NIM_ADD, 0, pulse.icon()),
            pulse,
            taskbar_badge,
            native_click: notify::NativeClick::default(),
            tray_flash: notify::TrayFlash::default(),
            startup: std::env::args().nth(1).as_deref() == Some("--startup"),
            shell: RegisterWindowMessageW(w!("SHELLHOOK")),
            taskbar: RegisterWindowMessageW(w!("TaskbarCreated")),
            taskbar_btn: RegisterWindowMessageW(w!("TaskbarButtonCreated")),
            sampler: badge::worker(host),
            account_tx,
            account_rx,
            control_guard: None,
            resizing: false,
        }
    }
    unsafe fn save_window_rect(&mut self) {
        if IsWindow(self.host) == 0 {
            return;
        }
        let mut wp = WINDOWPLACEMENT {
            length: size_of::<WINDOWPLACEMENT>() as u32,
            ..Default::default()
        };
        if GetWindowPlacement(self.host, &mut wp) == 0 {
            return;
        }
        let r = wp.rcNormalPosition;
        if r.right - r.left < 300 || r.bottom - r.top < 200 {
            return;
        }
        let next_rect = Some([r.left, r.top, r.right, r.bottom]);
        let next_max = wp.showCmd == SW_SHOWMAXIMIZED as u32 || IsZoomed(self.host) != 0;
        if self.settings.window != next_rect || self.settings.maximized != next_max {
            self.settings.window = next_rect;
            self.settings.maximized = next_max;
            self.save();
        }
    }
    unsafe fn sync_render(&self) {
        let items: Vec<ui::ItemView> = self.clients.iter().map(ui::ItemView::from).collect();
        let selected = self.selected;
        let dark = self.dark;
        let collapsed = self.settings.collapsed;
        RENDER.with(|cell| {
            if let Some(r) = cell.borrow_mut().as_mut() {
                r.set_dark(dark);
                r.collapsed = collapsed;
                for (i, (old, new)) in r.items.iter().zip(&items).enumerate() {
                    if old.unread != new.unread || old.count != new.count {
                        ui::redraw_row(self.list, i);
                    }
                }
                r.items = items;
                r.selected = selected;
            }
        });
    }
    fn current(&self) -> Option<&Client> {
        self.clients.get(self.selected)
    }
    fn unread(&self) -> usize {
        self.clients.iter().filter(|c| c.unread()).count()
    }
    fn total_unread(&self) -> u32 {
        self.clients
            .iter()
            .map(Client::effective_unread_count)
            .fold(0, u32::saturating_add)
    }
    unsafe fn deactivate_all(&self) {
        for c in &self.clients {
            c.deactivate();
        }
    }
    unsafe fn save(&self) {
        if let Err(e) = self.settings.save() {
            alert(
                self.host,
                &format!("无法保存配置，请将程序放在可写目录。\n{e}"),
            );
        }
    }
    unsafe fn pending(&self) -> Option<usize> {
        self.clients
            .iter()
            .enumerate()
            .filter(|(_, c)| c.pending.is_some() && c.embedded.is_some() && c.valid())
            .max_by_key(|(_, c)| c.pending)
            .map(|(i, _)| i)
    }
    unsafe fn update_tray(&self) {
        if self.tray && !desktop::tray(self.host, NIM_MODIFY, self.unread(), self.pulse.icon()) {
            desktop::tray(self.host, NIM_ADD, self.unread(), self.pulse.icon());
        }
    }
    unsafe fn update_badges(&mut self) {
        self.sync_render();
        let unread = self.unread();
        let title = if unread > 0 {
            format!("Focus Window · {unread} 个窗口有未读消息")
        } else {
            "Focus Window".into()
        };
        SetWindowTextW(self.host, wide(&title).as_ptr());
        self.pulse.sync(self.host, self.pending().is_some());
        self.taskbar_badge.sync(self.host, self.total_unread());
        self.update_tray();
    }
    unsafe fn refresh_list(&mut self) {
        self.sync_render();
        if self.clients.iter().any(|c| c.embedded.is_some()) {
            self.hide_qq_tabs();
            SetTimer(self.host, notify::TRAY_INPUT, 15, None);
            SetTimer(self.host, notify::TRAY_FLASH, 150, None);
        } else {
            KillTimer(self.host, notify::TRAY_INPUT);
            self.native_click = notify::NativeClick::default();
            KillTimer(self.host, notify::TRAY_FLASH);
            self.tray_flash = notify::TrayFlash::default();
        }
        let top = SendMessageW(self.list, LB_GETTOPINDEX, 0, 0);
        SendMessageW(self.list, LB_RESETCONTENT, 0, 0);
        for c in &self.clients {
            let label = format!(
                "{}，{}，{}",
                c.name(),
                c.kind.label(),
                if c.embedded.is_some() {
                    "已接入"
                } else {
                    "独立窗口"
                }
            );
            SendMessageW(self.list, LB_ADDSTRING, 0, wide(&label).as_ptr() as _);
        }
        SendMessageW(self.list, LB_SETTOPINDEX, top as _, 0);
        SendMessageW(self.list, LB_SETCURSEL, self.selected, 0);
        InvalidateRect(self.list, null(), 0);
        self.update_badges();
    }
    unsafe fn layout(&mut self) {
        self.layout_inner(true);
    }
    unsafe fn sync_surfaces(&mut self) -> bool {
        let live = IsWindowVisible(self.host) != 0
            && IsIconic(self.host) == 0
            && self.current().is_some_and(|c| c.embedded.is_some());
        let mut restored = false;
        let area = ui::embed_area(self.host, self.settings.collapsed);
        for (i, c) in self.clients.iter_mut().enumerate() {
            if c.embedded.is_some() && c.valid() {
                restored |= c.sync_surface(self.host, live, i == self.selected, area);
            }
        }
        restored
    }
    unsafe fn layout_inner(&mut self, reorder: bool) {
        // 多个容器从独立表面回到宿主后，按选中账号恢复层叠顺序。
        let restored = !self.resizing && self.sync_surfaces();
        let reorder = reorder || restored;
        self.sync_render();
        let pending_free = self.clients.iter().filter(|c| c.embedded.is_none()).count();
        ui::update_tooltips(
            self.host,
            self.tooltip,
            self.settings.collapsed,
            pending_free,
        );
        if IsIconic(self.host) != 0 {
            return;
        }
        let area = ui::layout(self.host, self.current(), self.settings.collapsed);
        self.position_clients(area, reorder);
        ui::redraw_controls(self.host, self.list);
    }
    unsafe fn position_clients(&self, area: RECT, reorder: bool) {
        let visible = self.current().is_some_and(|c| c.embedded.is_some());
        if let Some(c) = self.current() {
            c.place(area, true, visible, self.resizing, reorder);
        }
        for (i, c) in self.clients.iter().enumerate() {
            if i != self.selected {
                c.place(area, false, visible, self.resizing, reorder);
            }
        }
        if visible && !self.resizing {
            SetTimer(self.host, FIT_TIMER, 120, None);
        } else {
            KillTimer(self.host, FIT_TIMER);
        }
    }
    unsafe fn hide_qq_tabs(&mut self) {
        for c in &self.clients {
            c.hide_qq_tab(&mut self.taskbar_badge, true);
        }
    }
    unsafe fn refit_embedded(&mut self) {
        KillTimer(self.host, FIT_TIMER);
        if self.resizing || IsIconic(self.host) != 0 {
            return;
        }
        for i in 0..self.clients.len() {
            if self.clients[i].embedded.is_some() {
                self.sync_client_control(i);
            }
        }
        if IsIconic(self.host) != 0 {
            return;
        }
        for c in &self.clients {
            if c.embedded.is_some() {
                c.fit_child();
            }
        }
    }
    unsafe fn sync_client_control(&mut self, i: usize) {
        let Some(action) = self
            .clients
            .get(i)
            .and_then(|c| c.inspect_control(self.resizing))
        else {
            return;
        };
        let host_active = IsWindowVisible(self.host) != 0 && IsIconic(self.host) == 0;
        let is_current = i == self.selected;
        let guarded = self
            .control_guard
            .is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(250));
        if IsIconic(self.host) == 0 || action == client::ControlAction::Refit {
            if let Some(c) = self.clients.get(i) {
                c.fit_child();
            }
        } else if let Some(c) = self.clients.get(i) {
            if IsIconic(c.hwnd) != 0 || IsZoomed(c.hwnd) != 0 {
                ShowWindowAsync(c.hwnd, SW_RESTORE);
            }
            if GetWindowLongW(c.hwnd, GWL_STYLE) as u32 & WS_VISIBLE == 0 {
                ShowWindowAsync(c.hwnd, SW_SHOWNOACTIVATE);
            }
        }
        if !host_active || !is_current || guarded {
            return;
        }
        match action {
            client::ControlAction::Minimize => {
                self.control_guard = Some(std::time::Instant::now());
                ShowWindow(self.host, SW_MINIMIZE);
            }
            client::ControlAction::Maximize => {
                self.control_guard = Some(std::time::Instant::now());
                ShowWindow(
                    self.host,
                    if IsZoomed(self.host) != 0 {
                        SW_RESTORE
                    } else {
                        SW_MAXIMIZE
                    },
                );
                self.layout();
            }
            client::ControlAction::Close => {
                self.control_guard = Some(std::time::Instant::now());
                PostMessageW(self.host, WM_CLOSE, 0, 0);
            }
            client::ControlAction::Refit => {}
        }
    }
    unsafe fn select(&mut self, i: usize, activate: bool) {
        if i >= self.clients.len() {
            return;
        }
        let prev = self.selected;
        let switching = prev != i
            && self.current().is_some_and(|c| c.embedded.is_some())
            && self.clients[i].embedded.is_some()
            && IsIconic(self.host) == 0;
        if prev != i {
            if let Some(old) = self.clients.get(prev) {
                old.deactivate();
            }
        }
        self.selected = i;
        if activate && self.clients[i].embedded.is_some() {
            KillTimer(self.host, notify::RESTORE);
            self.clients[i].acknowledge();
            self.tray_flash.acknowledge(self.clients[i].number);
        }
        self.update_badges();
        if SendMessageW(self.list, LB_GETCURSEL, 0, 0) != i as isize {
            SendMessageW(self.list, LB_SETCURSEL, i, 0);
        }
        if switching {
            // 切换已接入账号只更新内容区与标题。列表控件自己绘制新旧选中行。
            self.sync_surfaces();
            let area = ui::embed_area(self.host, self.settings.collapsed);
            self.position_clients(area, true);
            InvalidateRect(
                self.host,
                &RECT {
                    left: area.left,
                    top: 0,
                    right: area.right,
                    bottom: area.top,
                },
                0,
            );
        } else {
            self.layout();
        }
        if activate && self.clients[i].embedded.is_some() {
            self.clients[i].activate();
        }
    }
    unsafe fn scan(&mut self) {
        if self.resizing || GetCapture() == self.list {
            return;
        }
        let before = self.current().map(|c| c.hwnd);
        let n = self.clients.len();
        self.clients.retain_mut(|c| {
            let keep = c.valid() || !c.detach(&mut self.taskbar_badge);
            if !keep {
                self.tray_flash.forget(c.number);
                self.native_click.forget(c.number);
            }
            keep
        });
        let mut changed = self.clients.len() != n;
        for mut c in client::discover() {
            if self.clients.iter().any(|old| old.hwnd == c.hwnd) {
                continue;
            }
            if let Some(name) = self.settings.note_for(&c) {
                c.note = name;
            }
            if self.startup {
                // 只尝试首次出现的独立主窗口；主动弹出后不再抢回。
                let _ = c.attach(self.host);
            }
            self.clients.push(c);
            changed = true;
        }
        if changed {
            // 已保存的顺序优先，同一进程的多个 QQ 窗口按句柄稳定排序。
            self.clients
                .sort_by_key(|c| (self.settings.rank(c), c.start_time, c.pid, c.hwnd));
            // 复用当前空闲的最小正整数序号，关闭再重开不会无限递增。
            for i in 0..self.clients.len() {
                if self.clients[i].number == 0 {
                    let num = next_free_number(&self.clients);
                    self.clients[i].number = num;
                }
            }
            if self.settings.order.is_empty() && !self.clients.is_empty() {
                self.settings.remember(&self.clients);
                self.save();
            }
            self.selected = self
                .clients
                .iter()
                .position(|c| Some(c.hwnd) == before)
                .unwrap_or(0);
            self.tray_flash.refresh_ids();
            self.refresh_list();
            self.layout();
        }
        self.probe_accounts();
    }
    fn probe_accounts(&mut self) {
        for c in &mut self.clients {
            if c.account.is_none() && c.account_probes < 8 {
                c.account_probes += 1;
                let _ = self.account_tx.try_send(client::UiaRequest::ProbeAccount {
                    hwnd: c.hwnd as usize,
                    pid: c.pid,
                    kind: c.kind,
                });
            }
        }
    }
    unsafe fn apply_accounts(&mut self) {
        let before = self.current().map(|c| c.hwnd);
        let mut ui_changed = false;
        let mut save_needed = false;
        while let Ok((hwnd, account)) = self.account_rx.try_recv() {
            let Some(i) = self.clients.iter().position(|c| c.hwnd as usize == hwnd) else {
                continue;
            };
            if self.clients[i].account.as_deref() == Some(account.as_str()) {
                continue;
            }
            self.clients[i].account = Some(account);
            if self.clients[i].note.is_empty() {
                if let Some(note) = self.settings.note_for(&self.clients[i]) {
                    self.clients[i].note = note;
                    ui_changed = true;
                }
            } else {
                // 已有备注（含旧版进程键迁移来的备注）静默绑定到账号键。
                let note = self.clients[i].note.clone();
                self.settings.set_note(&self.clients[i], &note);
                save_needed = true;
            }
            if self.settings.rank(&self.clients[i]) != usize::MAX {
                ui_changed = true;
            }
        }
        if ui_changed {
            let prev_order: Vec<HWND> = self.clients.iter().map(|c| c.hwnd).collect();
            self.clients
                .sort_by_key(|c| (self.settings.rank(c), c.start_time, c.pid, c.hwnd));
            let reordered = prev_order
                .iter()
                .zip(self.clients.iter())
                .any(|(&h, c)| h != c.hwnd);
            if reordered {
                self.selected = self
                    .clients
                    .iter()
                    .position(|c| Some(c.hwnd) == before)
                    .unwrap_or(0);
            }
            self.refresh_list();
            self.layout();
        }
        if save_needed {
            self.settings.remember(&self.clients);
            self.save();
        }
    }
    unsafe fn dock_all(&mut self) {
        self.scan();
        let host = self.host;
        let mut first_new = None;
        let mut errors = Vec::new();
        for (i, c) in self.clients.iter_mut().enumerate() {
            if c.embedded.is_some() {
                continue;
            }
            match c.attach(host) {
                Ok(()) => {
                    if first_new.is_none() {
                        first_new = Some(i);
                    }
                }
                Err(msg) => errors.push(format!("{}：{msg}", c.name())),
            }
        }
        if let Some(first) = first_new {
            self.settings.remember(&self.clients);
            self.save();
            let target = if self.current().is_some_and(|c| c.embedded.is_some()) {
                self.selected
            } else {
                first
            };
            for (i, c) in self.clients.iter().enumerate() {
                if i != target {
                    c.deactivate();
                }
            }
            self.tray_flash.refresh_ids();
            self.refresh_list();
            self.select(target, true);
        }
        if !errors.is_empty() {
            alert(host, &format!("部分窗口未能接入：\n{}", errors.join("\n")));
        }
    }
    unsafe fn sample(&mut self) {
        if self.resizing || self.clients.is_empty() {
            return;
        }
        if self.sync_surfaces() {
            self.layout();
        }
        for i in 0..self.clients.len() {
            self.sync_client_control(i);
        }
        let mut changed = false;
        let host_live = IsWindowVisible(self.host) != 0 && IsIconic(self.host) == 0;
        for (i, c) in self.clients.iter_mut().enumerate() {
            if c.embedded.is_none() || !c.valid() {
                continue;
            }
            c.hide_qq_tab(&mut self.taskbar_badge, false);
            if let Some(n) = c.title_count() {
                if c.set_count(n) {
                    changed = true;
                }
            }
            let Some(e) = &c.embedded else { continue };
            // 仅独占合成表面或宿主当前可见账号可读取合成帧。
            let _ = self.sampler.try_send(badge::Request {
                kind: c.kind,
                hwnd: c.hwnd as usize,
                pid: c.pid,
                pane: e.pane as usize,
                root: if c.parked() { e.surface } else { self.host } as usize,
                allow_full: c.parked() || (i == self.selected && host_live),
            });
        }
        if changed {
            self.update_badges();
        } else {
            self.taskbar_badge.sync(self.host, self.total_unread());
        }
    }
    unsafe fn client_event(&mut self, event: u32, hwnd: HWND) {
        if hwnd.is_null() {
            return;
        }
        let matched = self.clients.iter().position(|c| {
            c.embedded.is_some() && (c.hwnd == hwnd || IsChild(c.hwnd, hwnd) != 0) && c.valid()
        });
        let Some(i) = matched.or_else(|| {
            if event == self.shell {
                notify::tray_owner(&self.clients, hwnd)
            } else {
                None
            }
        }) else {
            return;
        };
        let c = &mut self.clients[i];
        if matches!(
            event,
            EVENT_SYSTEM_MINIMIZEEND | EVENT_SYSTEM_FOREGROUND | EVENT_OBJECT_SHOW
        ) {
            c.hide_qq_tab(&mut self.taskbar_badge, true);
        }
        if event == self.shell {
            if !c.flash {
                c.flash = true;
                c.notify();
                self.update_badges();
            }
            return;
        }
        if event == EVENT_OBJECT_NAMECHANGE {
            if c.hwnd == hwnd {
                if let Some(n) = c.title_count() {
                    if c.set_count(n) {
                        self.update_badges();
                    }
                }
            }
            return;
        }
        if matches!(event, EVENT_SYSTEM_MINIMIZESTART | EVENT_OBJECT_HIDE) {
            if c.hwnd == hwnd {
                self.sync_client_control(i);
            }
            return;
        }
        let self_triggered = self
            .control_guard
            .is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(400));
        if event == EVENT_OBJECT_SHOW {
            if c.hwnd != hwnd || self_triggered || c.parked() {
                return;
            }
            // 仅当管理器藏在托盘或最小化时，才把微信主窗口的显示事件视为用户点了微信原生托盘图标；
            // 管理器已显示在桌面上时，不因微信内部自发 SHOW 误吞未读闪烁。
            if IsWindowVisible(self.host) == 0 || IsIconic(self.host) != 0 {
                self.show(Some(i));
            }
            return;
        }
        if event == EVENT_OBJECT_FOCUS {
            let mut gui = GUITHREADINFO {
                cbSize: size_of::<GUITHREADINFO>() as _,
                ..Default::default()
            };
            if GetGUIThreadInfo(GetWindowThreadProcessId(hwnd, null_mut()), &mut gui) == 0
                || (gui.hwndFocus != hwnd && IsChild(hwnd, gui.hwndFocus) == 0)
            {
                return;
            }
            if hwnd != c.hwnd {
                c.focus = hwnd;
            }
            if self.selected == i && IsIconic(self.host) == 0 && IsWindowVisible(self.host) != 0 {
                return;
            }
        }
        if self_triggered {
            return;
        }
        // 点击微信原生托盘图标唤醒藏在托盘/最小化的管理器，或明确切到另一账号时打开对应窗口。
        let host_hidden_or_min = IsWindowVisible(self.host) == 0 || IsIconic(self.host) != 0;
        if host_hidden_or_min || self.selected != i {
            self.show(Some(i));
        }
    }
    unsafe fn focus_unread(&self, i: usize) {
        if let Some(c) = self.clients.get(i).filter(|c| c.valid()) {
            if let Some(e) = &c.embedded {
                let _ = self.account_tx.try_send(client::UiaRequest::FocusUnread {
                    hwnd: c.hwnd as usize,
                    pid: c.pid,
                    kind: c.kind,
                    pane: e.pane as usize,
                });
            }
        }
    }
    unsafe fn open_from_tray(&mut self) {
        let target = self.pending();
        self.show(target);
        if let Some(i) = target {
            self.focus_unread(i);
        }
    }
    unsafe fn show(&mut self, target: Option<usize>) {
        KillTimer(self.host, notify::RESTORE);
        if let Some(i) = target {
            if IsWindowVisible(self.host) != 0 && IsIconic(self.host) == 0 && i != self.selected {
                SetForegroundWindow(self.host);
                self.select(i, true);
                return;
            }
            if i != self.selected {
                if let Some(old) = self.clients.get(self.selected) {
                    old.deactivate();
                }
            }
            self.selected = i;
            self.sync_render();
            SendMessageW(self.list, LB_SETCURSEL, i, 0);
        }
        if let Some(c) = self
            .clients
            .get_mut(self.selected)
            .filter(|c| c.embedded.is_some())
        {
            c.acknowledge();
            let num = c.number;
            self.tray_flash.acknowledge(num);
            self.update_badges();
        }
        ShowWindow(
            self.host,
            if IsIconic(self.host) != 0 {
                SW_RESTORE
            } else {
                SW_SHOW
            },
        );
        SetForegroundWindow(self.host);
        self.layout();
        if let Some(c) = self
            .clients
            .get_mut(self.selected)
            .filter(|c| c.embedded.is_some())
        {
            c.activate();
            self.update_badges();
        } else {
            SetFocus(if self.clients.is_empty() {
                GetDlgItem(self.host, ui::LAUNCH as i32)
            } else {
                self.list
            });
        }
    }
    unsafe fn release(&mut self) -> bool {
        let mut ok = true;
        for c in &mut self.clients {
            ok &= c.detach(&mut self.taskbar_badge);
        }
        if !ok {
            self.refresh_list();
            self.show(None);
            alert(
                self.host,
                "有窗口尚未恢复，已取消退出。请等应用响应后重试。",
            );
        }
        ok
    }
    unsafe fn theme(&mut self) {
        self.dark = self.settings.dark();
        self.sync_render();
        desktop::title_style(self.host, self.dark);
        for c in &self.clients {
            if let Some(e) = &c.embedded {
                InvalidateRect(e.pane, null(), 1);
            }
        }
        RedrawWindow(
            self.host,
            null(),
            null_mut(),
            RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN,
        );
    }
    unsafe fn command(&mut self, id: usize, code: u32) {
        let host = self.host;
        match id {
            ui::LIST if code == LBN_SELCHANGE => {
                self.select(SendMessageW(self.list, LB_GETCURSEL, 0, 0) as usize, false);
            }
            ui::TOGGLE_SIDE => {
                self.settings.collapsed = !self.settings.collapsed;
                self.save();
                self.layout_inner(false);
                // 鼠标点击折叠按钮后不让按钮残留焦点框，顺手恢复内容或列表焦点。
                if let Some(c) = self.current().filter(|c| c.embedded.is_some()) {
                    SetFocus(c.hwnd);
                } else {
                    SetFocus(self.list);
                }
            }
            ui::DOCK_ALL => self.dock_all(),
            ui::LAUNCH => {
                if let Some(kind) = desktop::choose_app(host, self.dark) {
                    if let Err(e) = desktop::launch(host, kind) {
                        alert(host, &format!("无法启动{}。\n{e}", kind.label()))
                    }
                }
            }
            ui::SCAN => self.scan(),
            ui::MENU => desktop::menu(
                host,
                self.settings.theme,
                self.dark,
                Some(GetDlgItem(host, ui::MENU as _)),
            ),
            ui::NOTE => {
                if let Some(c) = self.clients.get_mut(self.selected) {
                    if let Some(text) = desktop::rename(host, &c.note, self.dark) {
                        c.note = text.clone();
                        self.settings.set_note(c, &text);
                        self.settings.remember(&self.clients);
                        self.save();
                        self.refresh_list();
                        self.layout();
                    }
                }
            }
            ui::LOCATE => {
                if let Some(c) = self.clients.get_mut(self.selected) {
                    c.activate();
                }
            }
            ui::DOCK => {
                if let Some(c) = self.clients.get_mut(self.selected) {
                    if let Err(msg) = c.attach(host) {
                        alert(host, msg);
                        return;
                    }
                    self.settings.remember(&self.clients);
                    self.save();
                    self.refresh_list();
                    self.select(self.selected, true);
                }
            }
            ui::POP => {
                if let Some(c) = self.clients.get_mut(self.selected) {
                    if !c.detach(&mut self.taskbar_badge) {
                        alert(host, "窗口未能弹出，请稍后重试。");
                        return;
                    }
                    if c.valid() {
                        SetForegroundWindow(c.hwnd);
                    }
                    self.settings.remember(&self.clients);
                    self.save();
                    self.refresh_list();
                    self.layout();
                }
            }
            desktop::OPEN => self.open_from_tray(),
            desktop::EXIT => {
                self.save_window_rect();
                if self.release() {
                    DeregisterShellHookWindow(host);
                    self.pulse.sync(host, false);
                    self.taskbar_badge.sync(host, 0);
                    if self.tray {
                        desktop::tray(host, NIM_DELETE, 0, self.pulse.icon());
                    }
                    DestroyWindow(host);
                }
            }
            desktop::AUTOSTART => {
                if let Err(e) = desktop::toggle_startup() {
                    alert(host, &format!("自启设置未更改。\n{e}"))
                }
            }
            desktop::SYSTEM..=desktop::DARK => {
                self.settings.theme = id;
                self.theme();
                self.save();
            }
            _ => (),
        }
    }
    unsafe fn event(&mut self, m: u32, wp: usize, lp: isize) -> Option<isize> {
        let w = self.host;
        match m {
            WM_COMMAND => self.command(wp & 0xffff, (wp >> 16) as u32),
            ui::SELECT => self.select(wp, true),
            ui::MOVE => {
                let to = lp as usize;
                if wp < self.clients.len() && to < self.clients.len() && wp != to {
                    let item = self.clients.remove(wp);
                    self.clients.insert(to, item);
                    self.selected = to;
                    self.settings.remember(&self.clients);
                    self.save();
                    self.refresh_list();
                    self.layout();
                }
            }
            WM_TIMER if wp == SCAN_TIMER => self.scan(),
            WM_TIMER if wp == BADGE_TIMER => self.sample(),
            WM_TIMER if wp == FIT_TIMER => {
                self.refit_embedded();
                // QQ 的原生托盘回调可能在管理器切换账号之后才调用 AddTab。
                self.hide_qq_tabs();
            }
            WM_TIMER if wp == notify::PULSE => {
                self.pulse.tick();
                self.update_tray();
            }
            WM_TIMER if wp == notify::TRAY_INPUT => {
                if let Some(i) = self.native_click.poll(&self.clients, &mut self.tray_flash) {
                    let had_pending = self.clients[i].pending.is_some();
                    self.clients[i].hide_qq_tab(&mut self.taskbar_badge, true);
                    self.show(Some(i));
                    if had_pending {
                        self.focus_unread(i);
                    }
                }
            }
            WM_TIMER if wp == notify::TRAY_FLASH => {
                if !self.resizing {
                    let updates = self.tray_flash.poll(&self.clients);
                    let mut changed = false;
                    for (num, active) in updates {
                        if let Some(c) = self.clients.iter_mut().find(|c| c.number == num) {
                            if c.set_tray_flash(active) {
                                changed = true;
                            }
                        }
                    }
                    if changed {
                        self.update_badges();
                    }
                }
            }
            notify::PULSE_STATE => {
                return Some(self.pulse.state_bits() | ((self.total_unread() as isize) << 8));
            }
            WM_TIMER if wp == notify::RESTORE => {
                KillTimer(w, notify::RESTORE);
                if IsWindowVisible(w) != 0 && IsIconic(w) == 0 {
                    if let Some(i) = self.pending() {
                        self.select(i, true);
                        self.focus_unread(i);
                    }
                }
            }
            WM_ACTIVATE if wp as u16 == WA_INACTIVE as u16 => {
                KillTimer(w, notify::RESTORE);
                self.deactivate_all();
                return None;
            }
            WM_ACTIVATE | WM_SYSCOMMAND
                if (m == WM_ACTIVATE && wp as u16 == WA_ACTIVE as u16)
                    || (m == WM_SYSCOMMAND
                        && wp as u32 & 0xfff0 == SC_RESTORE
                        && IsIconic(w) != 0) =>
            {
                // 微信原生图标可能先激活宿主。稍等具体账号的事件，再处理普通任务栏激活。
                if self.pending().is_some() {
                    SetTimer(w, notify::RESTORE, 180, None);
                }
                return None;
            }
            badge::READY | badge::QQ_READY => {
                let kind = if m == badge::QQ_READY {
                    Kind::Qq
                } else {
                    Kind::WeChat
                };
                if let Some(c) = self.clients.iter_mut().find(|c| {
                    c.kind == kind
                        && c.embedded.as_ref().is_some_and(|e| e.pane as usize == wp)
                        && c.valid()
                }) {
                    let (changed, _) = c.set_badge(badge::Badge::from_lparam(lp));
                    if changed {
                        self.update_badges();
                    }
                }
            }
            client::ACCOUNT_READY => self.apply_accounts(),
            CLIENT_EVENT => self.client_event(wp as u32, lp as HWND),
            WM_ENTERSIZEMOVE => {
                self.resizing = true;
                badge::PAUSED.store(true, std::sync::atomic::Ordering::Relaxed);
                KillTimer(w, FIT_TIMER);
            }
            WM_SIZE if wp as u32 == SIZE_MINIMIZED => {
                if GetFocus() != w {
                    SetFocus(w);
                }
                self.deactivate_all();
                self.sync_surfaces();
                self.taskbar_badge.reapply(w, self.total_unread());
            }
            WM_SIZE if wp as u32 != SIZE_MINIMIZED => {
                self.layout_inner(false);
                if !self.resizing && matches!(wp as u32, SIZE_MAXIMIZED | SIZE_RESTORED) {
                    self.save_window_rect();
                }
            }
            WM_SHOWWINDOW | WM_DISPLAYCHANGE => {
                PostMessageW(w, RESIZE, 0, 0);
                return None;
            }
            WM_EXITSIZEMOVE => {
                self.resizing = false;
                badge::PAUSED.store(false, std::sync::atomic::Ordering::Relaxed);
                self.save_window_rect();
                self.layout_inner(false);
            }
            RESIZE => self.layout_inner(false),
            WM_DPICHANGED => {
                let r = *(lp as *const RECT);
                SetWindowPos(
                    w,
                    null_mut(),
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOACTIVATE | SWP_NOZORDER,
                );
                self.layout_inner(false);
                self.taskbar_badge.reapply(w, self.total_unread());
            }
            WM_SETTINGCHANGE | WM_THEMECHANGED => self.theme(),
            WM_CLOSE => {
                KillTimer(w, notify::RESTORE);
                self.save_window_rect();
                if self.tray && desktop::tray(w, NIM_MODIFY, self.unread(), self.pulse.icon()) {
                    if GetFocus() != w {
                        SetFocus(w);
                    }
                    self.deactivate_all();
                    ShowWindow(w, SW_HIDE);
                } else {
                    self.command(desktop::EXIT, 0);
                }
            }
            WM_ENDSESSION if wp != 0 => {
                self.release();
            }
            desktop::TRAY => match lp as u32 {
                WM_LBUTTONUP => self.open_from_tray(),
                WM_RBUTTONUP | WM_CONTEXTMENU => {
                    desktop::menu(w, self.settings.theme, self.dark, None)
                }
                _ => (),
            },
            _ if m == self.taskbar_btn && m != 0 => {
                self.taskbar_badge.reapply(w, self.total_unread());
            }
            _ if m == self.taskbar && m != 0 => {
                self.tray = desktop::tray(w, NIM_ADD, self.unread(), self.pulse.icon());
                self.hide_qq_tabs();
                self.taskbar_badge.reapply(w, self.total_unread());
                if !self.tray && IsWindowVisible(w) == 0 {
                    self.show(None);
                }
            }
            _ if m == self.shell && m != 0 && wp as u32 == HSHELL_WINDOWCREATED => {
                if let Some(c) = self.clients.iter().find(|c| c.hwnd == lp as HWND) {
                    c.hide_qq_tab(&mut self.taskbar_badge, true);
                }
            }
            _ if m == self.shell && m != 0 && wp as u32 == (HSHELL_REDRAW | HSHELL_HIGHBIT) => {
                self.client_event(m, lp as HWND);
            }
            _ => return None,
        }
        Some(0)
    }
}

unsafe extern "system" fn winproc(w: HWND, m: u32, wp: usize, lp: isize) -> isize {
    match m {
        WM_DESTROY => {
            PostQuitMessage(0);
            return 0;
        }
        WM_ERASEBKGND | WM_QUERYENDSESSION => return 1,
        WM_MEASUREITEM => {
            let collapsed = RENDER.with(|cell| {
                cell.try_borrow()
                    .ok()
                    .and_then(|s| s.as_ref().map(|r| r.collapsed))
                    .unwrap_or(false)
            });
            (*(lp as *mut MEASUREITEMSTRUCT)).itemHeight = ui::scale(
                ui::item_height(collapsed),
                GetDpiForWindow(w).max(96) as i32,
            ) as u32;
            return 1;
        }
        WM_GETMINMAXINFO => {
            let collapsed = RENDER.with(|cell| {
                cell.try_borrow()
                    .ok()
                    .and_then(|s| s.as_ref().map(|r| r.collapsed))
                    .unwrap_or(false)
            });
            let dpi = GetDpiForWindow(w).max(96) as i32;
            (*(lp as *mut MINMAXINFO)).ptMinTrackSize = POINT {
                x: ui::scale(if collapsed { 764 } else { 910 }, dpi),
                y: ui::scale(560, dpi),
            };
            return 0;
        }
        WM_DRAWITEM => {
            return RENDER.with(|cell| {
                if let Ok(mut state) = cell.try_borrow_mut() {
                    if let Some(r) = state.as_mut() {
                        r.canvas.draw(
                            &*(lp as *const DRAWITEMSTRUCT),
                            ui::palette(r.dark),
                            &r.items,
                            r.collapsed,
                        );
                        return 1;
                    }
                }
                0
            });
        }
        WM_CTLCOLORLISTBOX => {
            return RENDER.with(|cell| {
                if let Ok(state) = cell.try_borrow() {
                    if let Some(r) = state.as_ref() {
                        return r.side_brush as isize;
                    }
                }
                DefWindowProcW(w, m, wp, lp)
            });
        }
        WM_CTLCOLORSTATIC => {
            return RENDER.with(|cell| {
                if let Ok(state) = cell.try_borrow() {
                    if let Some(r) = state.as_ref() {
                        return r.paper_brush as isize;
                    }
                }
                DefWindowProcW(w, m, wp, lp)
            });
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(w, &mut ps);
            RENDER.with(|cell| {
                if let Ok(mut state) = cell.try_borrow_mut() {
                    if let Some(r) = state.as_mut() {
                        let current = r.items.get(r.selected).cloned();
                        let p = ui::palette(r.dark);
                        let collapsed = r.collapsed;
                        r.canvas
                            .paint(w, dc, p, &r.items, current.as_ref(), collapsed);
                    }
                }
            });
            EndPaint(w, &ps);
            return 0;
        }
        WM_PRINTCLIENT => {
            RENDER.with(|cell| {
                if let Ok(mut state) = cell.try_borrow_mut() {
                    if let Some(r) = state.as_mut() {
                        let current = r.items.get(r.selected).cloned();
                        let p = ui::palette(r.dark);
                        let collapsed = r.collapsed;
                        r.canvas
                            .paint(w, wp as _, p, &r.items, current.as_ref(), collapsed);
                    }
                }
            });
            return 0;
        }
        _ => (),
    }
    let result = APP.with(|cell| {
        if let Ok(mut state) = cell.try_borrow_mut() {
            state.as_mut()?.event(m, wp, lp)
        } else {
            match m {
                WM_SIZE => {
                    PostMessageW(w, RESIZE, 0, 0);
                    Some(0)
                }
                WM_CLOSE | WM_COMMAND | WM_ENDSESSION => Some(0),
                _ => None,
            }
        }
    });
    result.unwrap_or_else(|| DefWindowProcW(w, m, wp, lp))
}

unsafe extern "system" fn client_win_event(
    _: HWINEVENTHOOK,
    event: u32,
    w: HWND,
    object: i32,
    child: i32,
    _: u32,
    event_time: u32,
) {
    if w.is_null() {
        return;
    }
    if matches!(
        event,
        EVENT_OBJECT_NAMECHANGE
            | EVENT_OBJECT_HIDE
            | EVENT_OBJECT_SHOW
            | EVENT_SYSTEM_MINIMIZESTART
    ) && (object != OBJID_WINDOW || child != 0)
    {
        return;
    }
    let root = GetAncestor(w, GA_ROOT);
    if matches!(
        event,
        EVENT_OBJECT_HIDE | EVENT_OBJECT_SHOW | EVENT_SYSTEM_MINIMIZESTART
    ) {
        let pane = GetParent(w);
        if pane.is_null() || GetParent(pane) != root {
            return;
        }
    }
    APP.with(|cell| {
        if let Ok(state) = cell.try_borrow() {
            if let Some(app) = state.as_ref().filter(|a| {
                a.host == root
                    || a.clients.iter().any(|c| {
                        c.embedded
                            .as_ref()
                            .is_some_and(|e| !e.surface.is_null() && e.surface == root)
                    })
            }) {
                // 接入时 SW_RESTORE 产生的异步事件可能晚于用户的下一次切换。
                // WinEvent 的时间戳只有低 32 位，用本次启动后的实际时长比较。
                if matches!(
                    event,
                    EVENT_SYSTEM_MINIMIZEEND | EVENT_SYSTEM_FOREGROUND | EVENT_OBJECT_SHOW
                ) {
                    if let Some(e) = app
                        .clients
                        .iter()
                        .find(|c| c.hwnd == w)
                        .and_then(|c| c.embedded.as_ref())
                    {
                        let now = GetTickCount64();
                        if (now as u32).wrapping_sub(event_time) as u64 >= now - e.attached_at {
                            return;
                        }
                    }
                }
                PostMessageW(app.host, CLIENT_EVENT, event as _, w as _);
            }
        }
    });
}

unsafe fn initial_bounds(settings: &Settings, dpi: i32) -> (i32, i32, i32, i32) {
    let min_w = ui::scale(if settings.collapsed { 764 } else { 910 }, dpi);
    let min_h = ui::scale(560, dpi);
    if let Some([l, t, r, b]) = settings.window {
        let saved = RECT {
            left: l,
            top: t,
            right: r,
            bottom: b,
        };
        let mon = MonitorFromRect(&saved, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(mon, &mut info) != 0 {
            let work = info.rcWork;
            let max_w = (work.right - work.left).max(min_w);
            let max_h = (work.bottom - work.top).max(min_h);
            let width = (r - l).clamp(min_w, max_w);
            let height = (b - t).clamp(min_h, max_h);
            let x = l.clamp(work.left, (work.right - width).max(work.left));
            let y = t.clamp(work.top, (work.bottom - height).max(work.top));
            return (x, y, width, height);
        }
    }
    let mut area = RECT::default();
    SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut area as *mut RECT).cast(), 0);
    let width = ui::scale(1160, dpi).min(area.right - area.left);
    let height = ui::scale(770, dpi).min(area.bottom - area.top);
    (
        (area.left + area.right - width) / 2,
        (area.top + area.bottom - height) / 2,
        width,
        height,
    )
}

unsafe fn run() {
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    let existing = FindWindowW(CLASS, null());
    if !existing.is_null() {
        PostMessageW(existing, WM_COMMAND, desktop::OPEN, 0);
        return;
    }
    let Ok(canvas) = ui::Canvas::new() else {
        alert(null_mut(), "Direct2D 初始化失败。");
        return;
    };
    let settings = Settings::load().unwrap_or_else(|e| {
        alert(
            null_mut(),
            &format!("无法加载配置，暂时使用默认设置。\n{e}"),
        );
        Settings::default()
    });
    let module = GetModuleHandleW(null());
    let wc = WNDCLASSW {
        hInstance: module,
        lpfnWndProc: Some(winproc),
        lpszClassName: CLASS,
        hIcon: LoadIconW(module, 101 as _),
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        ..Default::default()
    };
    RegisterClassW(&wc);
    let dpi = GetDpiForSystem() as i32;
    let (x, y, width, height) = initial_bounds(&settings, dpi);
    // 仅主窗口需要同时容纳 PMv2 微信与 PMv1 QQ 的容器。
    let previous = SetThreadDpiHostingBehavior(DPI_HOSTING_BEHAVIOR_MIXED);
    let host = CreateWindowExW(
        0,
        CLASS,
        w!("Focus Window"),
        WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
        x,
        y,
        width,
        height,
        null_mut(),
        null_mut(),
        module,
        null(),
    );
    if previous != DPI_HOSTING_BEHAVIOR_INVALID {
        SetThreadDpiHostingBehavior(previous);
    }
    if host.is_null() {
        alert(null_mut(), "窗口创建失败。");
        return;
    }
    let maximized = settings.maximized;
    let mut app = App::new(host, canvas, settings);
    let hidden = app.startup && app.tray;
    let list = app.list;
    app.scan();
    app.layout();
    APP.with(|cell| *cell.borrow_mut() = Some(app));
    let hooks = [
        EVENT_OBJECT_FOCUS,
        EVENT_SYSTEM_FOREGROUND,
        EVENT_SYSTEM_MINIMIZEEND,
        EVENT_SYSTEM_MINIMIZESTART,
        EVENT_OBJECT_NAMECHANGE,
        EVENT_OBJECT_HIDE,
        EVENT_OBJECT_SHOW,
    ]
    .map(|event| {
        SetWinEventHook(
            event,
            event,
            null_mut(),
            Some(client_win_event),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        )
    });
    SetTimer(host, SCAN_TIMER, 1800, None);
    SetTimer(host, BADGE_TIMER, 450, None);
    if !hidden {
        ShowWindow(host, if maximized { SW_SHOWMAXIMIZED } else { SW_SHOW });
        SetFocus(if SendMessageW(list, LB_GETCOUNT, 0, 0) == 0 {
            GetDlgItem(host, ui::LAUNCH as i32)
        } else {
            list
        });
    }
    let mut msg = MSG::default();
    while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
        if matches!(
            msg.message,
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_NCLBUTTONDOWN
        ) {
            ui::set_keyboard_focus(false);
        }
        if msg.message == WM_KEYDOWN {
            if matches!(
                msg.wParam as u16,
                VK_TAB | VK_UP | VK_DOWN | VK_LEFT | VK_RIGHT
            ) {
                ui::set_keyboard_focus(true);
            }
            let action = match msg.wParam as u16 {
                VK_F2 => ui::NOTE,
                VK_F5 => ui::SCAN,
                VK_RETURN if msg.hwnd == list => ui::DOCK,
                _ => 0,
            };
            if action != 0 {
                SendMessageW(host, WM_COMMAND, action, 0);
                continue;
            }
        }
        if IsDialogMessageW(host, &msg) == 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    for hook in hooks {
        if !hook.is_null() {
            UnhookWinEvent(hook);
        }
    }
    APP.with(|cell| cell.take());
    RENDER.with(|cell| cell.take());
}
fn next_free_number(clients: &[Client]) -> usize {
    (1usize..)
        .find(|&n| !clients.iter().any(|c| c.number == n))
        .unwrap()
}

fn main() {
    unsafe {
        run();
    }
}

#[test]
fn free_number_reuses_smallest_gap() {
    let make = |number| Client {
        kind: client::Kind::WeChat,
        hwnd: null_mut(),
        pid: 1,
        start_time: 1,
        key: String::new(),
        account: None,
        account_probes: 0,
        number,
        note: String::new(),
        focus: null_mut(),
        badge: false,
        badge_count: 0,
        flash: false,
        tray_flash: false,
        count: 0,
        pending: None,
        embedded: None,
    };
    assert_eq!(next_free_number(&[]), 1);
    assert_eq!(next_free_number(&[make(1), make(2)]), 3);
    assert_eq!(next_free_number(&[make(1), make(3)]), 2);
    assert_eq!(next_free_number(&[make(2), make(3)]), 1);
}
