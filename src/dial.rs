use super::*;
pub const TITLE: &str = "添加到快速启动";
use windows::Win32::UI::Shell::IFileOpenDialog;
thread_local! {static ACTIVE_PICKER:RefCell<Option<IFileOpenDialog>>=const{RefCell::new(None)};}
pub unsafe fn set_folder(path: &str) -> windows::core::Result<()> {
    use windows::{
        core::PCWSTR,
        Win32::{
            System::Com::IBindCtx,
            UI::Shell::{IShellItem, SHCreateItemFromParsingName},
        },
    };
    let picker = ACTIVE_PICKER
        .with(|v| v.borrow().clone())
        .ok_or_else(windows::core::Error::from_win32)?;
    let folder: IShellItem =
        SHCreateItemFromParsingName(PCWSTR(wide(path).as_ptr()), None::<&IBindCtx>)?;
    picker.SetFolder(&folder)
}
pub const PICK: u32 = WM_APP + 14;

#[derive(Default)]
pub struct Dial {
    pub rename: bool,
    pub picking: bool,
    pub drag: Option<(usize, i32, i32)>,
    pub moving: bool,
}

pub(super) unsafe fn choose(owner: HWND, program: bool) -> windows::core::Result<String> {
    use windows::{
        core::w,
        Win32::{
            Foundation::HWND as Window,
            System::Com::*,
            UI::Shell::{
                Common::COMDLG_FILTERSPEC, FileOpenDialog, IFileOpenDialog, FOS_DONTADDTORECENT,
                FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FOS_NODEREFERENCELINKS,
                SIGDN_FILESYSPATH,
            },
        },
    };
    let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
    dialog.SetOptions(
        dialog.GetOptions()?
            | FOS_FILEMUSTEXIST
            | FOS_FORCEFILESYSTEM
            | FOS_NODEREFERENCELINKS
            | FOS_NOCHANGEDIR
            | FOS_DONTADDTORECENT,
    )?;
    dialog.SetFileTypes(&[COMDLG_FILTERSPEC {
        pszName: if program {
            w!("程序")
        } else {
            w!("应用程序和快捷方式")
        },
        pszSpec: if program {
            w!("*.exe")
        } else {
            w!("*.exe;*.lnk;*.url")
        },
    }])?;
    dialog.SetTitle(if program {
        w!("选择打开所选项目的程序")
    } else {
        w!("添加到快速启动")
    })?;
    dialog.SetOkButtonLabel(if program { w!("打开") } else { w!("添加") })?;
    ACTIVE_PICKER.with(|v| v.replace(Some(dialog.clone())));
    let shown = dialog.Show(Some(Window(owner)));
    ACTIVE_PICKER.with(|v| v.replace(None));
    shown?;
    let ptr = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
    let path = ptr.to_string();
    CoTaskMemFree(Some(ptr.0 as _));
    Ok(path?)
}
pub unsafe fn picker() {
    use windows::Win32::System::Com::*;
    let mut owner = null_mut();
    with(|a| {
        if a.mode == Mode::Favorites && !a.dial.picking && IsWindowVisible(a.panel) != 0 {
            owner = a.panel;
            a.fly.close();
            a.dial.picking = true;
        }
    });
    if owner.is_null() {
        return;
    }
    let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    let result = choose(owner, false);
    if init.is_ok() {
        CoUninitialize();
    }
    with(|a| {
        a.dial.picking = false;
        a.update_dialog();
        match result {
            Ok(path) => a.add_apps(vec![path]),
            Err(e) if e.code().0 as u32 != 0x800704c7 => a.notice("无法打开应用选择器"),
            _ => {}
        }
        if a.mode == Mode::Favorites && IsWindowVisible(a.panel) != 0 {
            SetForegroundWindow(a.panel);
            SetFocus(a.panel);
            a.redraw();
        }
    });
}
fn accepted(p: &Path) -> bool {
    p.is_absolute()
        && p.extension().is_some_and(|s| {
            ["exe", "lnk", "url"]
                .iter()
                .any(|e| s.eq_ignore_ascii_case(e))
        })
        && p.is_file()
}
impl App {
    pub fn count(&self) -> usize {
        self.items.len() + usize::from(self.mode == Mode::Favorites)
    }
    pub unsafe fn stop_dial(&mut self) {
        self.dial.drag = None;
        self.dial.moving = false;
        if GetCapture() == self.panel {
            ReleaseCapture();
        }
        if self.dial.rename {
            self.dial.rename = false;
            ShowWindow(self.panel_edit, SW_HIDE);
        }
    }
    unsafe fn save_grid(&mut self, next: Config, at: usize) {
        if next.save().is_err() {
            self.notice("快速启动保存失败");
            return;
        }
        self.cfg = next;
        self.refresh();
        self.select_row(at);
    }
    unsafe fn add_apps(&mut self, paths: Vec<String>) {
        if self.mode != Mode::Favorites {
            return;
        }
        let mut next = self.cfg.clone();
        let mut focus = None;
        for path in paths {
            if !accepted(Path::new(&path)) {
                continue;
            }
            if let Some(i) = next
                .favorites
                .iter()
                .position(|f| f.path.eq_ignore_ascii_case(&path))
            {
                focus = Some(i);
                continue;
            }
            focus = Some(next.favorites.len());
            next.favorites.push(Favorite {
                name: Item::app(Path::new(&path)).name,
                path,
            });
        }
        if let Some(i) = focus {
            if next.favorites.len() > self.cfg.favorites.len() {
                self.save_grid(next, i);
            } else {
                self.select_row(i);
                self.notice("该应用已在快速启动中");
            }
        } else {
            self.notice("请添加 exe、lnk 或 url 文件");
        }
    }
    pub unsafe fn drop_apps(&mut self, drop: HDROP) {
        let mut paths = vec![];
        for i in 0..DragQueryFileW(drop, u32::MAX, null_mut(), 0).min(128) {
            let n = DragQueryFileW(drop, i, null_mut(), 0);
            let mut buf = vec![0; n as usize + 1];
            if DragQueryFileW(drop, i, buf.as_mut_ptr(), n + 1) > 0 {
                paths.push(win::from_wide(&buf));
            }
        }
        DragFinish(drop);
        self.stop_dial();
        self.add_apps(paths);
    }
    pub unsafe fn rename(&mut self) {
        if self.mode != Mode::Favorites {
            return;
        }
        let Some(item) = self.selected() else {
            return;
        };
        let u = &self.ui;
        let p = |n| u.px(n);
        let cell = (u.w - p(20)) / 4;
        let x = p(10) + (u.index % 4) as i32 * cell;
        let y = u.head + p(5) + ((u.index - u.first) / 4) as i32 * u.row;
        self.dial.rename = true;
        SetWindowTextW(self.panel_edit, wide(&item.name).as_ptr());
        MoveWindow(self.panel_edit, x + p(4), y + p(52), cell - p(8), p(25), 1);
        ShowWindow(self.panel_edit, SW_SHOW);
        SetFocus(self.panel_edit);
        SendMessageW(self.panel_edit, 0xb1, 0, -1);
    }
    pub unsafe fn finish_name(&mut self, save: bool) {
        if !self.dial.rename {
            return;
        }
        let text = win::title(self.panel_edit);
        self.stop_dial();
        SetFocus(self.panel);
        if save && !text.trim().is_empty() {
            let mut next = self.cfg.clone();
            if let Some(entry) = next.favorites.get_mut(self.ui.index) {
                entry.name = text.trim().to_string();
                self.save_grid(next, self.ui.index);
            }
        }
        self.redraw();
    }
    unsafe fn reorder(&mut self, from: usize, to: usize) {
        let mut next = self.cfg.clone();
        if from >= next.favorites.len() {
            return;
        }
        let dest = to.min(next.favorites.len() - 1);
        if dest == from {
            return;
        }
        let entry = next.favorites.remove(from);
        next.favorites.insert(dest, entry);
        self.save_grid(next, dest);
    }
    pub unsafe fn dial_key(&mut self, key: u16, ctrl: bool) {
        if ctrl && key == b'D' as u16 {
            self.pin();
            return;
        }
        if ctrl && key == b'O' as u16
            || key == VK_APPS
            || key == VK_F10 && GetKeyState(VK_SHIFT as i32) < 0
        {
            self.show_actions();
            return;
        }
        match key {
            VK_ESCAPE => self.hide(),
            VK_INSERT => post(PICK, 0, 0),
            VK_F2 => self.rename(),
            VK_RETURN | VK_SPACE => self.run(),
            VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_PRIOR | VK_NEXT => {
                let old = self.ui.index;
                self.navigate(key);
                if ctrl {
                    self.reorder(old, self.ui.index);
                }
            }
            _ if !ctrl
                && ((49..=57).contains(&key) || (VK_NUMPAD1..=VK_NUMPAD9).contains(&key)) =>
            {
                let idx = (if key >= VK_NUMPAD1 {
                    key - VK_NUMPAD1
                } else {
                    key - 49
                }) as usize;
                if idx < self.items.len() {
                    self.select_row(idx);
                    self.run();
                }
            }
            _ => {}
        }
    }
    pub unsafe fn dial_pointer(&mut self, m: u32, l: isize) {
        if self.dial.rename {
            if m == WM_LBUTTONDOWN || m == WM_RBUTTONUP {
                self.finish_name(true);
            }
            return;
        }
        let (x, y) = (l as i16 as i32, (l >> 16) as i16 as i32);
        let u = &self.ui;
        let p = |n| u.px(n);
        let cell = ((u.w - p(20)) / 4).max(1);
        let cx = x - p(10);
        let cy = y - u.head - p(5);
        let col = cx.div_euclid(cell);
        let row = cy.div_euclid(u.row);
        let hit = if (0..4).contains(&col) && (0..u.rows as i32).contains(&row) {
            Some(u.first + row as usize * 4 + col as usize)
        } else {
            None
        };
        let more = cx % cell > cell - p(24) && cy % u.row < p(28);
        let pt = win::cursor();
        if m == WM_MOUSEMOVE && u.last == Some((pt.x, pt.y)) {
            return;
        }
        self.ui.last = Some((pt.x, pt.y));
        if m == WM_LBUTTONUP {
            let start = self.dial.drag.take();
            let moving = self.dial.moving;
            self.stop_dial();
            self.redraw();
            if let (Some((i, _, _)), Some(target)) = (start, hit) {
                if moving {
                    self.reorder(i, target);
                } else if i == target {
                    if more && i < self.items.len() {
                        self.show_actions();
                    } else {
                        self.run();
                    }
                }
            }
            return;
        }
        if let Some((i, sx, sy)) = self.dial.drag {
            if i < self.items.len() && ((x - sx).abs() + (y - sy).abs()) >= self.ui.px(6) {
                self.dial.moving = true;
            }
        }
        if let Some(i) = hit.filter(|i| *i <= self.items.len()) {
            if i != self.ui.index {
                self.select_row(i);
            }
            if m == WM_LBUTTONDOWN {
                self.dial.drag = Some((i, x, y));
                SetCapture(self.panel);
            }
            if m == WM_RBUTTONUP {
                if i == self.items.len() {
                    post(PICK, 0, 0);
                } else {
                    self.show_actions();
                }
            }
        }
    }
}
