use super::*;

// Only the mock client may resize its own renderer. Mode 1 ignores the
// notification to exercise deduplication; mode 2 applies a valid size.
pub(super) unsafe fn on_size(w: HWND, wp: usize, lp: isize) {
    let count = GetPropW(w, w!("MOW_SIZE_COUNT")) as usize;
    SetPropW(w, w!("MOW_SIZE_COUNT"), (count + 1) as HANDLE);
    let mut cr = RECT::default();
    if GetClientRect(w, &mut cr) != 0
        && wp == SIZE_RESTORED as usize
        && (lp & 0xffff) as i32 == cr.right
        && ((lp >> 16) & 0xffff) as i32 == cr.bottom
        && GetPropW(w, w!("MOW_SIZE_TEST")) as usize == 2
    {
        SetWindowPos(
            GetPropW(w, w!("MOW_SUB")),
            null_mut(),
            0,
            0,
            cr.right,
            cr.bottom,
            SWP_NOACTIVATE | SWP_NOZORDER,
        );
    }
}

#[test]
fn oversized_wechat_renderer_gets_one_relayout_request() {
    test_desktop("wx-size", |exe, mock, label| unsafe {
        let client = spawn(mock, "--exact mock_window", label);
        let wx = find(&client, w!("Qt51514QWindowIcon"));
        let app = spawn(exe, "", label);
        let host = find(&app, w!("FocusWindow.Host"));
        let mut cr = RECT::default();
        wait_for("WeChat client area fitted", || {
            if !in_host(host, wx) || GetClientRect(wx, &mut cr) == 0 {
                return false;
            }
            let pane = rect(GetParent(wx));
            cr.right == pane.right - pane.left && cr.bottom == pane.bottom - pane.top
        });
        let count = || GetPropW(wx, w!("MOW_SIZE_COUNT")) as usize;
        let refit = || {
            // Exercise the real 120 ms fit timer without resizing the main window.
            send(host, WM_EXITSIZEMOVE, 0, 0);
            thread::sleep(Duration::from_millis(300));
        };
        let resize = |sub, extra| {
            assert_ne!(
                SetWindowPos(
                    sub,
                    null_mut(),
                    0,
                    0,
                    cr.right + extra,
                    cr.bottom + extra,
                    SWP_NOACTIVATE | SWP_NOZORDER,
                ),
                0
            );
        };
        SetPropW(wx, w!("MOW_SIZE_TEST"), 1 as HANDLE);
        assert_eq!(send(wx, MOCK_SUB_RENDER, 3, 0), 0);
        resize(GetPropW(wx, w!("MOW_SUB")), 300);
        refit();
        assert_eq!(count(), 0, "leave hardware surfaces alone");
        assert_eq!(send(wx, MOCK_SUB_RENDER, 1, 0), 0);
        let sub = GetPropW(wx, w!("MOW_SUB"));
        refit();
        assert_eq!(count(), 0, "already aligned");
        resize(sub, 300);
        refit();
        wait_for("request one relayout on stale software surface", || {
            count() > 0
        });
        refit();
        assert_eq!(count(), 1, "do not keep posting if the client ignores it");
        assert_eq!(rect(sub).right - rect(sub).left, cr.right + 300);

        resize(sub, 0);
        refit();
        SetPropW(wx, w!("MOW_SIZE_TEST"), 2 as HANDLE);
        resize(sub, 300);
        refit();
        wait_for("client relaid out its own renderer", || {
            let r = rect(sub);
            r.right - r.left == cr.right && r.bottom - r.top == cr.bottom
        });
        assert_eq!(count(), 2);
        send(host, WM_COMMAND, 202, 0);
        assert_eq!(WaitForSingleObject(app.0.hProcess, 4000), WAIT_OBJECT_0);
        drop(client);
        let _ = fs::remove_file(exe.with_extension("json"));
    });
}
