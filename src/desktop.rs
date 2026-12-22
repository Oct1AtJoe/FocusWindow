use super::*;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, io, path::PathBuf};
use windows_sys::Win32::{
    System::Registry::*,
    UI::{Controls::Dialogs::*, Shell::*},
};

pub const TRAY: u32 = WM_APP + 1;
pub const OPEN: usize = 201;
pub const EXIT: usize = 202;
pub const AUTOSTART: usize = 203;
pub const SYSTEM: usize = 204;
pub const LIGHT: usize = 205;
pub const DARK: usize = 206;

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: usize,
    pub collapsed: bool,
    pub window: Option<[i32; 4]>,
    pub maximized: bool,
    pub order: Vec<(String, String)>,
    pub notes: BTreeMap<String, String>,
}

fn is_account_key(key: &str) -> bool {
    key.starts_with("wechat:account:") || key.starts_with("qq:account:")
}

fn file() -> io::Result<PathBuf> {
    Ok(std::env::current_exe()?.with_extension("json"))
}

impl Settings {
    pub fn load() -> io::Result<Self> {
        match fs::read(file()?) {
            Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(err) => Err(err),
        }
    }
    pub fn save(&self) -> io::Result<()> {
        let path = file()?;
        let temp = path.with_extension("json.tmp");
        fs::write(&temp, serde_json::to_vec_pretty(self)?)?;
        fs::rename(temp, path)
    }
    pub fn set_note(&mut self, c: &client::Client, note: &str) {
        if let Some(account) = &c.account {
            if note.is_empty() {
                self.notes.remove(account);
            } else {
                self.notes.insert(account.clone(), note.to_string());
            }
        }
    }
    pub fn note_for(&self, c: &client::Client) -> Option<String> {
        if let Some(account) = &c.account {
            if let Some(note) = self.notes.get(account) {
                if !note.is_empty() {
                    return Some(note.clone());
                }
            }
            if let Some((_, note)) = self.order.iter().find(|(k, _)| k == account) {
                if !note.is_empty() {
                    return Some(note.clone());
                }
            }
        }
        let prefix = format!("{}-", c.key);
        self.order
            .iter()
            .find(|(key, _)| key == &c.key || key.starts_with(&prefix))
            .map(|(_, note)| note.clone())
            .filter(|n| !n.is_empty())
    }
    pub fn remember(&mut self, clients: &[client::Client]) {
        if clients.is_empty() {
            return;
        }
        let mut next: Vec<(String, String)> =
            Vec::with_capacity(self.order.len().max(clients.len()));
        for c in clients {
            let key = c.account.as_deref().unwrap_or(&c.key).to_string();
            if let Some(account) = &c.account {
                if !c.note.is_empty() {
                    self.notes.insert(account.clone(), c.note.clone());
                }
            }
            if !next.iter().any(|(k, _)| k == &key) {
                next.push((key, c.note.clone()));
            }
        }
        // 保留暂时关闭/离线的稳定账号键顺序，避免重启微信或 QQ 后顺序丢失。
        for (key, note) in &self.order {
            if next.len() >= 64 {
                break;
            }
            if is_account_key(key) && !next.iter().any(|(k, _)| k == key) {
                let kept = self.notes.get(key).cloned().unwrap_or_else(|| note.clone());
                next.push((key.clone(), kept));
            }
        }
        self.order = next;
    }
    pub fn rank(&self, c: &client::Client) -> usize {
        if let Some(account) = &c.account {
            if let Some(pos) = self.order.iter().position(|(key, _)| key == account) {
                return pos;
            }
        }
        let prefix = format!("{}-", c.key);
        self.order
            .iter()
            .position(|(key, _)| key == &c.key || key.starts_with(&prefix))
            .unwrap_or(usize::MAX)
    }
    pub unsafe fn dark(&self) -> bool {
        match self.theme {
            DARK => true,
            LIGHT => false,
            _ => {
                let mut value = 1u32;
                RegGetValueW(
                    HKEY_CURRENT_USER,
                    w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
                    w!("AppsUseLightTheme"),
                    RRF_RT_REG_DWORD,
                    null_mut(),
                    (&mut value as *mut u32).cast(),
                    &mut 4,
                );
                value == 0
            }
        }
    }
}

unsafe fn string_value(root: HKEY, key: *const u16, name: *const u16) -> Option<String> {
    let mut buf = [0u16; 2048];
    let mut bytes = size_of_val(&buf) as u32;
    if RegGetValueW(
        root,
        key,
        name,
        RRF_RT_REG_SZ,
        null_mut(),
        buf.as_mut_ptr().cast(),
        &mut bytes,
    ) != 0
    {
        return None;
    }
    Some(String::from_utf16_lossy(
        &buf[..buf.iter().position(|&n| n == 0)?],
    ))
}
#[cfg(not(test))]
const RUN: *const u16 = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
#[cfg(test)]
const RUN: *const u16 = w!("Software\\FocusWindow.TestStartup");
const APP: *const u16 = w!("FocusWindow");
fn startup_command() -> io::Result<String> {
    Ok(format!(
        "\"{}\" --startup",
        std::env::current_exe()?.display()
    ))
}
pub unsafe fn autostart() -> bool {
    string_value(HKEY_CURRENT_USER, RUN, APP).is_some_and(|v| Some(v) == startup_command().ok())
}
pub unsafe fn toggle_startup() -> io::Result<()> {
    let command = startup_command()?;
    let result = match string_value(HKEY_CURRENT_USER, RUN, APP) {
        Some(s) if s == command => RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, APP),
        Some(_) => {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "已有其他路径的同名启动项，请先在原程序关闭自启。",
            ))
        }
        None => {
            let data = wide(&command);
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                RUN,
                APP,
                REG_SZ,
                data.as_ptr().cast(),
                (data.len() * 2) as u32,
            )
        }
    };
    if result != 0 {
        return Err(io::Error::from_raw_os_error(result as i32));
    }
    Ok(())
}

#[test]
fn startup_round_trip() {
    unsafe {
        let mut scratch = null_mut();
        let mut disposition = 0;
        assert_eq!(
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                RUN,
                0,
                null(),
                REG_OPTION_VOLATILE,
                KEY_ALL_ACCESS,
                null(),
                &mut scratch,
                &mut disposition
            ),
            0
        );
        RegCloseKey(scratch);
        assert_eq!(
            disposition, REG_CREATED_NEW_KEY,
            "Refusing to touch an existing key"
        );
        assert!(!autostart());
        toggle_startup().unwrap();
        assert!(autostart());
        assert!(string_value(HKEY_CURRENT_USER, RUN, APP)
            .unwrap()
            .ends_with("\" --startup"));
        toggle_startup().unwrap();
        assert!(!autostart());
        assert_eq!(RegDeleteKeyW(HKEY_CURRENT_USER, RUN), 0);
    }
}

pub unsafe fn choose_app(host: HWND, dark: bool) -> Option<Kind> {
    let apps = [Kind::WeChat, Kind::Qq];
    let mut rows = vec![ui::PopoverRow::Header("启动应用")];
    for (id, kind) in apps.iter().enumerate() {
        rows.push(ui::PopoverRow::Action {
            id,
            label: kind.label(),
            checked: false,
            toggle: None,
            danger: false,
        });
    }
    let id = ui::show_popover(
        host,
        dark,
        "添加窗口",
        rows,
        Some(GetDlgItem(host, ui::LAUNCH as _)),
    )?;
    apps.get(id).copied()
}

unsafe fn installed_path(kind: Kind) -> Option<PathBuf> {
    match kind {
        Kind::WeChat => ["Weixin", "WeChat"].into_iter().find_map(|name| {
            let key = wide(&format!("Software\\Tencent\\{name}"));
            let dir = string_value(HKEY_CURRENT_USER, key.as_ptr(), w!("InstallPath"))?;
            let path = PathBuf::from(dir.trim_matches('"')).join(format!("{name}.exe"));
            (path.is_absolute() && path.is_file()).then_some(path)
        }),
        Kind::Qq => [
            w!("SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\QQ"),
            w!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\QQ"),
        ]
        .into_iter()
        .find_map(|key| {
            let icon = string_value(HKEY_LOCAL_MACHINE, key, w!("DisplayIcon"))?;
            let path = PathBuf::from(icon.strip_suffix(",0").unwrap_or(&icon).trim_matches('"'));
            (path.is_absolute() && kind.matches_path(&path) && path.is_file()).then_some(path)
        }),
    }
}

pub unsafe fn launch(host: HWND, kind: Kind) -> io::Result<()> {
    let mut path = installed_path(kind);
    if path.is_none() {
        let mut buf = [0u16; 1024];
        let filter = wide(match kind {
            Kind::WeChat => "微信主程序\0Weixin.exe;WeChat.exe\0",
            Kind::Qq => "QQ 主程序\0QQ.exe\0",
        });
        let title = wide(&format!("选择{}安装目录中的主程序", kind.label()));
        let mut ofn = OPENFILENAMEW {
            lStructSize: size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: host,
            lpstrFilter: filter.as_ptr(),
            lpstrFile: buf.as_mut_ptr(),
            nMaxFile: buf.len() as u32,
            lpstrTitle: title.as_ptr(),
            Flags: OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR,
            ..Default::default()
        };
        if GetOpenFileNameW(&mut ofn) == 0 {
            return Ok(());
        }
        let len = buf.iter().position(|&x| x == 0).unwrap_or(buf.len());
        path = Some(PathBuf::from(String::from_utf16_lossy(&buf[..len])));
    }
    let path = path.unwrap();
    if !path.is_absolute() || !kind.matches_path(&path) {
        return Err(io::Error::other(match kind {
            Kind::WeChat => "请选择 Weixin.exe 或 WeChat.exe",
            Kind::Qq => "请选择 QQ.exe",
        }));
    }
    std::process::Command::new(&path)
        .current_dir(path.parent().unwrap())
        .spawn()?;
    Ok(())
}

pub unsafe fn tray(host: HWND, op: u32, unread: usize, icon: HICON) -> bool {
    let mut data = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as _,
        hWnd: host,
        uID: 1,
        uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
        uCallbackMessage: TRAY,
        hIcon: icon,
        ..Default::default()
    };
    let tip = if unread == 0 {
        "Focus Window".to_string()
    } else {
        format!("Focus Window · {unread} 个窗口有未读消息")
    };
    for (slot, c) in data.szTip.iter_mut().zip(tip.encode_utf16()) {
        *slot = c;
    }
    Shell_NotifyIconW(op, &data) != 0
}

// 隔离桌面通常没有 Explorer。在交互桌面仅使用本测试的隐藏窗口验证托盘 API。
#[test]
fn tray_lifecycle() {
    unsafe {
        let w = CreateWindowExW(
            0,
            w!("STATIC"),
            null(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        assert!(!w.is_null());
        let mut pulse = notify::Pulse::new();
        let base = pulse.icon();
        let added = tray(w, NIM_ADD, 0, base);
        pulse.sync(w, true);
        let blank = pulse.icon();
        let changed = added && tray(w, NIM_MODIFY, 2, blank);
        pulse.tick();
        let normal = pulse.icon();
        pulse.sync(w, false);
        let removed = added && tray(w, NIM_DELETE, 0, base);
        DestroyWindow(w);
        assert!(!blank.is_null() && base != blank);
        assert_eq!(normal, base);
        assert!(
            added && changed && removed,
            "interactive Windows taskbar required"
        );
    }
}

pub unsafe fn menu(host: HWND, theme: usize, dark: bool, anchor: Option<HWND>) {
    let mut rows = Vec::new();
    if anchor.is_none() {
        rows.push(ui::PopoverRow::Action {
            id: OPEN,
            label: "打开管理器",
            checked: false,
            toggle: None,
            danger: false,
        });
        rows.push(ui::PopoverRow::Divider);
    }
    rows.push(ui::PopoverRow::Header("外观主题"));
    for (id, label, checked) in [
        (SYSTEM, "跟随系统", !matches!(theme, LIGHT | DARK)),
        (LIGHT, "浅色模式", theme == LIGHT),
        (DARK, "深色模式", theme == DARK),
    ] {
        rows.push(ui::PopoverRow::Action {
            id,
            label,
            checked,
            toggle: None,
            danger: false,
        });
    }
    rows.push(ui::PopoverRow::Divider);
    rows.push(ui::PopoverRow::Action {
        id: AUTOSTART,
        label: "开机自启",
        checked: false,
        toggle: Some(autostart()),
        danger: false,
    });
    rows.push(ui::PopoverRow::Divider);
    rows.push(ui::PopoverRow::Action {
        id: EXIT,
        label: "退出并恢复所有窗口",
        checked: false,
        toggle: None,
        danger: true,
    });
    if let Some(choice) = ui::show_popover(host, dark, "设置", rows, anchor) {
        PostMessageW(host, WM_COMMAND, choice, 0);
    }
}

pub unsafe fn title_style(w: HWND, dark: bool) {
    let v = dark as i32;
    windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute(w, 20, (&v as *const i32).cast(), 4);
}

pub unsafe fn rename(host: HWND, value: &str, dark: bool) -> Option<String> {
    ui::show_rename(host, value, dark)
}

#[test]
fn account_notes_persist_across_offline_and_restart() {
    let make = |kind, key: &str, account: Option<&str>, note: &str| client::Client {
        kind,
        hwnd: null_mut(),
        pid: 1,
        start_time: 1,
        key: key.into(),
        account: account.map(str::to_string),
        account_probes: 0,
        number: 1,
        note: note.into(),
        focus: null_mut(),
        badge: false,
        badge_count: 0,
        flash: false,
        tray_flash: false,
        count: 0,
        pending: None,
        embedded: None,
    };
    let mut s = Settings::default();
    let wx = make(
        client::Kind::WeChat,
        "100-aaa",
        Some("wechat:account:Alice"),
        "小绿",
    );
    let qq = make(
        client::Kind::Qq,
        "200-bbb-0x1",
        Some("qq:account:Alice"),
        "小企鹅",
    );
    s.set_note(&wx, &wx.note);
    s.set_note(&qq, &qq.note);
    s.remember(&[wx, qq]);

    // QQ 关闭离线后，仅对在线微信调用 remember 绝不能擦除 QQ 的账号备注与顺序。
    let wx_online = make(
        client::Kind::WeChat,
        "100-aaa",
        Some("wechat:account:Alice"),
        "小绿",
    );
    s.remember(&[wx_online]);
    assert_eq!(
        s.notes.get("qq:account:Alice").map(String::as_str),
        Some("小企鹅")
    );
    assert!(s.order.iter().any(|(k, _)| k == "qq:account:Alice"));

    // QQ 重登产生全新 PID/HWND，仅靠账号键即可恢复上次备注且不与同名微信串号。
    let qq_relogged = make(
        client::Kind::Qq,
        "999-zzz-0x99",
        Some("qq:account:Alice"),
        "",
    );
    let wx_relogged = make(
        client::Kind::WeChat,
        "888-yyy",
        Some("wechat:account:Alice"),
        "",
    );
    assert_eq!(s.note_for(&qq_relogged).as_deref(), Some("小企鹅"));
    assert_eq!(s.note_for(&wx_relogged).as_deref(), Some("小绿"));
    assert!(s.rank(&wx_relogged) < s.rank(&qq_relogged));

    // 用户主动清空备注后移除该账号的持久化记忆。
    s.set_note(&qq_relogged, "");
    s.remember(&[wx_relogged, qq_relogged]);
    let qq_again = make(
        client::Kind::Qq,
        "777-xxx-0x77",
        Some("qq:account:Alice"),
        "",
    );
    assert_eq!(s.note_for(&qq_again), None);
}
