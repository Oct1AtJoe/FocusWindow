use super::*;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, SyncSender};
use windows_sys::Win32::Storage::Xps::{PrintWindow, PW_CLIENTONLY};

pub const READY: u32 = WM_APP + 2;
pub const QQ_READY: u32 = WM_APP + 8;
pub static PAUSED: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Badge {
    None,
    Dot,
    Count(u32),
}

impl Badge {
    pub fn to_lparam(self) -> isize {
        match self {
            Self::None => 0,
            Self::Dot => -1,
            Self::Count(n) => n.clamp(1, 100) as isize,
        }
    }
    pub fn from_lparam(lp: isize) -> Self {
        if lp < 0 {
            Self::Dot
        } else if lp > 0 {
            Self::Count(lp as u32)
        } else {
            Self::None
        }
    }
}

pub struct Request {
    pub kind: Kind,
    pub hwnd: usize,
    pub pid: u32,
    pub pane: usize,
    pub root: usize,
    pub allow_full: bool,
}

impl Request {
    unsafe fn current(&self) -> bool {
        let (w, pane, root) = (self.hwnd as HWND, self.pane as HWND, self.root as HWND);
        if GetParent(w) != pane || GetParent(pane) != root {
            return false;
        }
        if !self.allow_full {
            return true;
        }
        let dpi = GetDpiForWindow(w).clamp(96, 480) as i32;
        let mut pt = POINT {
            x: 40 * dpi / 96,
            y: (if self.kind == Kind::Qq { 55 } else { 80 }) * dpi / 96,
        };
        IsWindowVisible(pane) != 0
            && IsIconic(root) == 0
            && ClientToScreen(w, &mut pt) != 0
            && ScreenToClient(root, &mut pt) != 0
            && ChildWindowFromPointEx(root, pt, CWP_SKIPINVISIBLE) == pane
    }
}

const TW: usize = 8;
const TH: usize = 12;

struct Templates {
    items: Vec<(char, [f32; TW * TH], f32)>,
}

fn normalize_patch(raw: &[f32], w: usize, h: usize) -> [f32; TW * TH] {
    let mut out = [0.0f32; TW * TH];
    if w == 0 || h == 0 {
        return out;
    }
    for ty in 0..TH {
        let sy = (ty as f32 + 0.5) * h as f32 / TH as f32 - 0.5;
        let y0 = sy.floor().clamp(0.0, (h - 1) as f32) as usize;
        let y1 = (y0 + 1).min(h - 1);
        let fy = (sy - y0 as f32).clamp(0.0, 1.0);
        for tx in 0..TW {
            let sx = (tx as f32 + 0.5) * w as f32 / TW as f32 - 0.5;
            let x0 = sx.floor().clamp(0.0, (w - 1) as f32) as usize;
            let x1 = (x0 + 1).min(w - 1);
            let fx = (sx - x0 as f32).clamp(0.0, 1.0);
            let v00 = raw[y0 * w + x0];
            let v10 = raw[y0 * w + x1];
            let v01 = raw[y1 * w + x0];
            let v11 = raw[y1 * w + x1];
            let top = v00 * (1.0 - fx) + v10 * fx;
            let bot = v01 * (1.0 - fx) + v11 * fx;
            out[ty * TW + tx] = top * (1.0 - fy) + bot * fy;
        }
    }
    let mean = out.iter().sum::<f32>() / (TW * TH) as f32;
    let mut norm = 0.0f32;
    for v in &mut out {
        *v -= mean;
        norm += *v * *v;
    }
    let inv = if norm > 1e-6 { 1.0 / norm.sqrt() } else { 0.0 };
    for v in &mut out {
        *v *= inv;
    }
    out
}

impl Templates {
    unsafe fn build() -> Self {
        let mut items = Vec::new();
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() {
            return Self { items };
        }
        let (bw, bh) = (32i32, 32i32);
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: bw,
                biHeight: -bh,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut ptr = null_mut();
        let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut ptr, null_mut(), 0);
        if bmp.is_null() {
            DeleteDC(dc);
            return Self { items };
        }
        let old_bmp = SelectObject(dc, bmp);
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, 0x00ffffff);
        for (face, height, weight) in [
            (w!("Microsoft YaHei UI"), -12, 400),
            (w!("Microsoft YaHei UI"), -12, 600),
            (w!("Segoe UI"), -12, 400),
            (w!("Segoe UI"), -12, 600),
            (w!("Arial"), -11, 700),
        ] {
            let font = CreateFontW(height, 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, 4, 0, face);
            if font.is_null() {
                continue;
            }
            let old_font = SelectObject(dc, font as _);
            for ch in ['0', '1', '2', '3', '4', '5', '6', '7', '8', '9', '+'] {
                let buf = std::slice::from_raw_parts_mut(ptr.cast::<u32>(), (bw * bh) as usize);
                buf.fill(0);
                let mut r = RECT {
                    left: 0,
                    top: 0,
                    right: bw,
                    bottom: bh,
                };
                let u = [ch as u16];
                DrawTextW(
                    dc,
                    u.as_ptr(),
                    1,
                    &mut r,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                );
                GdiFlush();
                let (mut x0, mut x1, mut y0, mut y1) = (bw as usize, 0usize, bh as usize, 0usize);
                for y in 0..bh as usize {
                    for x in 0..bw as usize {
                        let b = (buf[y * bw as usize + x] & 0xff) as u8;
                        if b > 30 {
                            x0 = x0.min(x);
                            x1 = x1.max(x);
                            y0 = y0.min(y);
                            y1 = y1.max(y);
                        }
                    }
                }
                if x1 >= x0 && y1 >= y0 {
                    let (cw, ch_h) = (x1 - x0 + 1, y1 - y0 + 1);
                    let mut raw = Vec::with_capacity(cw * ch_h);
                    for y in y0..=y1 {
                        for x in x0..=x1 {
                            raw.push((buf[y * bw as usize + x] & 0xff) as f32 / 255.0);
                        }
                    }
                    let aspect = cw as f32 / ch_h as f32;
                    items.push((ch, normalize_patch(&raw, cw, ch_h), aspect));
                }
            }
            SelectObject(dc, old_font);
            DeleteObject(font as _);
        }
        SelectObject(dc, old_bmp);
        DeleteObject(bmp);
        DeleteDC(dc);
        Self { items }
    }

    fn classify(&self, raw: &[f32], w: usize, h: usize) -> Option<(char, f32)> {
        let patch = normalize_patch(raw, w, h);
        let aspect = w as f32 / h.max(1) as f32;
        let mut best: Option<(char, f32)> = None;
        for &(ch, ref tmpl, t_aspect) in &self.items {
            let dot: f32 = patch.iter().zip(tmpl.iter()).map(|(a, b)| a * b).sum();
            let aspect_penalty = (aspect - t_aspect).abs() * 0.28;
            let score = dot - aspect_penalty;
            if best.is_none_or(|(_, s)| score > s) {
                best = Some((ch, score));
            }
        }
        best
    }
}

pub fn worker(host: HWND) -> SyncSender<Request> {
    let owner = host as usize;
    let (tx, rx) = mpsc::sync_channel::<Request>(16);
    std::thread::spawn(move || {
        let templates = unsafe { Templates::build() };
        while let Ok(job) = rx.recv() {
            if PAUSED.load(Ordering::Relaxed) {
                continue;
            }
            unsafe {
                let hwnd = job.hwnd as HWND;
                let mut pid = 0;
                if GetWindowThreadProcessId(hwnd, &mut pid) == 0
                    || job.pid != pid
                    || IsHungAppWindow(hwnd) != 0
                    || !job.current()
                {
                    continue;
                }
                if let Some(badge) = sample(hwnd, job.kind, job.allow_full, &templates) {
                    if job.current() {
                        let event = if job.kind == Kind::Qq {
                            QQ_READY
                        } else {
                            READY
                        };
                        PostMessageW(owner as _, event, job.pane, badge.to_lparam());
                    }
                }
            }
        }
    });
    tx
}

// 查找微信 4.x 内部的实际渲染子窗口（MMUIRenderSubWindow / MMUIRenderSubWindowHW）及其相对主窗口客户区的偏移。
unsafe fn find_render_subwindow(w: HWND) -> Option<(HWND, i32, i32)> {
    unsafe extern "system" fn visit(child: HWND, data: LPARAM) -> i32 {
        let mut cls = [0u16; 64];
        let len = GetClassNameW(child, cls.as_mut_ptr(), cls.len() as i32);
        let name = String::from_utf16_lossy(&cls[..len as usize]);
        if !name.starts_with("MMUIRenderSubWindow") {
            return 1;
        }
        let mut r = RECT::default();
        if GetClientRect(child, &mut r) != 0 && r.right >= 100 && r.bottom >= 100 {
            *(data as *mut HWND) = child;
            return 0;
        }
        1
    }
    let mut sub: HWND = null_mut();
    EnumChildWindows(w, Some(visit), &mut sub as *mut HWND as _);
    if sub.is_null() {
        return None;
    }
    let (mut p_main, mut p_sub) = (POINT::default(), POINT::default());
    if ClientToScreen(w, &mut p_main) == 0 || ClientToScreen(sub, &mut p_sub) == 0 {
        return Some((sub, 0, 0));
    }
    Some((sub, p_sub.x - p_main.x, p_sub.y - p_main.y))
}

// 按客户区坐标裁剪并只读取左上角消息图标的角标区，不使用桌面 DC、不落盘。
unsafe fn sample(w: HWND, kind: Kind, allow_full: bool, templates: &Templates) -> Option<Badge> {
    let dpi = GetDpiForWindow(w).clamp(96, 480) as i32;
    let px = |n: i32| (n * dpi + 48) / 96;
    let (left, top, width, height) = match kind {
        Kind::WeChat => (px(20), px(56), px(76), px(124)),
        // QQ NT 96 DPI 的消息角标中心约 (42, 55)，位于微信采样范围上方。
        Kind::Qq => (px(20), px(40), px(64), px(74)),
    };
    let dc = CreateCompatibleDC(null_mut());
    if dc.is_null() {
        return None;
    }
    let capture = |target: HWND, flags: u32, ox: i32, oy: i32| -> Option<Badge> {
        let (tl, tt, tr, tb) = (left - ox, top - oy, width - ox, height - oy);
        if tl < 0 || tt < 0 || tr <= tl || tb <= tt {
            return None;
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: tr,
                biHeight: -tb,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut ptr = null_mut();
        let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut ptr, null_mut(), 0);
        if bmp.is_null() {
            return None;
        }
        let old = SelectObject(dc, bmp);
        let len = (tr * tb) as usize;
        std::slice::from_raw_parts_mut(ptr.cast::<u32>(), len).fill(0);
        let out =
            if IntersectClipRect(dc, tl, tt, tr, tb) > 1 && PrintWindow(target, dc, flags) != 0 {
                GdiFlush();
                let mut pixels = Vec::with_capacity(((tr - tl) * (tb - tt)) as usize);
                for y in tt..tb {
                    let row = ptr.cast::<u32>().add((y * tr + tl) as usize);
                    pixels.extend_from_slice(std::slice::from_raw_parts(row, (tr - tl) as usize));
                }
                detect(&pixels, (tr - tl) as usize, dpi as usize, templates)
            } else {
                None
            };
        SelectObject(dc, old);
        DeleteObject(bmp);
        out
    };
    // QQ 的 D3D 窗口仅在合成帧中绘制角标。读取前后都校验容器归属。
    let composed = || capture(w, PW_CLIENTONLY | PW_RENDERFULLCONTENT, 0, 0);
    let result = match kind {
        Kind::Qq if allow_full => composed(),
        Kind::Qq => capture(w, PW_CLIENTONLY, 0, 0),
        Kind::WeChat => find_render_subwindow(w)
            .and_then(|(sub, ox, oy)| capture(sub, PW_CLIENTONLY, ox, oy))
            .or_else(|| capture(w, PW_CLIENTONLY, 0, 0))
            .or_else(|| if allow_full { composed() } else { None }),
    };
    DeleteDC(dc);
    result
}

fn recognize_count(
    pixels: &[u32],
    stride: usize,
    bbox: (usize, usize, usize, usize),
    templates: &Templates,
) -> Option<u32> {
    let (x0, x1, y0, y1) = bbox;
    let bw = x1 - x0 + 1;
    let bh = y1 - y0 + 1;
    if bw < 7 || bh < 7 {
        return None;
    }
    // 去掉红圆外缘 1px，避免外侧亮背景混入数字统计。
    let ix0 = x0 + 1;
    let ix1 = x1 - 1;
    let iy0 = y0 + 1;
    let iy1 = y1 - 1;
    let iw = ix1 - ix0 + 1;
    let ih = iy1 - iy0 + 1;

    let mut mask = vec![0.0f32; iw * ih];
    let mut col_sum = vec![0.0f32; iw];
    let mut bright_px = 0usize;
    for y in 0..ih {
        for x in 0..iw {
            let [b, g, r, _] = pixels[(iy0 + y) * stride + (ix0 + x)].to_le_bytes();
            let v = g.min(b);
            if r > 170 && v >= 132 {
                let a = ((v as f32 - 115.0) / 140.0).clamp(0.0, 1.0);
                mask[y * iw + x] = a;
                col_sum[x] += a;
                bright_px += 1;
            }
        }
    }
    if bright_px < 4 {
        return None;
    }
    // 按列投影切分字符段
    let mut segs: Vec<(usize, usize)> = Vec::new();
    let mut start: Option<usize> = None;
    for (x, &sum) in col_sum.iter().enumerate() {
        if sum >= 0.35 {
            if start.is_none() {
                start = Some(x);
            }
        } else if let Some(s) = start.take() {
            segs.push((s, x - 1));
        }
    }
    if let Some(s) = start {
        segs.push((s, iw - 1));
    }
    if segs.is_empty() || segs.len() > 4 {
        return None;
    }
    let mut chars = String::new();
    for (sx0, sx1) in segs {
        let (mut ry0, mut ry1) = (ih, 0usize);
        for y in 0..ih {
            for x in sx0..=sx1 {
                if mask[y * iw + x] >= 0.15 {
                    ry0 = ry0.min(y);
                    ry1 = ry1.max(y);
                }
            }
        }
        if ry1 < ry0 {
            continue;
        }
        let cw = sx1 - sx0 + 1;
        let ch = ry1 - ry0 + 1;
        if ch < 3 {
            continue;
        }
        let mut patch = Vec::with_capacity(cw * ch);
        for y in ry0..=ry1 {
            for x in sx0..=sx1 {
                patch.push(mask[y * iw + x]);
            }
        }
        if let Some((c, score)) = templates.classify(&patch, cw, ch) {
            if score >= 0.35 {
                chars.push(c);
            }
        }
    }
    if chars.is_empty() {
        return None;
    }
    if chars.ends_with('+') {
        let prefix = chars.trim_end_matches('+');
        if let Ok(n) = prefix.parse::<u32>() {
            return Some(if n >= 99 { 100 } else { n.max(1) });
        }
        return Some(100);
    }
    chars
        .parse::<u32>()
        .ok()
        .filter(|&n| n > 0)
        .map(|n| n.min(100))
}

// 判定小块饱和红色并识别其中的数字角标。空白帧不能用作消息已读的依据。
fn detect(pixels: &[u32], width: usize, dpi: usize, templates: &Templates) -> Option<Badge> {
    let mut red = 0;
    let (mut x0, mut x1, mut y0, mut y1) = (width, 0, usize::MAX, 0);
    let mut contrast = false;
    for (i, &p) in pixels.iter().enumerate() {
        let [b, g, r, _] = p.to_le_bytes();
        contrast |= (pixels[0] & 0xffffff) != (p & 0xffffff);
        if r > 190 && g < 128 && b < 145 && r.saturating_sub(g) > 95 && g.abs_diff(b) < 65 {
            let (x, y) = (i % width, i / width);
            x0 = x0.min(x);
            x1 = x1.max(x);
            y0 = y0.min(y);
            y1 = y1.max(y);
            red += 1;
        }
    }
    if !contrast {
        return None;
    }
    if red == 0 {
        return Some(Badge::None);
    }
    let (dx, dy) = (x1 - x0 + 1, y1 - y0 + 1);
    let valid_shape = (4 * dpi..=40 * dpi).contains(&(dx * 96))
        && (4 * dpi..=24 * dpi).contains(&(dy * 96))
        && red * 100 >= dx * dy * 25
        && dx * 2 >= dy
        && dx <= dy * 4;
    if !valid_shape {
        return Some(Badge::None);
    }
    if let Some(n) = recognize_count(pixels, width, (x0, x1, y0, y1), templates) {
        Some(Badge::Count(n))
    } else {
        Some(Badge::Dot)
    }
}

#[test]
fn dot_empty_and_blank_frames() {
    let templates = unsafe { Templates::build() };
    let mut b = vec![0x202024; 56 * 68];
    assert_eq!(detect(&b, 56, 96, &templates), None);
    b[10] = 0xffffff;
    assert_eq!(detect(&b, 56, 96, &templates), Some(Badge::None));
    for y in 16..24 {
        b[y * 56 + 12..y * 56 + 20].fill(0xfa5151);
    }
    assert_eq!(detect(&b, 56, 96, &templates), Some(Badge::Dot));
    b[3700] = 0xfa5151;
    assert_eq!(detect(&b, 56, 96, &templates), Some(Badge::None));
}

#[test]
fn real_wechat_digit_one_and_multi_digits() {
    let templates = unsafe { Templates::build() };
    // 来自真实微信 4.x 侧栏 96 DPI 截图的 15×15 红色数字「1」角标点阵
    let art = [
        "      ...      ",
        "    ........   ",
        "  ...........  ",
        "  ............ ",
        " .....+#...... ",
        " ....###.......",
        ".....++#.......",
        "......+#.......",
        "......+#.......",
        " .....+#.......",
        " .....+#...... ",
        "  ....+#...... ",
        "  ...........  ",
        "   .........   ",
        "     .....     ",
    ];
    let (w, h) = (56usize, 68usize);
    let mut buf = vec![0x1f1f20u32; w * h];
    buf[0] = 0x2a2a2c;
    for (dy, row) in art.iter().enumerate() {
        for (dx, ch) in row.chars().enumerate() {
            let px = match ch {
                '.' => 0xfa5151,
                '+' => 0xfca8a8,
                '#' => 0xffffff,
                _ => continue,
            };
            buf[(20 + dy) * w + (14 + dx)] = px;
        }
    }
    assert_eq!(detect(&buf, w, 96, &templates), Some(Badge::Count(1)));
}
