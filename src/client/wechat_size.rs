use super::*;

// 只处理与客户区同原点、覆盖整个客户区却仍保留旧大尺寸的软件渲染窗。
// 不把 DPI 舍入误差、局部渲染窗或超出 WM_SIZE 表示范围的尺寸当成异常。
fn size_hint(client: RECT, render: RECT) -> Option<isize> {
    let width = client.right - client.left;
    let height = client.bottom - client.top;
    if !(1..=65535).contains(&width)
        || !(1..=65535).contains(&height)
        || render.left != client.left
        || render.top != client.top
        || render.right < client.right
        || render.bottom < client.bottom
        || (render.right - client.right <= 2 && render.bottom - client.bottom <= 2)
    {
        return None;
    }
    Some(pack_screen_point(width, height))
}

impl Client {
    pub(crate) unsafe fn check_wechat_size(&self, host: HWND) {
        let Some(e) = &self.embedded else { return };
        if self.kind != Kind::WeChat
            || self.parked()
            || !is_active_embedded(host, e.pane, self.hwnd, self.pid)
            || IsWindowVisible(self.hwnd) == 0
            || IsIconic(self.hwnd) != 0
            || IsZoomed(self.hwnd) != 0
        {
            return;
        }
        let Some(cr) = client_screen_rect(self.hwnd) else {
            return;
        };
        let mut pane = RECT::default();
        // SWP_ASYNCWINDOWPOS 可能尚未生效，不能把旧尺寸补发给微信。
        if GetWindowRect(e.pane, &mut pane) == 0 || EqualRect(&cr, &pane) == 0 {
            return;
        }
        let sub = FindWindowExW(self.hwnd, null_mut(), w!("MMUIRenderSubWindow"), null());
        let mut pid = 0;
        let mut render = RECT::default();
        if sub.is_null()
            || GetWindowThreadProcessId(sub, &mut pid) == 0
            || pid != self.pid
            || IsWindowVisible(sub) == 0
            || !FindWindowExW(self.hwnd, null_mut(), w!("MMUIRenderSubWindowHW"), null()).is_null()
            || GetWindowRect(sub, &mut render) == 0
        {
            return;
        }
        let Some(lp) = size_hint(cr, render) else {
            e.last_size_hint.set(None);
            return;
        };
        // 微信自行布局；不修改其内部 HWND。若忽略通知，同一子窗和目标尺寸不重复投递。
        if e.last_size_hint.get() != Some((sub, lp))
            && PostMessageW(self.hwnd, WM_SIZE, SIZE_RESTORED as usize, lp) != 0
        {
            e.last_size_hint.set(Some((sub, lp)));
        }
    }
}

#[test]
fn only_hint_oversized_full_surface_with_valid_client_dimensions() {
    let cr = RECT {
        left: -1800,
        top: 199,
        right: -192,
        bottom: 1354,
    };
    let stale = RECT {
        right: 437,
        bottom: 1728,
        ..cr
    };
    assert_eq!(size_hint(cr, stale), Some((1155 << 16) | 1608));
    for ignored in [
        cr,
        RECT { bottom: 1356, ..cr },
        RECT {
            left: -1799,
            ..stale
        },
        RECT {
            bottom: 1353,
            ..stale
        },
    ] {
        assert_eq!(size_hint(cr, ignored), None);
    }
    for height in [0, 65536] {
        let invalid = RECT {
            bottom: cr.top + height,
            ..cr
        };
        assert_eq!(
            size_hint(
                invalid,
                RECT {
                    bottom: invalid.bottom,
                    ..stale
                }
            ),
            None
        );
    }
}
