use super::*;
use windows_sys::Win32::UI::HiDpi::*;
pub const OPEN: u32 = WM_APP + 21;
pub const FOUND: u32 = WM_APP + 22;
pub const SELECT: u32 = WM_APP + 23;
const CLASS_NAME: &str = "LiteLauncher.FolderSearch";
const SEARCH_ID: usize = 680;
const WIDTH: i32 = 560;
const ROW: i32 = 51;
const HEAD: i32 = 100;
const FOOT: i32 = 37;
const MAX_ROWS: usize = 6;
const TIMER: usize = 41;
#[derive(Default)]
struct Popup {
    h: HWND,
    edit: HWND,
    target: HWND,
    dpi: i32,
    width: i32,
    height: i32,
    visible_rows: usize,
    seq: u64,
    selected: usize,
    first: usize,
    items: Vec<Item>,
    busy: bool,
    note: String,
    fonts: [HFONT; 4],
    backend: String,
    query: String,
}
thread_local! {static POP:RefCell<Popup>=RefCell::new(Popup::default());}
static GENERATION: AtomicUsize = AtomicUsize::new(0);
fn next_seq() -> u64 {
    GENERATION.fetch_add(1, Ordering::Relaxed).wrapping_add(1) as u64
}
fn px(n: i32, dpi: i32) -> i32 {
    (n * dpi + 48) / 96
}
pub fn hwnd() -> HWND {
    POP.with(|p| p.borrow().h)
}
pub fn target() -> HWND {
    POP.with(|p| p.borrow().target)
}
pub fn open_now() -> bool {
    !hwnd().is_null()
}
pub struct Answer {
    pub seq: u64,
    pub result: Result<Vec<Item>, String>,
}
pub fn directories(backend: &str, q: &str) -> Result<Vec<Item>, String> {
    let q = q.trim();
    if q.is_empty() {
        return Ok(Vec::new());
    }
    if Path::new(q).is_absolute() && Path::new(q).is_dir() {
        return Ok(vec![Item::file(q.to_owned(), true)]);
    }
    let hits = match backend {
        "arke" => win::arke_search_folders(q)?,
        "everything" => everything::search(&format!("folder: \"{}\"", q.replace('"', " ")), 100)?,
        _ => return Err("不支持的文件搜索后端".into()),
    };
    let hits = hits
        .into_iter()
        .filter(|i| i.kind == Kind::Folder && Path::new(&i.path).is_absolute())
        .collect();
    Ok(system_folders::prioritize(q, hits)
        .into_iter()
        .take(100)
        .collect())
}
fn placement(dialog: RECT, work: RECT, w: i32, h: i32, margin: i32) -> (i32, i32) {
    let x = (dialog.left + (dialog.right - dialog.left - w) / 2).clamp(
        work.left + margin,
        (work.right - margin - w).max(work.left + margin),
    );
    let y = (dialog.bottom - h - margin).clamp(
        work.top + margin,
        (work.bottom - margin - h).max(work.top + margin),
    );
    (x, y)
}
unsafe fn refresh(h: HWND) {
    InvalidateRect(h, null(), 0);
}
unsafe fn queue(h: HWND) {
    let edit = POP.with(|p| p.borrow().edit);
    if edit.is_null() {
        return;
    }
    let q = win::title(edit).trim().to_owned();
    POP.with(|p| {
        let mut p = p.borrow_mut();
        p.seq = next_seq();
        p.query = q.clone();
        p.selected = 0;
        p.first = 0;
        p.items.clear();
        p.busy = !q.is_empty();
        p.note = if q.is_empty() {
            "输入文件夹名称或完整路径".into()
        } else {
            "正在查询目录…".into()
        };
    });
    KillTimer(h, TIMER);
    if !q.is_empty() {
        SetTimer(h, TIMER, 160, None);
    }
    refresh(h);
}
unsafe fn search_now(h: HWND) {
    KillTimer(h, TIMER);
    let (seq, q, backend) = POP.with(|p| {
        let p = p.borrow();
        (p.seq, p.query.clone(), p.backend.clone())
    });
    if q.is_empty() {
        return;
    }
    thread::spawn(move || {
        box_post(
            FOUND,
            Answer {
                seq,
                result: directories(&backend, &q),
            },
        );
    });
}
pub unsafe fn receive(a: Answer) {
    let valid = POP.with(|p| {
        let mut p = p.borrow_mut();
        if p.h.is_null() || p.seq != a.seq {
            return false;
        }
        p.busy = false;
        match a.result {
            Ok(v) => {
                p.note = if v.is_empty() {
                    "未找到匹配的文件夹".into()
                } else {
                    format!("{} 个文件夹  ·  Enter 跳转", v.len())
                };
                p.items = v;
            }
            Err(e) => {
                p.note = e;
                p.items.clear();
            }
        }
        p.selected = 0;
        p.first = 0;
        true
    });
    if valid {
        refresh(hwnd());
    }
}
pub unsafe fn close(restore: bool) {
    let (h, t) = POP.with(|p| {
        let p = p.borrow();
        (p.h, p.target)
    });
    if h.is_null() {
        return;
    }
    if restore && GetForegroundWindow() == h && IsWindow(t) != 0 {
        SetForegroundWindow(t);
    }
    DestroyWindow(h);
}
unsafe fn move_selection(delta: i32) {
    let h = POP.with(|p| {
        let mut p = p.borrow_mut();
        if p.items.is_empty() {
            return p.h;
        }
        p.selected = (p.selected as i32 + delta).clamp(0, p.items.len() as i32 - 1) as usize;
        if p.selected < p.first {
            p.first = p.selected;
        } else if p.selected >= p.first + p.visible_rows {
            p.first = p.selected - p.visible_rows + 1;
        }
        p.h
    });
    refresh(h);
}
unsafe fn choose() {
    let data = POP.with(|p| {
        let p = p.borrow();
        p.items
            .get(p.selected)
            .map(|i| (p.target as usize, i.path.clone()))
    });
    if let Some(v) = data {
        box_post(SELECT, v);
    }
}
unsafe fn draw(h: HWND) {
    let mut ps = PAINTSTRUCT::default();
    let target_dc = BeginPaint(h, &mut ps);
    POP.with(|s| {
        let p = s.borrow();
        if p.width <= 0 || p.height <= 0 {
            return;
        }
        let dc = CreateCompatibleDC(target_dc);
        let bmp = CreateCompatibleBitmap(target_dc, p.width, p.height);
        let prev = SelectObject(dc, bmp as _);
        let c = appearance::palette();
        let [title, small, glyph, head] = p.fonts;
        let x = |n| px(n, p.dpi);
        let w = p.width;
        let ht = p.height;
        SetBkMode(dc, TRANSPARENT as _);
        fill(dc, 0, 0, w, ht, c.border, x(22));
        fill(dc, 1, 1, w - 1, ht - 1, c.bg, x(20));
        text(
            dc,
            head,
            "搜索文件夹",
            x(20),
            x(6),
            w - x(95),
            x(44),
            c.ink,
            DT_END_ELLIPSIS,
        );
        text(
            dc,
            small,
            "Esc 关闭",
            w - x(90),
            x(8),
            w - x(18),
            x(44),
            c.muted,
            DT_RIGHT,
        );
        fill(dc, x(16), x(48), w - x(16), x(91), c.surface, x(13));
        text(
            dc,
            glyph,
            "\u{e721}",
            x(23),
            x(48),
            x(51),
            x(91),
            c.accent,
            DT_CENTER,
        );
        fill(dc, x(16), x(HEAD - 1), w - x(16), x(HEAD), c.line, 0);
        if p.items.is_empty() {
            text(
                dc,
                small,
                &p.note,
                x(18),
                x(HEAD),
                w - x(18),
                ht - x(FOOT),
                c.muted,
                DT_CENTER | DT_END_ELLIPSIS,
            );
        }
        for (i, item) in p
            .items
            .iter()
            .enumerate()
            .skip(p.first)
            .take(p.visible_rows)
        {
            let y = x(HEAD) + (i - p.first) as i32 * x(ROW);
            let b = y + x(ROW);
            let sel = i == p.selected;
            if sel {
                fill(dc, x(8), y + x(2), w - x(8), b - x(2), c.selected, x(12));
            } else if appearance::current().zebra && i % 2 == 1 {
                fill(dc, x(8), y + x(2), w - x(8), b - x(2), c.alternate, x(10));
            }
            text(
                dc,
                glyph,
                "\u{e8b7}",
                x(13),
                y,
                x(50),
                b,
                if sel { c.accent } else { c.muted },
                DT_CENTER,
            );
            let system = system_folders::is_system(item);
            let end = if system { w - x(48) } else { w - x(34) };
            text(
                dc,
                title,
                &item.name,
                x(55),
                y + x(2),
                end,
                y + x(26),
                c.ink,
                DT_END_ELLIPSIS,
            );
            text(
                dc,
                small,
                &item.path,
                x(55),
                y + x(26),
                end,
                b - x(2),
                c.muted,
                DT_PATH_ELLIPSIS | DT_END_ELLIPSIS,
            );
            if system {
                let cy = (y + b) / 2;
                fill(
                    dc,
                    w - x(44),
                    cy - x(3),
                    w - x(38),
                    cy + x(3),
                    c.accent,
                    x(7),
                );
            }
            if sel {
                text(
                    dc,
                    glyph,
                    "\u{e72a}",
                    w - x(32),
                    y,
                    w - x(13),
                    b,
                    c.accent,
                    DT_CENTER,
                );
            }
        }
        let foot = ht - x(FOOT);
        fill(dc, x(16), foot, w - x(16), foot + 1, c.line, 0);
        let note = if p.busy {
            "搜索中…".to_string()
        } else if p.items.is_empty() {
            format!(
                "{} 索引",
                if p.backend == "arke" {
                    "Arke"
                } else {
                    "Everything"
                }
            )
        } else {
            p.note.clone()
        };
        text(
            dc,
            small,
            &note,
            x(17),
            foot + 1,
            w - x(18),
            ht - x(1),
            c.muted,
            DT_END_ELLIPSIS,
        );
        if p.items.len() > p.visible_rows {
            let track = x(ROW) * p.visible_rows as i32;
            let len = (track * p.visible_rows as i32 / p.items.len() as i32).max(x(15));
            let y =
                x(HEAD) + (track - len) * p.first as i32 / (p.items.len() - p.visible_rows) as i32;
            fill(dc, w - x(6), y, w - x(3), y + len, c.scroll, x(4));
        }
        BitBlt(target_dc, 0, 0, w, ht, dc, 0, 0, SRCCOPY);
        SelectObject(dc, prev);
        DeleteObject(bmp as _);
        DeleteDC(dc);
    });
    EndPaint(h, &ps);
}
unsafe fn key(h: HWND, k: u32) -> bool {
    match k as u16 {
        VK_ESCAPE => {
            close(true);
            post(FOREGROUND, 0, 0);
            true
        }
        VK_RETURN => {
            choose();
            true
        }
        VK_UP => {
            move_selection(-1);
            true
        }
        VK_DOWN => {
            move_selection(1);
            true
        }
        VK_PRIOR => {
            move_selection(-(MAX_ROWS as i32));
            true
        }
        VK_NEXT => {
            move_selection(MAX_ROWS as i32);
            true
        }
        _ => {
            let _ = h;
            false
        }
    }
}
unsafe extern "system" fn edit_proc(
    h: HWND,
    m: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    if m == WM_KEYDOWN && key(GetParent(h), w as u32) {
        return 0;
    }
    if m == WM_MOUSEWHEEL {
        move_selection(if (w >> 16) as i16 > 0 { -3 } else { 3 });
        return 0;
    }
    DefSubclassProc(h, m, w, l)
}
unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            draw(h);
            0
        }
        WM_CTLCOLOREDIT => {
            let c = appearance::palette();
            SetBkColor(w as HDC, c.surface);
            SetTextColor(w as HDC, c.ink);
            SetDCBrushColor(w as HDC, c.surface);
            GetStockObject(DC_BRUSH) as LRESULT
        }
        WM_COMMAND if (w & 0xffff) == SEARCH_ID && (w >> 16) & 0xffff == EN_CHANGE as usize => {
            queue(h);
            0
        }
        WM_TIMER if w == TIMER => {
            search_now(h);
            0
        }
        WM_KEYDOWN if key(h, w as u32) => 0,
        WM_MOUSEWHEEL => {
            move_selection(if (w >> 16) as i16 > 0 { -3 } else { 3 });
            0
        }
        WM_LBUTTONUP => {
            let y = (l >> 16) as i16 as i32;
            let x = l as i16 as i32;
            let pick = POP.with(|s| {
                let mut p = s.borrow_mut();
                let head = px(HEAD, p.dpi);
                let row = px(ROW, p.dpi);
                if y < head || y >= head + row * p.visible_rows as i32 || x < 0 || x >= p.width {
                    return false;
                }
                let i = p.first + ((y - head) / row) as usize;
                if i < p.items.len() {
                    p.selected = i;
                    true
                } else {
                    false
                }
            });
            if pick {
                choose();
            } else if y < px(44, POP.with(|p| p.borrow().dpi))
                && x > POP.with(|p| {
                    let p = p.borrow();
                    p.width - px(90, p.dpi)
                })
            {
                close(true);
                post(FOREGROUND, 0, 0);
            }
            0
        }
        WM_CLOSE => {
            close(true);
            post(FOREGROUND, 0, 0);
            0
        }
        WM_DESTROY => {
            KillTimer(h, TIMER);
            POP.with(|p| {
                let mut p = p.borrow_mut();
                for f in p.fonts {
                    if !f.is_null() {
                        DeleteObject(f as _);
                    }
                }
                *p = Popup::default();
            });
            0
        }
        _ => DefWindowProcW(h, m, w, l),
    }
}
pub unsafe fn show(dialog: HWND, backend: &str, initial: Option<String>) {
    if dialog.is_null() || GetForegroundWindow() != dialog {
        return;
    }
    if open_now() {
        close(false);
    }
    let mut wc = WNDCLASSW::default();
    wc.hInstance = module();
    wc.lpfnWndProc = Some(proc);
    wc.style = CS_DROPSHADOW;
    wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
    let cls = wide(CLASS_NAME);
    wc.lpszClassName = cls.as_ptr();
    RegisterClassW(&wc);
    let mon = MonitorFromWindow(dialog, MONITOR_DEFAULTTONEAREST);
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if GetMonitorInfoW(mon, &mut mi) == 0 {
        return;
    }
    let (mut dx, mut dy) = (96, 96);
    GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
    let dpi = dx.max(96) as i32;
    let p = |n| px(n, dpi);
    let rect = win::rect(dialog);
    let work = mi.rcWork;
    let margin = p(10);
    let w = p(WIDTH).min((work.right - work.left - 2 * margin).max(160));
    let rows = ((work.bottom - work.top - 2 * margin - p(HEAD + FOOT)) / p(ROW))
        .clamp(1, MAX_ROWS as i32) as usize;
    let h = p(HEAD + FOOT) + rows as i32 * p(ROW);
    let (x, y) = placement(rect, work, w, h, margin);
    // Keep the search popup owned by the launcher's hidden top-level window,
    // not by a foreign process.
    let wh = CreateWindowExW(
        WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_COMPOSITED,
        cls.as_ptr(),
        wide("LiteLauncher · 搜索文件夹").as_ptr(),
        WS_POPUP | WS_CLIPCHILDREN,
        x,
        y,
        w,
        h,
        MAIN.load(Ordering::Relaxed) as HWND,
        null_mut(),
        module(),
        null(),
    );
    if wh.is_null() {
        return;
    }
    let region = CreateRoundRectRgn(0, 0, w + 1, h + 1, p(22), p(22));
    if SetWindowRgn(wh, region, 0) == 0 {
        DeleteObject(region as _);
    }
    let theme = appearance::current();
    let edit = CreateWindowExW(
        0,
        wide("EDIT").as_ptr(),
        null(),
        WS_CHILD | WS_TABSTOP | WS_VISIBLE | ES_AUTOHSCROLL as u32,
        p(55),
        p(57),
        w - p(85),
        p(25),
        wh,
        SEARCH_ID as HMENU,
        module(),
        null(),
    );
    let fonts = [
        font(
            p(theme.title_size.min(19)),
            theme.title_weight,
            &theme.font_family,
        ),
        font(
            p(theme.detail_size.min(15)),
            theme.detail_weight,
            &theme.font_family,
        ),
        font(p(19), 400, "Segoe MDL2 Assets"),
        font(p(19), 600, &theme.font_family),
    ];
    let edit_font = fonts[0];
    SendMessageW(edit, WM_SETFONT, edit_font as usize, 1);
    SendMessageW(edit, 0x00c5, 240, 0);
    SetWindowSubclass(edit, Some(edit_proc), 1, 0);
    let items: Vec<Item> = initial
        .into_iter()
        .filter(|s| Path::new(s).is_absolute())
        .map(|s| Item::file(s, true))
        .collect();
    let note = if items.is_empty() {
        "输入文件夹名称或完整路径".into()
    } else {
        "当前目录  ·  输入关键词搜索其他文件夹".into()
    };
    POP.with(|s| {
        *s.borrow_mut() = Popup {
            h: wh,
            edit,
            target: dialog,
            dpi,
            width: w,
            height: h,
            visible_rows: rows,
            seq: next_seq(),
            selected: 0,
            first: 0,
            items,
            busy: false,
            note,
            fonts,
            backend: backend.into(),
            query: String::new(),
        }
    });
    ShowWindow(wh, SW_SHOW);
    SetForegroundWindow(wh);
    if GetForegroundWindow() == dialog {
        use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
        let tid = GetWindowThreadProcessId(dialog, null_mut());
        let me = GetCurrentThreadId();
        if tid != 0 && tid != me && AttachThreadInput(me, tid, 1) != 0 {
            SetForegroundWindow(wh);
            AttachThreadInput(me, tid, 0);
        }
    }
    if GetForegroundWindow() == wh {
        SetFocus(edit);
    } else {
        close(false);
        return;
    }
    RedrawWindow(
        wh,
        null(),
        null_mut(),
        RDW_INVALIDATE | RDW_ALLCHILDREN | RDW_UPDATENOW,
    );
}
#[test]
fn popup_clamped_to_dialog_monitor() {
    let work = RECT {
        left: -1600,
        top: 0,
        right: 0,
        bottom: 900,
    };
    let d = RECT {
        left: -1200,
        top: 50,
        right: -400,
        bottom: 500,
    };
    assert_eq!(placement(d, work, 560, 443, 10), (-1080, 47));
}
