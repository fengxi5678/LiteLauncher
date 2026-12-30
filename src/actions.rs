use super::*;
use windows::Win32::System::Com::*;
use windows_sys::Win32::System::{DataExchange::*, Memory::*};
const OPEN: usize = 1;
const REVEAL: usize = 2;
const COPY: usize = 3;
const OPEN_WITH: usize = 4;
const ADMIN: usize = 5;
const PIN: usize = 6;
const PROPS: usize = 7;
const NAME: usize = 8;
const RENAME: usize = 9;

fn choices(item: &Item, saved: bool) -> Vec<(usize, &'static str)> {
    let mut v = vec![(
        OPEN,
        match item.kind {
            Kind::Window => "切换到窗口",
            Kind::Control => "调用控件",
            _ => "打开",
        },
    )];
    let path = Path::new(&item.path);
    if crate::steam::id(&item.path).is_some() && crate::steam::folder(&item.path).is_some() {
        v.push((REVEAL, "所在文件夹"));
    }
    if path.is_absolute() {
        let executable = path.extension().is_some_and(|s| {
            ["exe", "lnk", "com", "bat", "cmd", "msi"]
                .iter()
                .any(|e| s.eq_ignore_ascii_case(e))
        });
        if item.kind == Kind::File && !executable {
            v.push((OPEN_WITH, "打开方式…"));
        }
        if item.kind == Kind::App && executable {
            v.push((ADMIN, "以管理员身份运行"));
        }
        v.push((REVEAL, "打开所在文件夹"));
        v.push((COPY, "复制路径"));
    }
    v.push((NAME, "复制名称"));
    if matches!(item.kind, Kind::App | Kind::Window) && !item.path.is_empty() {
        v.push((
            PIN,
            if saved {
                "移除收藏\tCtrl+D"
            } else {
                "加入收藏\tCtrl+D"
            },
        ));
    }
    if path.is_absolute() {
        v.push((PROPS, "属性"));
    }
    v
}
pub const CLASS_NAME: &str = "LiteLauncher.Actions";
#[derive(Default)]
pub struct Flyout {
    pub hwnd: HWND,
    entries: Vec<(usize, &'static str)>,
    tops: Vec<i32>,
    index: usize,
    pressed: Option<usize>,
    width: i32,
    height: i32,
    row: i32,
    last: Option<(i32, i32)>,
}
impl Flyout {
    pub fn open(&self) -> bool {
        !self.entries.is_empty()
    }
    pub unsafe fn close(&mut self) {
        if self.open() {
            self.entries.clear();
            self.pressed = None;
            ShowWindow(self.hwnd, SW_HIDE);
        }
    }
    pub unsafe fn invalidate(&self) {
        if self.open() {
            InvalidateRect(self.hwnd, null(), 0);
        }
    }
}
fn side(parent: RECT, work: RECT, width: i32, gap: i32) -> i32 {
    let right = parent.right + gap;
    let left = parent.left - gap - width;
    let x = if right + width <= work.right
        || (left < work.left && work.right - parent.right >= parent.left - work.left)
    {
        right
    } else {
        left
    };
    x.clamp(work.left, (work.right - width).max(work.left))
}
#[test]
fn edge_placement() {
    let work = RECT {
        left: -1600,
        right: 0,
        top: 0,
        bottom: 1200,
    };
    let mut parent = RECT {
        left: -1500,
        right: -1080,
        ..work
    };
    assert_eq!(side(parent, work, 240, 8), -1072);
    parent.left = -430;
    parent.right = -10;
    assert_eq!(side(parent, work, 240, 8), -678);
}
impl App {
    pub unsafe fn show_actions(&mut self) {
        if self.mode == Mode::Selection {
            return;
        }
        if self.ui.busy || GetForegroundWindow() != self.active() {
            return;
        }
        let Some(item) = self.selected() else {
            return;
        };
        let saved = self
            .cfg
            .favorites
            .iter()
            .any(|f| f.path.eq_ignore_ascii_case(&item.path));
        let parent = win::rect(self.active());
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as _,
            ..Default::default()
        };
        if GetMonitorInfoW(
            MonitorFromWindow(self.active(), MONITOR_DEFAULTTONEAREST),
            &mut mi,
        ) == 0
        {
            return;
        }
        let mut work = mi.rcWork;
        let u = &self.ui;
        let p = |n| u.px(n);
        let menu = &mut self.fly;
        menu.index = 0;
        menu.pressed = None;
        menu.entries = choices(&item, saved);
        if self.mode == Mode::Favorites {
            if let Some(pos) = menu.entries.iter().position(|v| v.0 == PIN) {
                menu.entries[pos].1 = "从面板移除\tCtrl+D";
                menu.entries.insert(pos, (RENAME, "重命名\tF2"));
            }
        }
        let inset = p(8);
        work.left += inset;
        work.right -= inset;
        work.top += inset;
        work.bottom -= inset;
        menu.width = p(238).min(work.right - work.left);
        menu.row = p(36);
        menu.tops.clear();
        let mut y = p(54);
        for (id, _) in &menu.entries {
            if *id == COPY || *id == RENAME || *id == PIN && self.mode != Mode::Favorites {
                y += p(10);
            }
            menu.tops.push(y);
            y += menu.row;
        }
        menu.height = y + p(8);
        let x = side(parent, work, menu.width, p(8));
        let anchor = parent.top + u.head + p(5) + ((u.index - u.first) / u.cols) as i32 * u.row;
        let y = anchor.clamp(work.top, (work.bottom - menu.height).max(work.top));
        let pt = win::cursor();
        menu.last = Some((pt.x, pt.y));
        let r = p(26);
        let region = CreateRoundRectRgn(0, 0, menu.width + 1, menu.height + 1, r, r);
        if SetWindowRgn(menu.hwnd, region, 0) == 0 {
            DeleteObject(region as _);
        }
        SetWindowPos(
            menu.hwnd,
            HWND_TOPMOST,
            x,
            y,
            menu.width,
            menu.height,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        menu.invalidate();
    }
    pub unsafe fn action_key(&mut self, key: u16, ctrl: bool) -> bool {
        if !self.fly.open() {
            return false;
        }
        let f = &mut self.fly;
        let n = f.entries.len();
        match key {
            VK_DOWN => f.index = (f.index + 1) % n,
            VK_UP => f.index = (f.index + n - 1) % n,
            VK_HOME | VK_PRIOR => f.index = 0,
            VK_END | VK_NEXT => f.index = n - 1,
            VK_LEFT | VK_ESCAPE | VK_APPS => {
                f.close();
                return true;
            }
            VK_RETURN => {
                let cmd = f.entries[f.index].0;
                self.perform(cmd);
                return true;
            }
            VK_RIGHT | VK_CONTROL | VK_SHIFT | VK_MENU => return true,
            _ if ctrl && key == b'O' as u16 => {
                f.close();
                return true;
            }
            _ => {
                f.close();
                return false;
            }
        }
        f.invalidate();
        true
    }
    unsafe fn action_pointer(&mut self, m: u32, w: usize, l: isize) {
        if !self.fly.open() {
            return;
        }
        if m == WM_MOUSEWHEEL {
            self.action_key(if (w >> 16) as i16 > 0 { VK_UP } else { VK_DOWN }, false);
            return;
        }
        let f = &mut self.fly;
        let pt = win::cursor();
        if m == WM_MOUSEMOVE && f.last == Some((pt.x, pt.y)) {
            return;
        }
        f.last = Some((pt.x, pt.y));
        let (x, y) = (l as i16 as i32, (l >> 16) as i16 as i32);
        let hit = f.tops.iter().position(|&t| {
            y >= t && y < t + f.row && x >= self.ui.px(6) && x < f.width - self.ui.px(6)
        });
        if m == WM_LBUTTONDOWN {
            f.pressed = hit;
        }
        if m == WM_LBUTTONUP {
            if let Some(i) = hit.filter(|i| Some(*i) == f.pressed.take()) {
                let cmd = f.entries[i].0;
                self.perform(cmd);
            } else if y < self.ui.px(48) {
                f.close();
            }
            return;
        }
        if let Some(i) = hit {
            if i != f.index {
                f.index = i;
                f.invalidate();
            }
        }
    }
    unsafe fn paint_actions(&self, target: HDC) {
        let f = &self.fly;
        let u = &self.ui;
        let Some(item) = self.items.get(u.index) else {
            return;
        };
        if !f.open() {
            return;
        }
        let p = |n| u.px(n);
        let (w, h) = (f.width, f.height);
        let c = appearance::palette();
        let zebra = appearance::current().zebra;
        let dc = CreateCompatibleDC(target);
        let bmp = CreateCompatibleBitmap(target, w, h);
        let old = SelectObject(dc, bmp as _);
        SetBkMode(dc, TRANSPARENT as _);
        let [_, label, small, _, glyph] = u.fonts;
        fill(dc, 0, 0, w, h, c.bg, 0);
        fill(dc, 0, 0, w, h, c.border, p(26));
        fill(dc, 1, 1, w - 1, h - 1, c.bg, p(26) - 2);
        let bottom = p(47);
        if let Some(icon) = u.icons.get(&item.path).filter(|i| **i != 0) {
            DrawIconEx(
                dc,
                p(17),
                p(13),
                *icon as HICON,
                p(22),
                p(22),
                0,
                null_mut(),
                DI_NORMAL,
            );
        } else {
            let symbol = match item.kind {
                Kind::Folder => "\u{e838}",
                Kind::File => "\u{e8a5}",
                Kind::Window => "\u{e737}",
                _ => "\u{e71d}",
            };
            text(
                dc,
                glyph,
                symbol,
                p(12),
                0,
                p(44),
                bottom,
                c.accent,
                DT_CENTER,
            );
        }
        text(
            dc,
            label,
            &item.name,
            p(49),
            0,
            w - p(52),
            bottom,
            c.ink,
            DT_END_ELLIPSIS,
        );
        text(
            dc,
            small,
            "Esc",
            w - p(48),
            0,
            w - p(17),
            bottom,
            c.muted,
            DT_RIGHT,
        );
        fill(dc, p(15), bottom, w - p(15), bottom + 1, c.line, 0);
        for (i, &(id, name)) in f.entries.iter().enumerate() {
            let y = f.tops[i];
            let b = y + f.row;
            let sel = f.index == i;
            if id == COPY || id == RENAME || id == PIN && self.mode != Mode::Favorites {
                let mid = y - p(5);
                fill(dc, p(16), mid, w - p(16), mid + 1, c.line, 0);
            }
            if sel {
                fill(dc, p(7), y, w - p(7), b, c.selected, p(16));
            } else if zebra && i % 2 == 1 {
                fill(dc, p(7), y, w - p(7), b, c.alternate, p(10));
            }
            let symbol = match id {
                OPEN => "\u{e8a7}",
                OPEN_WITH => "\u{e71d}",
                ADMIN => "\u{ea18}",
                REVEAL => "\u{e838}",
                COPY => "\u{e71b}",
                NAME => "\u{e8c8}",
                RENAME => "\u{e8ac}",
                PIN if name.starts_with("从") => "\u{e738}",
                PIN if name.starts_with("移除") => "\u{e735}",
                PIN => "\u{e734}",
                _ => "\u{e946}",
            };
            let (title, hint) = name
                .split_once('\t')
                .unwrap_or((name, if id == OPEN { "Enter" } else { "" }));
            text(
                dc,
                glyph,
                symbol,
                p(11),
                y,
                p(45),
                b,
                if sel { c.accent } else { c.muted },
                DT_CENTER,
            );
            text(
                dc,
                label,
                title,
                p(49),
                y,
                w - p(12),
                b,
                if sel { c.accent } else { c.ink },
                DT_END_ELLIPSIS,
            );
            text(
                dc,
                small,
                hint,
                w - p(75),
                y,
                w - p(19),
                b,
                if sel { c.accent } else { c.muted },
                DT_RIGHT,
            );
        }
        BitBlt(target, 0, 0, w, h, dc, 0, 0, SRCCOPY);
        SelectObject(dc, old);
        DeleteObject(bmp as _);
        DeleteDC(dc);
    }
    unsafe fn perform(&mut self, cmd: usize) {
        self.fly.close();
        let Some(item) = self.selected() else {
            return;
        };
        let top = self.active();
        if GetForegroundWindow() != top || self.ui.busy {
            return;
        }
        match cmd {
            OPEN => self.run(),
            RENAME => self.rename(),
            PIN => self.pin(),
            COPY | NAME => {
                if clipboard(top, if cmd == COPY { &item.path } else { &item.name }) {
                    self.hide()
                } else {
                    self.notice("剪贴板正忙，请重试")
                }
            }
            _ => {
                self.hide();
                thread::spawn(move || {
                    let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                    if !shell(cmd, &item) {
                        box_post(NOTICE, "操作未完成，请检查路径或权限".to_string());
                    }
                    if init.is_ok() {
                        CoUninitialize();
                    }
                });
            }
        }
    }
}
pub unsafe extern "system" fn fly_proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => MA_NOACTIVATE as _,
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(h, &mut ps);
            with(|a| a.paint_actions(dc));
            EndPaint(h, &ps);
            0
        }
        WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_MOUSEWHEEL => {
            with(|a| a.action_pointer(msg, w, l));
            0
        }
        WM_CLOSE | WM_RBUTTONUP => {
            with(|a| a.fly.close());
            0
        }
        _ => DefWindowProcW(h, msg, w, l),
    }
}
unsafe fn target(path: &str) -> Option<String> {
    use windows::{
        core::{Interface, PCWSTR},
        Win32::UI::Shell::{IShellLinkW, ShellLink},
    };
    let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
    let file: IPersistFile = link.cast().ok()?;
    file.Load(PCWSTR(wide(path).as_ptr()), STGM_READ).ok()?;
    let mut buf = [0; 2048];
    link.GetPath(&mut buf, null_mut(), 0).ok()?;
    let s = win::from_wide(&buf);
    Path::new(&s).exists().then_some(s)
}
unsafe fn shell(cmd: usize, i: &Item) -> bool {
    let original = wide(&i.path);
    match cmd {
        REVEAL => {
            if let Some(folder) = crate::steam::folder(&i.path) {
                return win::arke_open(&folder.to_string_lossy())
                    || win::shell_open(&folder.to_string_lossy());
            }
            let resolved = if i.kind == Kind::App && i.path.to_lowercase().ends_with(".lnk") {
                target(&i.path)
            } else {
                None
            };
            let path = wide(resolved.as_deref().unwrap_or(&i.path));
            let id = ILCreateFromPathW(path.as_ptr());
            if id.is_null() {
                return false;
            }
            let ok = SHOpenFolderAndSelectItems(id, 0, null(), 0) >= 0;
            ILFree(id);
            ok
        }
        OPEN_WITH => {
            let info = OPENASINFO {
                pcszFile: original.as_ptr(),
                pcszClass: null(),
                oaifInFlags: OAIF_EXEC,
            };
            let result = SHOpenWithDialog(null_mut(), &info);
            result >= 0 || result as u32 == 0x800704c7
        }
        PROPS => {
            SHObjectProperties(null_mut(), SHOP_FILEPATH as u32, original.as_ptr(), null()) != 0
        }
        ADMIN => {
            ShellExecuteW(
                null_mut(),
                wide("runas").as_ptr(),
                original.as_ptr(),
                null(),
                null(),
                SW_SHOWNORMAL,
            ) as usize
                > 32
        }
        _ => false,
    }
}
pub(super) unsafe fn clipboard(h: HWND, s: &str) -> bool {
    let data = wide(s);
    let mem = GlobalAlloc(GMEM_MOVEABLE, data.len() * 2);
    if mem.is_null() {
        return false;
    }
    let ptr = GlobalLock(mem) as *mut u16;
    if ptr.is_null() {
        GlobalFree(mem);
        return false;
    }
    std::ptr::copy_nonoverlapping(data.as_ptr(), ptr, data.len());
    GlobalUnlock(mem);
    let ok = if OpenClipboard(h) != 0 {
        let success = EmptyClipboard() != 0 && !SetClipboardData(13, mem).is_null();
        CloseClipboard();
        success
    } else {
        false
    };
    if !ok {
        GlobalFree(mem);
    }
    ok
}
#[test]
fn context_actions() {
    let file = Item::file(r"C:\a.jpg".into(), false);
    let folder = Item::file(r"C:\a".into(), true);
    let app = Item::app(Path::new(r"C:\a.exe"));
    let has = |i: &Item, id| choices(i, false).iter().any(|x| x.0 == id);
    assert!(has(&file, OPEN_WITH) && has(&file, REVEAL));
    assert!(!has(&folder, OPEN_WITH) && !has(&folder, ADMIN));
    assert!(has(&app, PIN) && has(&app, ADMIN) && !has(&app, OPEN_WITH));
}

pub(super) unsafe fn file_shell(id: &str, i: &Item) -> Result<bool, String> {
    if id == "open" {
        let path = wide(&i.path);
        let info = OPENASINFO {
            pcszFile: path.as_ptr(),
            pcszClass: null(),
            oaifInFlags: OAIF_EXEC,
        };
        let hr = SHOpenWithDialog(null_mut(), &info);
        if hr as u32 == 0x800704c7 {
            return Ok(false);
        }
        if hr >= 0 {
            return Ok(true);
        }
    } else if shell(if id == "props" { PROPS } else { REVEAL }, i) {
        return Ok(true);
    }
    Err("无法打开系统操作".into())
}
