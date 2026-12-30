use super::*;
pub const READY: u32 = WM_APP + 15;
#[derive(Default)]
pub struct Destination {
    pub seq: u64,
    pub path: Option<String>,
    pub ready: bool,
    pub recalled: bool,
    width: i32,
    dpi: i32,
}
fn label(path: &str) -> String {
    let name = Path::new(path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(path);
    format!("跳转至  {name}")
}
// The v1 state API has no window after the last one closes. Read Arke's
// saved session on demand, without keeping a separate history or watching files.
fn saved_location(v: &serde_json::Value) -> Option<&str> {
    fn active<'a>(
        v: &'a serde_json::Value,
        list: &str,
        key: &str,
    ) -> Option<&'a serde_json::Value> {
        let index = match v.get(key) {
            Some(i) => usize::try_from(i.as_u64()?).ok()?,
            None => 0,
        };
        v.get(list)?.as_array()?.get(index)
    }
    let last = v
        .get("session_windows")
        .and_then(|a| a.get(0))
        .and_then(|w| {
            let tab = active(w, "tabs", "active")?;
            active(tab, "panes", "active_pane")?.as_str()
        });
    let path = last
        .filter(|s| Path::new(s).is_absolute())
        .or_else(|| v.get("recent")?.get(0)?.as_str())?;
    Path::new(path).is_absolute().then_some(path)
}
fn last_folder() -> Option<String> {
    let file = std::path::PathBuf::from(std::env::var_os("APPDATA")?).join(r"Arke\session.json");
    let state: serde_json::Value = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
    let path = saved_location(&state)?;
    if !Path::new(path).is_dir() {
        return None;
    }
    Some(path.to_owned())
}
#[test]
fn recalled_tab_and_pane() {
    use serde_json::json;
    let state = json!({"session_windows":[{"active":1,"tabs":[{"panes":["C:\\a"]},{"panes":["D:\\b","H:\\照片"],"active_pane":1}]},{"tabs":[{"panes":["C:\\other"]}]}],"recent":["D:\\recent"]});
    assert_eq!(saved_location(&state), Some(r"H:\照片"));
    assert_eq!(
        saved_location(&json!({"session_windows":[],"recent":["D:\\recent"]})),
        Some(r"D:\recent")
    );
    assert!(saved_location(&json!({"session_windows":[{"tabs":[{"panes":["home"]}]}]})).is_none());
    assert!(saved_location(&json!({"session_windows":[{"active":50,"tabs":[]}]})).is_none());
    assert!(saved_location(&json!({"recent":["..\\relative"]})).is_none());
}
fn placement(r: RECT, work: RECT, w: i32, ht: i32) -> (i32, i32) {
    let x = (r.left + (r.right - r.left - w) / 2).clamp(work.left, (work.right - w).max(work.left));
    // Keep the button at the bottom even if the dialog touches the work area boundary.
    let y = if r.bottom + ht <= work.bottom {
        r.bottom
    } else {
        r.bottom.min(work.bottom) - ht
    };
    (x, y.max(work.top))
}
#[test]
fn positions() {
    let work = RECT {
        left: -1600,
        right: 0,
        top: 0,
        bottom: 900,
    };
    let mut r = RECT {
        left: -1400,
        right: -200,
        top: 50,
        bottom: 650,
    };
    assert_eq!(placement(r, work, 220, 36), (-910, 650));
    r.bottom = 900;
    assert_eq!(placement(r, work, 220, 36), (-910, 864));
    assert_eq!(label(r"H:\photos\相册\"), "跳转至  相册");
    assert_eq!(label(r"H:\"), "跳转至  H:\\");
}
impl App {
    pub unsafe fn invalidate_jump_appearance(&mut self) {
        self.dest.dpi = 0;
        self.place_button();
    }
    pub unsafe fn reset_destination(&mut self) {
        self.dest.seq = self.dest.seq.wrapping_add(1);
        self.dest.ready = false;
        self.dest.recalled = false;
        self.dest.path = None;
        self.dest.dpi = 0;
        ShowWindow(self.overlay, SW_HIDE);
    }
    pub unsafe fn request_destination(&mut self) {
        self.reset_destination();
        let seq = self.dest.seq;
        thread::spawn(move || {
            let live = win::arke_folders()
                .into_iter()
                .find(|p| Path::new(p).is_absolute());
            let recalled = live.is_none();
            let path = live.or_else(last_folder);
            box_post(READY, (seq, path, recalled));
        });
    }
    pub unsafe fn place_button(&mut self) {
        if !self.cfg.dialog_button || !self.dest.ready || GetForegroundWindow() != self.dialog {
            return;
        }
        let monitor = MonitorFromWindow(self.dialog, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as _,
            ..Default::default()
        };
        if GetMonitorInfoW(monitor, &mut mi) == 0 {
            return;
        }
        use windows_sys::Win32::UI::HiDpi::*;
        let (mut dx, mut dy) = (96, 96);
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        let dpi = dx.max(96) as i32;
        let px = |n: i32| (n * dpi + 48) / 96;
        let r = win::rect(self.dialog);
        if self.dest.dpi != dpi {
            self.dest.dpi = dpi;
            let name = self
                .dest
                .path
                .as_deref()
                .map(|p| {
                    if self.dest.recalled {
                        format!(
                            "上次目录  {}",
                            Path::new(p)
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or(p)
                        )
                    } else {
                        label(p)
                    }
                })
                .unwrap_or_else(|| "Arke 暂无打开目录".into());
            let s = wide(&name);
            SetWindowTextW(self.overlay, s.as_ptr());
            let dc = GetDC(self.overlay);
            let face = font(
                px(appearance::current().title_size.min(20)),
                appearance::current().title_weight,
                &appearance::current().font_family,
            );
            let old = SelectObject(dc, face as _);
            let mut size = SIZE::default();
            GetTextExtentPoint32W(dc, s.as_ptr(), (s.len() - 1) as _, &mut size);
            SelectObject(dc, old);
            DeleteObject(face as _);
            ReleaseDC(self.overlay, dc);
            self.dest.width = (size.cx + px(60)).clamp(px(146), px(520)) + px(152);
            InvalidateRect(self.overlay, null(), 0);
        }
        let w = self
            .dest
            .width
            .min((r.right - r.left - px(12)).max(1))
            .min(mi.rcWork.right - mi.rcWork.left);
        let ht = px(36);
        let (x, y) = placement(r, mi.rcWork, w, ht);
        let prev = win::rect(self.overlay);
        if IsWindowVisible(self.overlay) == 0
            || prev.left != x
            || prev.top != y
            || prev.right != x + w
            || prev.bottom != y + ht
        {
            SetWindowPos(
                self.overlay,
                HWND_TOPMOST,
                x,
                y,
                w,
                ht,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
    }
    pub unsafe fn jump(&mut self) {
        let h = self.dialog;
        if h.is_null() || GetForegroundWindow() != h || !self.dest.ready {
            return;
        }
        let Some(path) = self.dest.path.clone() else {
            self.request_destination();
            return;
        };
        self.jump_to(h, path);
    }
    pub unsafe fn jump_to(&mut self, h: HWND, path: String) {
        if h.is_null() || GetForegroundWindow() != h {
            return;
        }
        // Navigate to the displayed snapshot, never an independently re-queried folder.
        if win::own(h) {
            if self.dial.picking
                && GetWindow(h, GW_OWNER) == self.panel
                && dial::set_folder(&path).is_err()
            {
                self.notice("无法打开该目录，请检查路径");
            }
        } else {
            let handle = h as usize;
            thread::spawn(move || {
                if let Err(e) = win::jump_dialog(handle as HWND, &path) {
                    box_post(NOTICE, e)
                }
            });
        }
    }
}
fn split(w: i32, ht: i32) -> i32 {
    (w - (152 * ht + 18) / 36).max(w / 2)
}
pub unsafe fn search_hit(h: HWND, x: i32) -> bool {
    let mut r = RECT::default();
    GetClientRect(h, &mut r);
    x >= split(r.right, r.bottom)
}
pub unsafe fn paint(h: HWND) {
    let mut ps = PAINTSTRUCT::default();
    let target = BeginPaint(h, &mut ps);
    let mut r = RECT::default();
    GetClientRect(h, &mut r);
    let (w, ht) = (r.right, r.bottom);
    let p = |n: i32| (n * ht + 18) / 36;
    let dc = CreateCompatibleDC(target);
    let bmp = CreateCompatibleBitmap(target, w, ht);
    let prev = SelectObject(dc, bmp as _);
    let theme = appearance::current();
    let c = appearance::palette();
    let face = font(
        p(theme.title_size.min(20)),
        theme.title_weight,
        &theme.font_family,
    );

    SetBkMode(dc, TRANSPARENT as _);
    fill(dc, 0, 0, w, ht, c.bg, 0);
    fill(dc, 0, 0, w, ht, c.border, ht / 2);
    fill(dc, 1, 1, w - 1, ht - 1, c.bg, ht / 2 - 2);
    fill(dc, p(14), p(11), p(22), p(18), c.accent, p(4));
    fill(dc, p(14), p(13), p(31), p(25), c.accent, p(4));
    fill(dc, p(14), p(15), p(31), p(25), c.accent, p(4));
    text(
        dc,
        face,
        &win::title(h),
        p(41),
        0,
        split(w, ht) - p(7),
        ht,
        c.ink,
        DT_CENTER | DT_END_ELLIPSIS,
    );
    let sx = split(w, ht);
    fill(dc, sx, p(8), sx + p(1), ht - p(8), c.line, 0);
    let glyph = font(p(14), 400, "Segoe MDL2 Assets");
    text(
        dc,
        glyph,
        "\u{e721}",
        sx + p(5),
        0,
        sx + p(29),
        ht,
        c.accent,
        DT_CENTER,
    );
    text(
        dc,
        face,
        "搜索文件夹",
        sx + p(29),
        0,
        w - p(9),
        ht,
        c.ink,
        DT_END_ELLIPSIS,
    );
    DeleteObject(glyph as _);
    BitBlt(target, 0, 0, w, ht, dc, 0, 0, SRCCOPY);
    SelectObject(dc, prev);
    DeleteObject(bmp as _);
    DeleteDC(dc);
    DeleteObject(face as _);

    EndPaint(h, &ps);
}
