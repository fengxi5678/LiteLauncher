use super::*;
use std::{cell::RefCell, collections::HashMap};
use windows_sys::Win32::UI::HiDpi::*;
pub const BLUR: u32 = WM_APP + 11;
pub const ICON_READY: u32 = WM_APP + 12;
#[derive(Default)]
pub struct Surface {
    pub anchor: POINT,
    pub index: usize,
    pub first: usize,
    pub busy: bool,
    pub enter: bool,
    loader: Option<mpsc::Sender<String>>,
    pub note: RefCell<String>,
    pub(super) dpi: i32,
    pub(super) layout_percent: i32,
    pub(super) w: i32,
    h: i32,
    pub(super) head: i32,
    pub(super) row: i32,
    pub(super) rows: usize,
    pub(super) cols: usize,
    pub(super) fonts: [HFONT; 5],
    font_heights: [i32; 3],
    font_favorites: bool,
    pub(super) icons: HashMap<String, usize>,
    pub last: Option<(i32, i32)>,
}
pub(super) unsafe fn font(size: i32, weight: i32, name: &str) -> HFONT {
    CreateFontW(
        -size,
        0,
        0,
        0,
        weight,
        0,
        0,
        0,
        DEFAULT_CHARSET as _,
        0,
        0,
        CLEARTYPE_QUALITY as _,
        0,
        wide(name).as_ptr(),
    )
}
pub(super) unsafe fn fill(dc: HDC, x: i32, y: i32, r: i32, b: i32, c: u32, radius: i32) {
    let brush = GetStockObject(DC_BRUSH);
    SetDCBrushColor(dc, c);
    let old = SelectObject(dc, brush);
    let pen = SelectObject(dc, GetStockObject(NULL_PEN));
    RoundRect(dc, x, y, r + 1, b + 1, radius, radius);
    SelectObject(dc, old);
    SelectObject(dc, pen);
}
pub(super) unsafe fn text(
    dc: HDC,
    f: HFONT,
    s: &str,
    x: i32,
    y: i32,
    r: i32,
    b: i32,
    c: u32,
    flags: u32,
) {
    let old = SelectObject(dc, f as _);
    SetTextColor(dc, c);
    DrawTextW(
        dc,
        wide(s).as_ptr(),
        -1,
        &mut RECT {
            left: x,
            top: y,
            right: r,
            bottom: b,
        },
        DT_NOPREFIX | DT_VCENTER | DT_SINGLELINE | flags,
    );
    SelectObject(dc, old);
}
pub unsafe extern "system" fn edit_proc(
    h: HWND,
    m: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    if m == WM_MOUSEWHEEL {
        return SendMessageW(GetParent(h), m, w, l);
    }
    if m == WM_LBUTTONDOWN || m == WM_RBUTTONDOWN {
        with(|a| a.fly.close());
    }
    let result = DefSubclassProc(h, m, w, l);
    if m == WM_PAINT && GetWindowTextLengthW(h) == 0 {
        with(|a| {
            let dc = GetDC(h);
            let mut r = RECT::default();
            GetClientRect(h, &mut r);
            HideCaret(h);
            SetBkMode(dc, TRANSPARENT as _);
            text(
                dc,
                a.ui.fonts[0],
                match a.mode {
                    Mode::Favorites => "",
                    Mode::Selection => {
                        if a.selection.review {
                            "已选项目 · Tab 返回动作"
                        } else {
                            "搜索动作，输入名称或拼音首字母"
                        }
                    }
                    Mode::Controls => "查找当前窗口中的控件",
                    _ => "搜索应用、文件或窗口",
                },
                a.ui.px(3),
                0,
                r.right,
                r.bottom,
                appearance::palette().placeholder,
                DT_END_ELLIPSIS,
            );
            ShowCaret(h);
            ReleaseDC(h, dc);
        });
    }
    result
}
impl Surface {
    pub(super) fn px(&self, n: i32) -> i32 {
        (n * self.dpi * self.layout_percent + 4800) / 9600
    }
}
impl App {
    pub fn active(&self) -> HWND {
        if self.mode == Mode::Favorites {
            self.panel
        } else {
            self.h
        }
    }
    pub unsafe fn redraw(&self) {
        InvalidateRect(self.active(), null(), 0);
    }
    pub unsafe fn fit(&mut self) {
        let fav = self.mode == Mode::Favorites;
        let top = self.active();
        let count = self.count();
        let empty = self.mode == Mode::Search && win::title(self.edit).trim().is_empty();
        let u = &mut self.ui;
        let mon = MonitorFromPoint(u.anchor, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as _,
            ..Default::default()
        };
        if GetMonitorInfoW(mon, &mut mi) == 0 {
            return;
        }
        let r = mi.rcWork;
        let (mut dx, mut dy) = (96, 96);
        GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        let dpi = dx.max(96) as i32;
        let theme = appearance::current();
        let layout = theme.layout_percent();
        let p = |n: i32| (n * dpi * layout + 4800) / 9600;
        let fp = |n: i32| (n * dpi * theme.scale_percent + 4800) / 9600;
        if dpi != u.dpi || u.last.is_none() || u.layout_percent != layout || u.font_favorites != fav
        {
            u.layout_percent = layout;
            u.dpi = dpi;
            u.font_favorites = fav;
            let old = u.fonts;
            let face = &theme.font_family;
            u.fonts = [
                font(
                    fp(if fav {
                        (theme.search_size * 16 + 10) / 21
                    } else {
                        theme.search_size
                    }),
                    theme.search_weight,
                    face,
                ),
                font(fp(theme.title_size), theme.title_weight, face),
                font(fp(theme.detail_size), theme.detail_weight, face),
                font(p(if fav { 18 } else { 23 }), 400, "Segoe MDL2 Assets"),
                font(p(15), 400, "Segoe MDL2 Assets"),
            ];
            let dc = GetDC(top);
            for k in 0..3 {
                let prior = SelectObject(dc, u.fonts[k] as _);
                let mut tm = TEXTMETRICW::default();
                let fallback = fp([theme.search_size, theme.title_size, theme.detail_size][k]);
                u.font_heights[k] = if GetTextMetricsW(dc, &mut tm) != 0 {
                    tm.tmHeight.max(fallback)
                } else {
                    fallback
                };
                SelectObject(dc, prior);
            }
            ReleaseDC(top, dc);
            for e in [self.search_edit, self.panel_edit] {
                SendMessageW(e, WM_SETFONT, u.fonts[0] as _, 0);
            }
            for f in old {
                if !f.is_null() {
                    DeleteObject(f as _);
                }
            }
        }
        let margin = p(10);
        let width = (r.right - r.left - 2 * margin).max(1);
        let height = (r.bottom - r.top - 2 * margin).max(1);
        u.cols = if fav { 4 } else { 1 };
        u.w = p(if fav {
            theme.favorites_width
        } else {
            theme.search_width
        })
        .min(width);
        let strip = if self.mode == Mode::Selection {
            p(48)
        } else {
            0
        };
        let edit_height = p(32).max(u.font_heights[0] + p(4));
        u.head = strip
            + if fav {
                p(5)
            } else {
                p(68).max(edit_height + p(24))
            };
        let title_height = u.font_heights[1].max(1);
        let detail_height = u.font_heights[2].max(1);
        u.row = if fav {
            p(88).max(p(61) + detail_height + p(9))
        } else {
            p(theme.row_height).max(title_height + detail_height + p(12))
        };
        let extra = p(if fav { 15 } else { 43 });
        let cap = ((height - u.head - extra) / u.row).clamp(1, if fav { 4 } else { theme.max_rows })
            as usize;
        u.rows = if empty {
            0
        } else {
            count.div_ceil(u.cols).clamp(1, cap)
        };
        u.h = if empty {
            u.head
        } else {
            u.head + extra + u.rows as i32 * u.row
        }
        .min(height);
        let x = if fav {
            u.anchor.x - p(26)
        } else {
            r.left + (r.right - r.left - u.w) / 2
        };
        let y = if fav {
            u.anchor.y - p(54)
        } else {
            r.top
                + ((r.bottom - r.top) * 23 / 100)
                    .min((height - u.head - extra - u.row * cap as i32).max(0))
        };
        let x = x.clamp(
            r.left + margin,
            (r.right - margin - u.w).max(r.left + margin),
        );
        let y = y.clamp(
            r.top + margin,
            (r.bottom - margin - u.h).max(r.top + margin),
        );
        let prev = win::rect(top);
        if prev.left != x || prev.top != y || prev.right - x != u.w || prev.bottom - y != u.h {
            SetWindowPos(top, HWND_TOPMOST, x, y, u.w, u.h, SWP_NOACTIVATE);
            let radius = p(if fav { 24 } else { 32 });
            let region = CreateRoundRectRgn(0, 0, u.w + 1, u.h + 1, radius, radius);
            if SetWindowRgn(top, region, 1) == 0 {
                DeleteObject(region as _);
            }
        }
        if !fav {
            let left = p(59);
            let eh = edit_height;
            MoveWindow(
                self.edit,
                left,
                (u.head + strip - eh) / 2,
                (u.w - left - p(65)).max(1),
                eh,
                1,
            );
        }
        let pt = win::cursor();
        u.last = Some((pt.x, pt.y));
        self.request_icons();
        if self.fly.open() {
            SetWindowPos(
                self.fly.hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
            );
        }
        self.redraw();
    }
    unsafe fn request_icons(&mut self) {
        // One worker for visible icons. Bound the cache and discard offscreen entries first.
        let u = &mut self.ui;
        let visible = &self.items
            [u.first.min(self.items.len())..(u.first + u.rows * u.cols).min(self.items.len())];
        if u.icons.len() >= 86 {
            u.icons.retain(|path, icon| {
                if visible.iter().any(|i| i.path == *path) {
                    return true;
                }
                if *icon != 0 {
                    DestroyIcon(*icon as HICON);
                }
                false
            });
        }
        for i in visible {
            if !matches!(i.kind, Kind::App | Kind::Window)
                || (i.path.as_bytes().get(1) != Some(&b':') && crate::steam::id(&i.path).is_none())
                || u.icons.contains_key(&i.path)
            {
                continue;
            }
            let tx = u.loader.get_or_insert_with(|| {
                let (tx, rx) = mpsc::channel::<String>();
                thread::spawn(move || {
                    use windows::Win32::System::Com::*;
                    let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                    while let Ok(path) = rx.recv() {
                        let icon = load_icon(&path).unwrap_or(null_mut());
                        box_post(ICON_READY, (path, icon as usize));
                    }
                    if init.is_ok() {
                        CoUninitialize();
                    }
                });
                tx
            });
            if tx.send(i.path.clone()).is_ok() {
                u.icons.insert(i.path.clone(), 0);
            }
        }
    }
    pub unsafe fn icon_ready(&mut self, path: String, icon: usize) {
        if let Some(slot) = self.ui.icons.get_mut(&path).filter(|v| **v == 0) {
            *slot = icon;
            self.fly.invalidate();
            self.redraw();
        } else if icon != 0 {
            DestroyIcon(icon as HICON);
        }
    }
    pub(super) unsafe fn select_row(&mut self, n: usize) {
        let count = self.count();
        let u = &mut self.ui;
        u.index = n.min(count.saturating_sub(1));
        let row = u.index / u.cols;
        u.first = (u.first / u.cols)
            .min(row)
            .max((row + 1).saturating_sub(u.rows))
            * u.cols;
        self.request_icons();
        self.redraw();
    }
    pub unsafe fn navigate(&mut self, key: u16) {
        if self.items.is_empty() {
            return;
        }
        let step = if key == VK_PRIOR || key == VK_NEXT {
            self.ui.rows * self.ui.cols
        } else if matches!(key, VK_UP | VK_DOWN) {
            self.ui.cols
        } else {
            1
        };
        let next = if matches!(key, VK_UP | VK_PRIOR | VK_LEFT) {
            self.ui.index.saturating_sub(step)
        } else {
            self.ui.index + step
        };
        self.select_row(next);
    }
    pub unsafe fn pointer(&mut self, m: u32, w: usize, l: isize) {
        if self.fly.open() {
            match m {
                WM_MOUSEMOVE => return,
                WM_MOUSEWHEEL => {
                    self.action_key(if (w >> 16) as i16 > 0 { VK_UP } else { VK_DOWN }, false);
                    return;
                }
                WM_LBUTTONUP => {
                    self.fly.close();
                    return;
                }
                _ => self.fly.close(),
            }
        }
        if self.dial.rename && m == WM_MOUSEWHEEL {
            return;
        }
        if m == WM_MOUSEWHEEL {
            self.navigate(if (w >> 16) as i16 > 0 { VK_UP } else { VK_DOWN });
            return;
        }
        if self.mode == Mode::Favorites {
            self.dial_pointer(m, l);
            return;
        }
        if m == WM_LBUTTONDOWN {
            return;
        }
        let (x, y) = (l as i16 as i32, (l >> 16) as i16 as i32);
        let u = &mut self.ui;
        let pt = win::cursor();
        if m == WM_MOUSEMOVE && u.last == Some((pt.x, pt.y)) {
            return;
        }
        u.last = Some((pt.x, pt.y));
        let click = m == WM_LBUTTONUP;
        let context = m == WM_RBUTTONUP;
        if y < u.head {
            if click {
                if self.mode == Mode::Selection {
                    if y < u.px(48) {
                        self.review()
                    } else {
                        SetFocus(self.edit);
                    }
                } else if x > u.w - u.px(54) {
                    self.command(BTN_FAV)
                } else {
                    SetFocus(self.edit);
                }
            }
            return;
        }
        if u.busy {
            return;
        }
        let offset = (y - u.head - u.px(5)).div_euclid(u.row);
        if offset >= 0 && (offset as usize) < u.rows {
            let i = u.first + offset as usize;
            if i >= self.items.len() {
                return;
            }
            let more = x > u.w - u.px(44);
            if i != u.index {
                self.select_row(i);
            }
            if self.mode != Mode::Selection && (context || click && more) {
                post(ACTIONS, 0, 0);
            } else if click {
                self.run();
            }
        } else if click
            && self.mode != Mode::Favorites
            && y >= u.h - u.px(33)
            && x > u.w - u.px(132)
            && self
                .items
                .get(u.index)
                .is_some_and(|i| matches!(i.kind, Kind::App | Kind::Window))
        {
            self.pin();
        }
    }

    pub unsafe fn paint(&self, target: HDC) {
        let u = &self.ui;
        let theme = appearance::current();
        let c = appearance::palette();
        if u.w <= 0 {
            return;
        }
        let dc = CreateCompatibleDC(target);
        let bmp = CreateCompatibleBitmap(target, u.w, u.h);
        let prev = SelectObject(dc, bmp as _);
        let p = |n| u.px(n);
        let fav = self.mode == Mode::Favorites;
        let [_, title, small, icon, glyph] = u.fonts;
        let (w, h, head) = (u.w, u.h, u.head);
        SetBkMode(dc, TRANSPARENT as _);
        fill(dc, 0, 0, w, h, c.bg, 0);
        let radius = p(if fav { 24 } else { 32 });
        fill(dc, 0, 0, w, h, c.border, radius);
        fill(dc, 1, 1, w - 1, h - 1, c.bg, radius - 2);
        let selection = self.mode == Mode::Selection;
        if selection {
            let review = self.selection.review;
            fill(dc, p(12), p(10), w - p(12), p(48), c.surface, p(16));
            text(
                dc,
                glyph,
                "\u{e8b6}",
                p(13),
                p(10),
                p(52),
                p(48),
                c.accent,
                DT_CENTER,
            );
            text(
                dc,
                small,
                &format!("已选 {} 项", self.selection.files.len()),
                p(51),
                p(10),
                p(133),
                p(48),
                c.accent,
                DT_END_ELLIPSIS,
            );
            text(
                dc,
                title,
                &self.selection.summary,
                p(132),
                p(10),
                w - p(110),
                p(48),
                c.ink,
                DT_END_ELLIPSIS,
            );
            text(
                dc,
                small,
                if review {
                    "返回动作  ↑"
                } else {
                    "查看全部  ↓"
                },
                w - p(108),
                p(10),
                w - p(26),
                p(48),
                c.accent,
                DT_RIGHT,
            );
            text(
                dc,
                icon,
                if review { "\u{e8a5}" } else { "\u{e721}" },
                p(3),
                p(48),
                p(59),
                head,
                c.accent,
                DT_CENTER,
            );
            text(
                dc,
                small,
                "Esc",
                w - p(55),
                p(48),
                w - p(16),
                head,
                c.muted,
                DT_CENTER,
            );
        } else if !fav {
            text(
                dc,
                icon,
                "\u{e721}",
                p(3),
                0,
                p(59),
                head,
                c.accent,
                DT_CENTER,
            );
            fill(
                dc,
                w - p(49),
                (head - p(30)) / 2,
                w - p(15),
                (head + p(30)) / 2,
                c.surface,
                p(12),
            );
            text(
                dc,
                glyph,
                "\u{e734}",
                w - p(49),
                0,
                w - p(15),
                head,
                c.muted,
                DT_CENTER,
            );
        }
        if u.rows > 0 {
            if !fav {
                fill(dc, p(14), head - 1, w - p(14), head, c.line, 0);
            }
            let note = u.note.borrow();
            if !fav && self.items.is_empty() {
                let label = if u.busy {
                    "搜索中…"
                } else if note.starts_with("正在")
                    || note.contains("失败")
                    || note.contains("超时")
                    || note.contains("未运行")
                {
                    &note
                } else {
                    "没有匹配结果"
                };
                text(
                    dc,
                    small,
                    label,
                    p(16),
                    head,
                    w - p(16),
                    head + u.row,
                    c.muted,
                    DT_CENTER | DT_END_ELLIPSIS,
                );
            }
            for (i, item) in self
                .items
                .iter()
                .enumerate()
                .skip(u.first)
                .take(u.rows * u.cols)
            {
                let y = head + p(5) + ((i - u.first) / u.cols) as i32 * u.row;
                let b = y + u.row;
                let sel = i == u.index && !u.busy;
                let ic = u.icons.get(&item.path).filter(|ic| **ic != 0);
                if fav {
                    let cell = (w - p(20)) / 4;
                    let x = p(10) + (i % 4) as i32 * cell;
                    if sel {
                        fill(
                            dc,
                            x + p(2),
                            y + p(2),
                            x + cell - p(2),
                            b - p(2),
                            c.selected,
                            p(24),
                        );
                    }
                    if i < 9 {
                        text(
                            dc,
                            small,
                            &(i + 1).to_string(),
                            x + p(5),
                            y + p(3),
                            x + p(24),
                            y + p(28),
                            if sel { c.accent } else { c.placeholder },
                            DT_CENTER,
                        );
                    }
                    if self.dial.moving && self.dial.drag.is_some_and(|v| v.0 == i) {
                        fill(
                            dc,
                            x + p(18),
                            b - p(6),
                            x + cell - p(18),
                            b - p(4),
                            c.accent,
                            p(2),
                        );
                    }
                    let cx = x + cell / 2;
                    let size = p(32);
                    if let Some(ic) = ic {
                        DrawIconEx(
                            dc,
                            cx - size / 2,
                            y + p(15),
                            *ic as HICON,
                            size,
                            size,
                            0,
                            null_mut(),
                            DI_NORMAL,
                        );
                    } else {
                        text(
                            dc,
                            icon,
                            "\u{e71d}",
                            x,
                            y,
                            x + cell,
                            y + p(60),
                            c.accent,
                            DT_CENTER,
                        );
                    }
                    text(
                        dc,
                        small,
                        &item.name,
                        x + p(4),
                        y + p(52),
                        x + cell - p(4),
                        b - p(9),
                        if sel { c.accent } else { c.ink },
                        DT_CENTER | DT_END_ELLIPSIS,
                    );
                    if sel {
                        text(
                            dc,
                            glyph,
                            "\u{e712}",
                            x + cell - p(25),
                            y + p(4),
                            x + cell - p(3),
                            y + p(28),
                            c.accent,
                            DT_CENTER,
                        );
                    }
                    continue;
                }
                if sel {
                    fill(dc, p(7), y, w - p(7), b, c.selected, p(16));
                } else if theme.zebra && i % 2 == 1 {
                    fill(dc, p(7), y, w - p(7), b, c.alternate, p(10));
                }
                let (symbol, kind) = match item.kind {
                    Kind::App => ("\u{e71d}", "应用"),
                    Kind::Window => ("\u{e737}", "窗口"),
                    Kind::Folder => ("\u{e8b7}", "文件夹"),
                    Kind::File => ("\u{e8a5}", "文件"),
                    Kind::Control => ("\u{e8fd}", "控件"),
                };
                let (symbol, kind) = if selection && !self.selection.review {
                    if item.path.is_empty() {
                        ("\u{e8c8}", "系统")
                    } else {
                        (symbol, "应用")
                    }
                } else {
                    (symbol, kind)
                };
                let size = p(28);
                if let Some(ic) = ic {
                    DrawIconEx(
                        dc,
                        p(20),
                        (y + b - size) / 2,
                        *ic as HICON,
                        size,
                        size,
                        0,
                        null_mut(),
                        DI_NORMAL,
                    );
                } else {
                    text(dc, icon, symbol, 0, y, p(68), b, c.accent, DT_CENTER);
                }
                // Measure the actual GDI line metrics, center both lines as a block,
                // and reserve space between them rather than overlapping fixed boxes.
                let title_h = u.font_heights[1].max(1);
                let detail_h = u.font_heights[2].max(1);
                let line_gap = p(2);
                let text_offset = (u.row - title_h - detail_h - line_gap).max(0) / 2;
                let title_y = y + text_offset;
                let detail_y = title_y + title_h + line_gap;
                text(
                    dc,
                    title,
                    &item.name,
                    p(61),
                    title_y,
                    w - p(102),
                    title_y + title_h,
                    if u.busy { c.muted } else { c.ink },
                    DT_END_ELLIPSIS,
                );
                text(
                    dc,
                    small,
                    &item.detail,
                    p(61),
                    detail_y,
                    w - p(102),
                    detail_y + detail_h,
                    c.muted,
                    DT_PATH_ELLIPSIS | DT_END_ELLIPSIS,
                );
                text(
                    dc,
                    small,
                    kind,
                    w - p(99),
                    y,
                    w - p(50),
                    b,
                    if sel { c.accent } else { c.muted },
                    DT_RIGHT,
                );
                if system_folders::is_system(item) {
                    let cy = (y + b) / 2;
                    fill(
                        dc,
                        w - p(48),
                        cy - p(3),
                        w - p(42),
                        cy + p(3),
                        c.accent,
                        p(7),
                    );
                }
                if sel {
                    text(
                        dc,
                        glyph,
                        if selection { "\u{e751}" } else { "\u{e76c}" },
                        w - p(43),
                        y,
                        w - p(10),
                        b,
                        c.accent,
                        DT_CENTER,
                    );
                }
            }
            if fav && (u.first..u.first + u.cols * u.rows).contains(&self.items.len()) {
                let n = self.items.len() - u.first;
                let cell = (w - p(20)) / 4;
                let x = p(10) + (n % 4) as i32 * cell;
                let y = head + p(5) + (n / 4) as i32 * u.row;
                let cx = x + cell / 2;
                let sel = u.index == self.items.len();
                if sel {
                    fill(
                        dc,
                        x + p(2),
                        y + p(2),
                        x + cell - p(2),
                        y + u.row - p(2),
                        c.selected,
                        p(24),
                    );
                }
                fill(
                    dc,
                    cx - p(16),
                    y + p(15),
                    cx + p(16),
                    y + p(47),
                    if sel { c.bg } else { c.surface },
                    p(18),
                );
                text(
                    dc,
                    glyph,
                    "\u{e710}",
                    x,
                    y + p(15),
                    x + cell,
                    y + p(47),
                    c.accent,
                    DT_CENTER,
                );
                text(
                    dc,
                    small,
                    "添加",
                    x,
                    y + p(52),
                    x + cell,
                    y + u.row - p(9),
                    if sel { c.accent } else { c.muted },
                    DT_CENTER,
                );
            }
            let total = self.count().div_ceil(u.cols);
            if total > u.rows {
                let track = u.row * u.rows as i32;
                let len = (track * u.rows as i32 / total as i32).max(p(14));
                let y = head
                    + p(5)
                    + (track - len) * (u.first / u.cols) as i32 / (total - u.rows) as i32;
                fill(dc, w - p(5), y, w - p(2), y + len, c.scroll, p(3));
            }
            if !fav {
                let y = h - p(33);
                fill(dc, p(14), y, w - p(14), y + 1, c.line, 0);
                let hint = format!(
                    "{} 项    ·    ↑ ↓ 选择     Enter 打开     → 操作",
                    self.items.len()
                );
                let hint = if selection {
                    if self.selection.review {
                        "↑ ↓ 浏览     Tab 返回动作".to_string()
                    } else {
                        format!(
                            "{} 个动作    ·    ↑ ↓ 选择     Enter 执行     Tab 查看已选",
                            self.items.len()
                        )
                    }
                } else {
                    hint
                };
                let status = if u.busy {
                    "搜索中…"
                } else if note.contains("保存")
                    || note.contains("失败")
                    || note.contains("超时")
                    || note.contains("未运行")
                {
                    &note
                } else {
                    &hint
                };
                text(
                    dc,
                    small,
                    status,
                    p(21),
                    y,
                    w - p(145),
                    h,
                    c.muted,
                    DT_END_ELLIPSIS,
                );
                if let Some(i) = self.items.get(u.index).filter(|i| {
                    !selection && matches!(i.kind, Kind::App | Kind::Window) && !i.path.is_empty()
                }) {
                    let saved = self
                        .cfg
                        .favorites
                        .iter()
                        .any(|f| f.path.eq_ignore_ascii_case(&i.path));
                    text(
                        dc,
                        small,
                        if saved {
                            "移除收藏   Ctrl+D"
                        } else {
                            "加入收藏   Ctrl+D"
                        },
                        w - p(142),
                        y,
                        w - p(22),
                        h,
                        c.accent,
                        DT_RIGHT,
                    );
                }
            }
        }
        BitBlt(target, 0, 0, w, h, dc, 0, 0, SRCCOPY);
        SelectObject(dc, prev);
        DeleteObject(bmp as _);
        DeleteDC(dc);
    }
}

// Read only the shortcut metadata. Never resolve a missing target or launch its handler.
unsafe fn load_icon(path: &str) -> Option<HICON> {
    use windows::{
        core::{Interface, PCWSTR},
        Win32::{
            System::Com::*,
            UI::Shell::{IShellLinkW, ShellLink},
        },
    };
    let mut index = 0;
    let source = if let Some(icon) = crate::steam::icon(path) {
        wide(&icon.to_string_lossy())
    } else if path.to_ascii_lowercase().ends_with(".lnk") {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let file: IPersistFile = link.cast().ok()?;
        file.Load(PCWSTR(wide(path).as_ptr()), STGM_READ).ok()?;
        let mut buf = [0u16; 1024];
        if link.GetIconLocation(&mut buf, &mut index).is_err() || buf[0] == 0 {
            index = 0;
            link.GetPath(&mut buf, null_mut(), 4).ok()?;
        }
        buf.to_vec()
    } else {
        wide(path)
    };
    if source.get(1) != Some(&(b':' as u16)) {
        return None;
    }
    let mut icon = null_mut();
    let n = PrivateExtractIconsW(source.as_ptr(), index, 32, 32, &mut icon, null_mut(), 1, 0);
    (n == 1 && !icon.is_null()).then_some(icon)
}
