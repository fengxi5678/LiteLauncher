#![windows_subsystem = "windows"]
mod actions;
mod appearance;
mod capture;
mod dial;
mod everything;
mod file_actions;
mod installed;
mod jump;
mod jump_search;
mod settings;
mod steam;
const ACTIONS: u32 = WM_APP + 13;
mod surface;
use surface::*;
mod model;
mod system_folders;
mod uia;
mod win;
use model::{match_items, Config, Favorite, Item, Kind};
use std::{
    cell::RefCell,
    path::Path,
    ptr::{null, null_mut},
    sync::{
        atomic::{AtomicU8, AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};
use win::{module, wide};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    UI::{Accessibility::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
};
const CLASS: &str = "LiteLauncher.Main";
const APP_ICON: *const u16 = 101usize as *const u16;
const OVERLAY: &str = "LiteLauncher.DialogButton";
const RECV: u32 = WM_APP + 1;
const SCAN: u32 = WM_APP + 2;
const SHOW: u32 = WM_APP + 3;
const FOREGROUND: u32 = WM_APP + 4;
const JUMP: u32 = WM_APP + 5;
const UIA: u32 = WM_APP + 6;
const NOTICE: u32 = WM_APP + 7;
const TRAY: u32 = WM_APP + 9;
const FAV: u32 = WM_APP + 10;
const HID_SEARCH: i32 = 1;
const HID_PRIMARY: i32 = 5;
const HID_FAV: i32 = 2;
const HID_UIA: i32 = 3;
const HID_JUMP: i32 = 4;
const BTN_OPEN: usize = 101;
const BTN_PIN: usize = 102;
const BTN_CLOSE: usize = 103;
const BTN_FAV: usize = 104;
const M_SEARCH: usize = 201;
const M_FAV: usize = 202;
const M_UIA: usize = 203;
const M_CONFIG: usize = 204;
const M_DIALOG: usize = 205;
const M_MIDDLE: usize = 206;
const M_CTRL_MIDDLE: usize = 207;
const M_OFF_MIDDLE: usize = 208;
const M_CTRL_G: usize = 209;
const M_EXIT: usize = 210;
const M_RELOAD: usize = 211;
const M_BACKEND: usize = 212;
const M_DOUBLE_CTRL: usize = 213;
const M_APPEARANCE: usize = 214;
const M_THEME_LIGHT: usize = 215;
const M_THEME_DARK: usize = 216;
const M_THEME_PARCHMENT: usize = 217;
const M_THEME_CUSTOM: usize = 218;
const APPEARANCE_CHANGED: u32 = WM_APP + 20;
static MAIN: AtomicUsize = AtomicUsize::new(0);
static MIDDLE: AtomicU8 = AtomicU8::new(0);
static CONSUMED: AtomicU8 = AtomicU8::new(0);
static CONSUMED_SEARCH: AtomicU8 = AtomicU8::new(0);
thread_local! {static APP:RefCell<Option<App>>=const{RefCell::new(None)};}
fn with(f: impl FnOnce(&mut App)) {
    APP.with(|s| {
        if let Ok(mut b) = s.try_borrow_mut() {
            if let Some(a) = b.as_mut() {
                f(a)
            }
        }
    })
}
fn post(msg: u32, w: WPARAM, l: LPARAM) {
    let h = MAIN.load(Ordering::Relaxed) as HWND;
    if !h.is_null() {
        unsafe {
            PostMessageW(h, msg, w, l);
        }
    }
}
fn box_post<T>(msg: u32, v: T) {
    let p = Box::into_raw(Box::new(v));
    let h = MAIN.load(Ordering::Relaxed) as HWND;
    if h.is_null() || unsafe { PostMessageW(h, msg, 0, p as LPARAM) } == 0 {
        unsafe { drop(Box::from_raw(p)) }
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Search,
    Favorites,
    Controls,
    Selection,
}
struct SearchJob {
    gen: u64,
    query: String,
    backend: String,
    config: Config,
}
struct Answer {
    gen: u64,
    items: Vec<Item>,
    note: String,
    append: bool,
}
struct App {
    selection: file_actions::Board,
    h: HWND,
    edit: HWND,
    panel: HWND,
    search_edit: HWND,
    panel_edit: HWND,
    ui: Surface,
    fly: actions::Flyout,
    dial: dial::Dial,
    overlay: HWND,
    items: Vec<Item>,
    controls: Vec<Item>,
    cfg: Config,
    mode: Mode,
    gen: u64,
    target: HWND,
    focus_pending: HWND,
    dialog: HWND,
    dialog_retries: u8,
    dest: jump::Destination,
    tx: mpsc::Sender<SearchJob>,
    warm: Option<mpsc::Sender<()>>,
    mouse: HHOOK,
    keyboard: HHOOK,
    primary_registered: bool,
    event: HWINEVENTHOOK,
    ctrl_g_registered: bool,
    search_key: bool,
    fav_key: bool,
    uia_key: bool,
}
impl App {
    unsafe fn msg(&self, s: &str) {
        self.ui.note.replace(s.to_owned());
        self.redraw();
    }
    unsafe fn set_items(&mut self, items: Vec<Item>) {
        self.fly.close();
        self.items = items;
        self.ui.index = 0;
        self.ui.first = 0;
        self.fit();
    }
    fn favorite_items(&self) -> Vec<Item> {
        self.cfg
            .favorites
            .iter()
            .map(|f| {
                let mut i = Item::app(Path::new(&f.path));
                i.name = f.name.clone();
                steam::describe(&mut i);
                i
            })
            .collect()
    }
    unsafe fn show(&mut self, mode: Mode) {
        if self.dial.picking {
            return;
        }
        self.stop_dial();
        self.fly.close();
        if mode == Mode::Search {
            if let Some(warm) = self.warm.take() {
                let _ = warm.send(());
            }
        }
        let old = GetForegroundWindow();
        if !old.is_null() && !win::own(old) {
            self.target = old
        }
        KillTimer(self.h, 3);
        self.focus_pending = null_mut();
        if self.mode != mode {
            ShowWindow(self.active(), SW_HIDE);
        }
        if mode != Mode::Selection {
            self.selection = Default::default();
        }
        SendMessageW(self.search_edit, 0xcf, 0, 0);
        self.mode = mode;
        self.edit = if mode == Mode::Favorites {
            self.panel
        } else {
            self.search_edit
        };
        self.gen += 1;
        self.ui.anchor = win::cursor();
        self.ui.last = None;
        self.ui.busy = false;
        self.ui.enter = false;
        self.ui.note.replace(String::new());
        if mode != Mode::Favorites {
            SetWindowTextW(self.edit, wide("").as_ptr());
        }
        let top = self.active();
        SetWindowTextW(
            top,
            wide(match mode {
                Mode::Favorites => "LiteLauncher · 快速启动",
                Mode::Selection => "LiteLauncher · 文件动作",
                Mode::Controls => "LiteLauncher · 窗内查找",
                _ => "LiteLauncher · 搜索",
            })
            .as_ptr(),
        );
        if matches!(mode, Mode::Favorites | Mode::Selection) {
            self.refresh();
        } else {
            self.set_items(Vec::new());
        }
        ShowWindow(top, SW_SHOW);
        SetForegroundWindow(top);
        // The fallback hotkey hook may still have the previous input queue.
        // Retry only for the original foreground window, never a newly selected app.
        if !old.is_null()
            && old == GetForegroundWindow()
            && old != top
            && !win::own(old)
            && IsHungAppWindow(old) == 0
        {
            use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
            let tid = GetWindowThreadProcessId(old, null_mut());
            let me = GetCurrentThreadId();
            if tid != 0 && AttachThreadInput(me, tid, 1) != 0 {
                SetForegroundWindow(top);
                AttachThreadInput(me, tid, 0);
            }
        }
        if GetForegroundWindow() == top {
            SetFocus(self.edit);
        } else if !old.is_null() && GetForegroundWindow() == old {
            // Ignore queued deactivation while the original foreground has not changed.
            // Never activate over a third application if the user switched away.
            self.focus_pending = old;
            SetTimer(self.h, 3, 120, None);
        } else {
            self.hide();
            return;
        }
        self.redraw();
        if mode == Mode::Favorites {
            self.msg("快速启动")
        } else if mode == Mode::Controls {
            self.controls.clear();
            self.set_items(Vec::new());
            self.msg("正在读取当前窗口控件…");
            let gen = self.gen;
            let h = self.target as usize;
            thread::spawn(move || box_post(SCAN, (gen, uia::scan(h))));
        } else {
            self.msg("");
        }
    }
    unsafe fn hide(&mut self) {
        self.focus_pending = null_mut();
        if self.mode == Mode::Selection {
            self.selection = Default::default();
            self.items.clear();
        }
        self.stop_dial();
        self.fly.close();
        self.gen += 1;
        ShowWindow(self.active(), SW_HIDE);
        KillTimer(self.h, 3);
    }
    unsafe fn refresh(&mut self) {
        let q = if self.mode == Mode::Favorites {
            String::new()
        } else {
            win::title(self.edit).trim().to_string()
        };
        match self.mode {
            Mode::Selection => self.set_items(self.selection.filter(&q)),
            Mode::Favorites => self.set_items(self.favorite_items()),
            Mode::Controls => self.set_items(match_items(&self.controls, &q, 150)),
            Mode::Search => {
                if q.is_empty() {
                    self.set_items(vec![]);
                    return;
                }
                self.gen += 1;
                let _ = self.tx.send(SearchJob {
                    gen: self.gen,
                    query: q,
                    backend: self.cfg.backend.clone(),
                    config: self.cfg.clone(),
                });
            }
        }
    }
    fn selected(&self) -> Option<Item> {
        self.items.get(self.ui.index).cloned()
    }
    unsafe fn run(&mut self) {
        if self.mode == Mode::Selection {
            self.run_action();
            return;
        }
        if self.mode == Mode::Favorites && self.ui.index == self.items.len() {
            post(dial::PICK, 0, 0);
            return;
        }
        if self.ui.busy {
            self.ui.enter = true;
            return;
        }
        if let Some(item) = self.selected() {
            self.hide();
            if item.kind == Kind::Window {
                if !win::activate(item.hwnd as HWND) {
                    self.notice("窗口未能激活");
                }
                return;
            }
            if item.kind == Kind::Control {
                win::activate(item.hwnd as HWND);
                thread::spawn(move || {
                    if !uia::invoke(&item) {
                        box_post(NOTICE, "控件已变化或不能激活".to_string())
                    }
                });
            } else {
                thread::spawn(move || {
                    if !win::open_item(&item) {
                        box_post(NOTICE, "无法打开或激活所选项目".to_string())
                    }
                });
            }
        }
    }
    unsafe fn pin(&mut self) {
        if self.mode == Mode::Selection {
            return;
        }
        let Some(i) = self.selected() else { return };
        let mut next = self.cfg.clone();
        if self.mode == Mode::Favorites
            || next
                .favorites
                .iter()
                .any(|f| f.path.eq_ignore_ascii_case(&i.path))
        {
            next.favorites
                .retain(|f| !f.path.eq_ignore_ascii_case(&i.path));
        } else if i.kind == Kind::App || i.kind == Kind::Window {
            if i.path.is_empty() {
                return;
            }
            if !next
                .favorites
                .iter()
                .any(|f| f.path.eq_ignore_ascii_case(&i.path))
            {
                let name = if i.kind == Kind::Window {
                    Path::new(&i.path)
                        .file_stem()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned()
                } else {
                    i.name
                };
                next.favorites.push(Favorite { name, path: i.path })
            }
        } else {
            self.msg("请选择应用，或可定位程序路径的窗口");
            return;
        }
        if next.save().is_ok() {
            self.cfg = next;
            self.msg("快速启动已保存");
            if self.mode == Mode::Favorites {
                let n = self.ui.index;
                self.refresh();
                self.select_row(n.min(self.items.len().saturating_sub(1)));
            }
        } else {
            self.notice("配置保存失败")
        }
    }
    unsafe fn notice(&self, s: &str) {
        let mut n = NOTIFYICONDATAW::default();
        n.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        n.hWnd = self.h;
        n.uID = 1;
        n.uFlags = NIF_INFO;
        copy_wide(&mut n.szInfo, s);
        copy_wide(&mut n.szInfoTitle, "LiteLauncher");
        n.dwInfoFlags = NIIF_INFO;
        Shell_NotifyIconW(NIM_MODIFY, &n);
    }
    unsafe fn update_dialog(&mut self) {
        let fg = GetForegroundWindow();
        if jump_search::open_now() {
            if (fg == jump_search::hwnd() || fg == jump_search::target())
                && IsWindow(jump_search::target()) != 0
                && self.cfg.dialog_button
            {
                return;
            }
            jump_search::close(false);
        }
        let enabled = self.cfg.dialog_button || self.cfg.ctrl_g;
        let own_picker = self.dial.picking
            && !fg.is_null()
            && win::own(fg)
            && GetWindow(fg, GW_OWNER) == self.panel
            && win::class(fg) == "#32770"
            && win::title(fg) == dial::TITLE;
        let detected = enabled && (own_picker || win::is_dialog(fg));
        if !self.cfg.dialog_button {
            ShowWindow(self.overlay, SW_HIDE);
        }
        if !self.cfg.ctrl_g && self.ctrl_g_registered {
            UnregisterHotKey(self.h, HID_JUMP);
            self.ctrl_g_registered = false;
        }
        if detected {
            if self.dialog != fg {
                self.dialog = fg;
                self.request_destination();
            }
            self.place_button();
            SetTimer(self.h, 2, 180, None);
            if self.cfg.ctrl_g && !self.ctrl_g_registered {
                self.ctrl_g_registered =
                    RegisterHotKey(self.h, HID_JUMP, MOD_CONTROL | MOD_NOREPEAT, b'G' as u32) != 0;
            }
        } else {
            if !self.dialog.is_null() {
                self.reset_destination();
            }
            self.dialog = null_mut();
            KillTimer(self.h, 2);
            if enabled
                && self.dialog_retries > 0
                && !fg.is_null()
                && (!win::own(fg) || self.dial.picking)
                && win::class(fg) == "#32770"
            {
                self.dialog_retries -= 1;
                SetTimer(self.h, 2, 250, None);
            }
            if self.ctrl_g_registered {
                UnregisterHotKey(self.h, HID_JUMP);
                self.ctrl_g_registered = false;
            }
        }
    }
    unsafe fn middle_apply(&mut self) {
        let mode = match self.cfg.middle_mouse.as_str() {
            "plain" => 1,
            "ctrl" => 2,
            _ => 0,
        };
        MIDDLE.store(mode, Ordering::Relaxed);
        capture::ENABLED.store(self.cfg.double_ctrl as u8, Ordering::Relaxed);
        capture::cancel();
        if self.mouse.is_null() {
            self.mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook), module(), 0);
            if self.mouse.is_null() {
                self.notice("鼠标中键监听注册失败")
            }
        }
    }
    unsafe fn appearance_changed(&mut self) {
        self.fly.close();
        self.ui.last = None;
        self.invalidate_jump_appearance();
        InvalidateRect(self.overlay, null(), 1);
        if IsWindowVisible(self.active()) != 0 {
            self.fit();
            InvalidateRect(self.search_edit, null(), 1);
            InvalidateRect(self.panel_edit, null(), 1);
        }
    }
    unsafe fn menu(&mut self) {
        let m = CreatePopupMenu();
        let add = |i: usize, s: &str, f: u32| {
            AppendMenuW(m, MF_STRING | f, i, wide(s).as_ptr());
        };
        add(M_SEARCH, "搜索（Alt+Space）", 0);
        add(M_FAV, "快速启动（鼠标中键）", 0);
        add(M_UIA, "窗内查找（Ctrl+Shift+F10）", 0);
        AppendMenuW(m, MF_SEPARATOR, 0, null());
        add(
            M_DOUBLE_CTRL,
            "双击 Ctrl 捕获文件动作",
            if self.cfg.double_ctrl { MF_CHECKED } else { 0 },
        );
        add(
            M_DIALOG,
            "文件对话框底部跳转按钮",
            if self.cfg.dialog_button {
                MF_CHECKED
            } else {
                0
            },
        );
        add(
            M_CTRL_G,
            "文件对话框 Ctrl+G",
            if self.cfg.ctrl_g { MF_CHECKED } else { 0 },
        );
        add(
            M_MIDDLE,
            "中键呼出（接管普通中键）",
            if self.cfg.middle_mouse == "plain" {
                MF_CHECKED
            } else {
                0
            },
        );
        add(
            M_CTRL_MIDDLE,
            "Ctrl+中键呼出",
            if self.cfg.middle_mouse == "ctrl" {
                MF_CHECKED
            } else {
                0
            },
        );
        add(
            M_OFF_MIDDLE,
            "关闭中键绑定",
            if self.cfg.middle_mouse == "off" {
                MF_CHECKED
            } else {
                0
            },
        );
        AppendMenuW(m, MF_SEPARATOR, 0, null());
        add(
            M_BACKEND,
            &format!("切换搜索后端（当前：{}）", self.cfg.backend),
            0,
        );
        let theme = CreatePopupMenu();
        let current = appearance::current().preset;
        for (i, title) in ["浅色", "深色", "羊皮纸", "自定义"].iter().enumerate() {
            AppendMenuW(
                theme,
                MF_STRING | if current.index() == i { MF_CHECKED } else { 0 },
                M_THEME_LIGHT + i,
                wide(title).as_ptr(),
            );
        }
        AppendMenuW(theme, MF_SEPARATOR, 0, null());
        AppendMenuW(theme, MF_STRING, M_APPEARANCE, wide("外观设置…").as_ptr());
        AppendMenuW(m, MF_POPUP, theme as usize, wide("外观 / 主题").as_ptr());
        add(M_CONFIG, "编辑配置 / 快速启动", 0);
        add(M_RELOAD, "重读配置", 0);
        add(M_EXIT, "退出", 0);
        let p = win::cursor();
        SetForegroundWindow(self.h);
        let cmd = TrackPopupMenu(
            m,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            p.x,
            p.y,
            0,
            self.h,
            null(),
        ) as usize;
        DestroyMenu(m);
        if cmd != 0 {
            PostMessageW(self.h, WM_COMMAND, cmd, 0);
        }
    }
    unsafe fn command(&mut self, id: usize) {
        match id {
            BTN_OPEN => self.run(),
            BTN_PIN => self.pin(),
            BTN_CLOSE => self.hide(),
            BTN_FAV => self.show(if self.mode == Mode::Favorites {
                Mode::Search
            } else {
                Mode::Favorites
            }),
            M_SEARCH => self.show(Mode::Search),
            M_FAV => self.show(Mode::Favorites),
            M_UIA => self.show(Mode::Controls),
            M_DOUBLE_CTRL => {
                self.cfg.double_ctrl = !self.cfg.double_ctrl;
                capture::ENABLED.store(self.cfg.double_ctrl as u8, Ordering::Relaxed);
                capture::cancel();
                let _ = self.cfg.save();
            }
            M_DIALOG => {
                self.cfg.dialog_button = !self.cfg.dialog_button;
                let _ = self.cfg.save();
                if !self.cfg.dialog_button {
                    ShowWindow(self.overlay, SW_HIDE);
                    KillTimer(self.h, 2);
                }
                self.update_dialog();
                self.notice(if self.cfg.dialog_button {
                    "文件对话框按钮已开启"
                } else {
                    "文件对话框按钮已关闭"
                })
            }
            M_CTRL_G => {
                self.cfg.ctrl_g = !self.cfg.ctrl_g;
                let _ = self.cfg.save();
                if !self.cfg.ctrl_g && self.ctrl_g_registered {
                    UnregisterHotKey(self.h, HID_JUMP);
                    self.ctrl_g_registered = false
                }
                self.update_dialog();
                self.notice(if self.cfg.ctrl_g {
                    "Ctrl+G 已开启（若被 Listary 占用则不抢占）"
                } else {
                    "Ctrl+G 已关闭"
                })
            }
            M_MIDDLE | M_CTRL_MIDDLE | M_OFF_MIDDLE => {
                self.cfg.middle_mouse = match id {
                    M_MIDDLE => "plain",
                    M_CTRL_MIDDLE => "ctrl",
                    _ => "off",
                }
                .into();
                let _ = self.cfg.save();
                self.middle_apply()
            }
            M_BACKEND => {
                self.cfg.backend = if self.cfg.backend == "everything" {
                    "arke"
                } else {
                    "everything"
                }
                .into();
                let _ = self.cfg.save();
                self.notice(&format!("后端：{}", self.cfg.backend))
            }
            M_APPEARANCE => {
                self.hide();
                settings::open(GetWindow(self.h, GW_OWNER));
            }
            M_THEME_LIGHT | M_THEME_DARK | M_THEME_PARCHMENT | M_THEME_CUSTOM => {
                let mut theme = appearance::current();
                theme.preset = appearance::Preset::ALL[id - M_THEME_LIGHT];
                match appearance::save(theme) {
                    Ok(()) => self.appearance_changed(),
                    Err(e) => self.notice(&format!("外观保存失败：{e}")),
                }
            }
            M_CONFIG => {
                let _ = self.cfg.save();
                win::shell_open(&model::config_path().to_string_lossy());
            }
            M_RELOAD => {
                self.cfg = Config::load();
                appearance::reload();
                self.appearance_changed();
                self.dialog_retries = 10;
                self.update_dialog();
                self.middle_apply();
                self.notice("已重读配置")
            }
            M_EXIT => {
                PostMessageW(self.h, WM_CLOSE, 0, 0);
            }
            _ => {}
        }
    }
}
fn copy_wide(dst: &mut [u16], s: &str) {
    for (d, c) in dst.iter_mut().zip(wide(s)) {
        *d = c
    }
}
// Alt+Space is a user-authorized launcher shortcut. Only use a low-level
// keyboard hook if Windows refuses RegisterHotKey (e.g. another launcher
// registered it). Consume strictly the matching Space down/up pair, not Alt,
// any other keyboard input, nor Ctrl/Shift/Win modifier combinations.
unsafe extern "system" fn search_keyboard_hook(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code >= 0 && l != 0 {
        let k = &*(l as *const KBDLLHOOKSTRUCT);
        capture::observe(
            k.vkCode,
            matches!(w as u32, WM_KEYDOWN | WM_SYSKEYDOWN),
            k.time,
        );
        if k.vkCode == VK_SPACE as u32 && capture::FALLBACK.load(Ordering::Relaxed) != 0 {
            let down = w as u32 == WM_KEYDOWN || w as u32 == WM_SYSKEYDOWN;
            let up = w as u32 == WM_KEYUP || w as u32 == WM_SYSKEYUP;
            if up && CONSUMED_SEARCH.swap(0, Ordering::Relaxed) != 0 {
                post(SHOW, 0, 0);
                return 1;
            }
            if down {
                if CONSUMED_SEARCH.load(Ordering::Relaxed) != 0 {
                    return 1;
                }
                let alt = k.flags & LLKHF_ALTDOWN != 0 || GetAsyncKeyState(VK_MENU as i32) < 0;
                let additional = [VK_CONTROL, VK_SHIFT, VK_LWIN, VK_RWIN]
                    .iter()
                    .any(|key| GetAsyncKeyState(*key as i32) < 0);
                if alt && !additional {
                    CONSUMED_SEARCH.store(1, Ordering::Relaxed);
                    return 1;
                }
            }
        }
    }
    CallNextHookEx(null_mut(), code, w, l)
}

unsafe extern "system" fn mouse_hook(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code >= 0 {
        if matches!(
            w as u32,
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_MOUSEWHEEL | WM_XBUTTONDOWN
        ) {
            capture::cancel();
        }
        let mode = MIDDLE.load(Ordering::Relaxed);
        if w as u32 == WM_MBUTTONDOWN
            && mode != 0
            && (mode == 1 || GetAsyncKeyState(VK_CONTROL as i32) < 0)
        {
            CONSUMED.store(1, Ordering::Relaxed);
            post(FAV, 0, 0);
            return 1;
        }
        if w as u32 == WM_MBUTTONUP && CONSUMED.swap(0, Ordering::Relaxed) != 0 {
            return 1;
        }
    }
    CallNextHookEx(null_mut(), code, w, l)
}
unsafe extern "system" fn event_hook(
    _: HWINEVENTHOOK,
    _: u32,
    _: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    post(FOREGROUND, 0, 0)
}
unsafe extern "system" fn overlay_proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_SIZE => {
            let (w, ht) = (l as u16 as i32, (l >> 16) as u16 as i32);
            if w > 0 && ht > 0 {
                let region = CreateRoundRectRgn(0, 0, w + 1, ht + 1, ht / 2, ht / 2);
                if SetWindowRgn(h, region, 1) == 0 {
                    DeleteObject(region as _);
                }
            }
            0
        }
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        WM_LBUTTONUP => {
            if jump::search_hit(h, l as i16 as i32) {
                post(jump_search::OPEN, 0, 0);
            } else {
                post(JUMP, 0, 0);
            }
            0
        }
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            jump::paint(h);
            0
        }
        _ => DefWindowProcW(h, msg, w, l),
    }
}
unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_HOTKEY => {
            with(|a| match w as i32 {
                HID_SEARCH | HID_PRIMARY => a.show(Mode::Search),
                HID_FAV => a.show(Mode::Favorites),
                HID_UIA => a.show(Mode::Controls),
                HID_JUMP => a.jump(),
                _ => {}
            });
            0
        }
        SHOW => {
            with(|a| a.show(Mode::Search));
            0
        }
        FAV => {
            with(|a| a.show(Mode::Favorites));
            0
        }
        UIA => {
            with(|a| a.show(Mode::Controls));
            0
        }
        jump::READY if l != 0 => {
            let (seq, path, recalled) = *Box::from_raw(l as *mut (u64, Option<String>, bool));
            with(|a| {
                if a.dest.seq == seq && !a.dialog.is_null() {
                    a.dest.ready = true;
                    a.dest.path = path;
                    a.dest.recalled = recalled;

                    a.place_button();
                }
            });
            0
        }
        JUMP => {
            with(|a| a.jump());
            0
        }
        jump_search::OPEN => {
            with(|a| {
                if a.cfg.dialog_button && !a.dialog.is_null() && GetForegroundWindow() == a.dialog {
                    jump_search::show(a.dialog, &a.cfg.backend, a.dest.path.clone());
                    if jump_search::open_now() {
                        ShowWindow(a.overlay, SW_HIDE);
                    }
                }
            });
            0
        }
        jump_search::FOUND if l != 0 => {
            jump_search::receive(*Box::from_raw(l as *mut jump_search::Answer));
            0
        }
        jump_search::SELECT if l != 0 => {
            let (t, path) = *Box::from_raw(l as *mut (usize, String));
            let t = t as HWND;
            if jump_search::target() == t
                && (jump_search::hwnd() == GetForegroundWindow() || GetForegroundWindow() == t)
                && IsWindow(t) != 0
                && jump_search::open_now()
            {
                jump_search::close(true);
                with(|a| {
                    if a.dialog == t && GetForegroundWindow() == t {
                        a.jump_to(t, path);
                    } else {
                        a.notice("原文件对话框已失焦，已取消跳转");
                    }
                    a.update_dialog();
                });
            }
            0
        }
        FOREGROUND => {
            with(|a| {
                if !a.dial.picking
                    && IsWindowVisible(a.active()) != 0
                    && !win::own(GetForegroundWindow())
                    && GetForegroundWindow() != a.focus_pending
                {
                    a.hide();
                }
                a.dialog_retries = 10;
                if a.cfg.dialog_button || a.cfg.ctrl_g {
                    a.update_dialog()
                }
            });
            0
        }
        WM_ACTIVATE if w & 0xffff == 0 => {
            post(BLUR, 0, 0);
            0
        }
        BLUR => {
            with(|a| {
                if !a.dial.picking
                    && IsWindowVisible(a.active()) != 0
                    && GetForegroundWindow() != a.active()
                    && GetForegroundWindow() != a.focus_pending
                {
                    a.hide()
                }
            });
            0
        }
        WM_DPICHANGED | WM_DISPLAYCHANGE | WM_SETTINGCHANGE => {
            with(|a| {
                if h == a.active() && IsWindowVisible(h) != 0 {
                    a.fly.close();
                    a.fit()
                }
            });
            0
        }
        WM_ERASEBKGND => 1,
        WM_CTLCOLOREDIT => {
            let p = appearance::palette();
            SetBkColor(w as HDC, p.bg);
            SetTextColor(w as HDC, p.ink);
            SetDCBrushColor(w as HDC, p.bg);
            GetStockObject(DC_BRUSH) as isize
        }
        APPEARANCE_CHANGED => {
            with(|a| a.appearance_changed());
            0
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(h, &mut ps);
            with(|a| {
                if h == a.active() {
                    a.paint(dc)
                }
            });
            EndPaint(h, &ps);
            0
        }
        capture::START => {
            capture::start(w);
            0
        }
        capture::DONE if l != 0 => {
            let reply = *Box::from_raw(l as *mut capture::Reply);
            if GetForegroundWindow() as usize == reply.source {
                with(|a| {
                    if !a.dial.picking && a.cfg.double_ctrl {
                        match reply.result {
                            Ok(board) => {
                                a.selection = board;
                                a.show(Mode::Selection)
                            }
                            Err(e) => a.notice(&e),
                        }
                    }
                })
            }
            0
        }
        ACTIONS => {
            with(|a| a.show_actions());
            0
        }
        dial::PICK => {
            dial::picker();
            0
        }
        WM_DROPFILES => {
            with(|a| a.drop_apps(w as HDROP));
            0
        }
        WM_CAPTURECHANGED => {
            with(|a| {
                if h == a.panel {
                    a.dial.drag = None;
                    a.dial.moving = false;
                    a.redraw();
                }
            });
            0
        }
        WM_LBUTTONDOWN | WM_RBUTTONUP | WM_MOUSEMOVE | WM_LBUTTONUP | WM_MOUSEWHEEL => {
            with(|a| {
                if h == a.active() {
                    a.pointer(msg, w, l)
                }
            });
            0
        }
        ICON_READY => {
            if l == 0 {
                return 0;
            }
            let (path, icon) = *Box::from_raw(l as *mut (String, usize));
            with(|a| a.icon_ready(path, icon));
            0
        }
        WM_TIMER => {
            with(|a| {
                if w == 3 {
                    KillTimer(h, 3);
                    let top = a.active();
                    let previous = std::mem::replace(&mut a.focus_pending, null_mut());
                    if IsWindowVisible(top) != 0 && GetForegroundWindow() == previous {
                        SetForegroundWindow(top);
                    }
                    if GetForegroundWindow() == top {
                        SetFocus(a.edit);
                    } else {
                        a.hide();
                    }
                } else if w == 2 {
                    a.update_dialog()
                }
            });
            0
        }
        WM_COMMAND => {
            let id = w & 0xffff;
            let code = (w >> 16) & 0xffff;
            with(|a| {
                if id == 11 && code == EN_CHANGE as usize && h == a.active() {
                    a.fly.close();
                    a.ui.note.replace(String::new());
                    InvalidateRect(a.edit, null(), 1);
                    if a.mode == Mode::Search {
                        a.ui.enter = false;
                        a.ui.busy = !win::title(a.edit).trim().is_empty();
                        if a.ui.busy {
                            a.refresh();
                        } else {
                            a.gen += 1;
                            a.set_items(vec![]);
                        }
                    } else {
                        a.refresh();
                    }
                } else {
                    a.command(id)
                }
            });
            0
        }
        RECV => {
            if l != 0 {
                let ans = *Box::from_raw(l as *mut Answer);
                with(|a| {
                    if a.mode == Mode::Search && ans.gen == a.gen {
                        a.ui.busy = false;
                        if ans.append {
                            let mut hits = ans.items;
                            steam::remove_duplicate_shortcuts(&a.items, &mut hits);
                            system_folders::append_unique(&mut a.items, hits);
                            a.fit();
                        } else {
                            a.set_items(ans.items);
                        }
                        a.msg(&ans.note);
                        if std::mem::take(&mut a.ui.enter) && GetForegroundWindow() == a.active() {
                            a.run();
                        }
                    }
                })
            }
            0
        }
        SCAN => {
            if l != 0 {
                let (gen, items) = *Box::from_raw(l as *mut (u64, Vec<Item>));
                with(|a| {
                    if a.mode == Mode::Controls && gen == a.gen {
                        a.controls = items;
                        a.refresh();
                        a.msg("按名称筛选可访问控件；并非所有应用都公开控件")
                    }
                })
            }
            0
        }
        NOTICE => {
            if l != 0 {
                let s = *Box::from_raw(l as *mut String);
                with(|a| a.notice(&s));
            }
            0
        }
        TRAY => {
            match l as u32 {
                WM_LBUTTONUP => with(|a| a.show(Mode::Search)),
                WM_RBUTTONUP => with(|a| a.menu()),
                _ => {}
            }
            0
        }
        WM_SYSCOMMAND if w & 0xfff0 == SC_CLOSE as usize => {
            with(|a| a.hide());
            0
        }
        WM_CLOSE => {
            DestroyWindow(h);
            0
        }
        WM_DESTROY if h as usize == MAIN.load(Ordering::Relaxed) => {
            with(|a| {
                if !a.mouse.is_null() {
                    UnhookWindowsHookEx(a.mouse);
                }
                if !a.keyboard.is_null() {
                    UnhookWindowsHookEx(a.keyboard);
                }
                if !a.event.is_null() {
                    UnhookWinEvent(a.event);
                }
                for id in [HID_SEARCH, HID_PRIMARY, HID_FAV, HID_UIA, HID_JUMP] {
                    UnregisterHotKey(h, id);
                }
                let mut n = NOTIFYICONDATAW::default();
                n.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
                n.hWnd = h;
                n.uID = 1;
                Shell_NotifyIconW(NIM_DELETE, &n);
                jump_search::close(false);
                DestroyWindow(a.overlay);
                DestroyWindow(a.fly.hwnd);
                DestroyWindow(a.panel);
            });
            MAIN.store(0, Ordering::Relaxed);
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(h, msg, w, l),
    }
}
fn process_search(rx: mpsc::Receiver<SearchJob>, initial: Config, warm: mpsc::Receiver<()>) {
    // File IPC can take hundreds of milliseconds. Never let it block the next local query.
    let (tx, files) = mpsc::channel::<(u64, String, String, bool)>();
    thread::spawn(move || {
        while let Ok(mut job) = files.recv() {
            while let Ok(new) = files.try_recv() {
                job = new;
            }
            let (gen, backend, term, append) = job;
            let result = win::search_files(&backend, &term);
            let (items, note) = match result {
                Ok(v) => (v, String::new()),
                Err(e) => (vec![], format!("查询失败 · {e}")),
            };
            box_post(
                RECV,
                Answer {
                    gen,
                    items,
                    note,
                    append,
                },
            );
        }
    });
    let apps = model::desktop_apps(&initial);
    // Delay shell COM initialization until the first search surface opens.
    if warm.recv().is_err() {
        return;
    }
    let (extra_tx, extra_rx) = mpsc::channel();
    thread::spawn(move || {
        let _ = extra_tx.send(win::packaged_apps());
    });
    let mut initial_apps = true;
    let mut apps = model::Apps::new(apps);
    let mut old = initial;
    let mut updated = Instant::now();
    let (done, ready) = mpsc::channel();
    let mut rebuilding = false;
    while let Ok(mut j) = rx.recv() {
        while let Ok(next) = rx.try_recv() {
            j = next;
        }
        if let Ok(extra) = extra_rx.try_recv() {
            if initial_apps {
                apps.append(extra);
            }
        }
        if let Ok((cfg, new)) = ready.try_recv() {
            initial_apps = false;
            old = cfg;
            apps = new;
            updated = Instant::now();
            rebuilding = false;
        }
        if !rebuilding
            && (updated.elapsed() > Duration::from_secs(300)
                || old.portable_roots != j.config.portable_roots
                || old.exclude_h_roots != j.config.exclude_h_roots)
        {
            rebuilding = true;
            let cfg = j.config;
            let done = done.clone();
            thread::spawn(move || {
                let new = model::Apps::new(model::catalog(&cfg));
                let _ = done.send((cfg, new));
            });
        }
        let q = j.query.as_str();
        let (mode, term) = match q.split_once(' ') {
            Some((m @ ("w" | "a" | "f"), s)) => (m, s.trim()),
            _ => ("", q),
        };
        let mut out = vec![];
        if mode.is_empty() || mode == "a" {
            out = apps.find(term, if mode == "a" { 60 } else { 18 });
        }
        if mode.is_empty() || mode == "w" {
            let mut windows: Vec<_> = win::windows()
                .into_iter()
                .filter_map(|i| {
                    model::score(&i.name, term)
                        .max(model::score(&i.detail, term))
                        .map(|n| (n, i))
                })
                .collect();
            windows.sort_by_key(|i| std::cmp::Reverse(i.0));
            out.extend(
                windows
                    .into_iter()
                    .take(if mode == "w" { 50 } else { 8 })
                    .map(|(_, i)| i),
            );
            if mode.is_empty() {
                out.sort_by_cached_key(|i| {
                    std::cmp::Reverse(if i.kind == Kind::Window {
                        model::score(&i.name, term)
                            .max(model::score(&i.detail, term))
                            .unwrap_or(0)
                            - 45
                    } else {
                        model::item_score(i, term).unwrap_or(0)
                    })
                });
            }
        }
        let need_files = mode.is_empty() || mode == "f";
        if need_files {
            let mut priority = system_folders::matching(term);
            priority.extend(out);
            out = priority;
        }
        let local = !out.is_empty();
        if local || !need_files {
            box_post(
                RECV,
                Answer {
                    gen: j.gen,
                    items: out,
                    note: String::new(),
                    append: false,
                },
            );
        }
        if need_files {
            let _ = tx.send((j.gen, j.backend, term.to_string(), local));
        }
    }
}
unsafe fn child(parent: HWND, cls: &str, txt: &str, style: u32, id: usize) -> HWND {
    CreateWindowExW(
        0,
        wide(cls).as_ptr(),
        wide(txt).as_ptr(),
        WS_CHILD | WS_VISIBLE | style,
        0,
        0,
        20,
        20,
        parent,
        id as HMENU,
        module(),
        null(),
    )
}
fn report(value: serde_json::Value) {
    let s = value.to_string();
    println!("{}", s);
    if let Ok(p) = std::env::var("LITELAUNCHER_REPORT") {
        let _ = std::fs::write(p, s);
    }
}
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let cfg = Config::load();
    if args.get(1).is_some_and(|s| s == "--probe") {
        let what = args.get(2).map(String::as_str).unwrap_or("");
        let q = args.get(3).map(String::as_str).unwrap_or("notepad4.exe");
        let r = match what {
            "files" => win::search_files(&cfg.backend, q),
            "everything" => everything::search(q, 10),
            "arke" => win::arke_search(q),
            "folders" => jump_search::directories(&cfg.backend, q),
            "apps" => Ok(match_items(&model::catalog(&cfg), q, 20)),
            "windows" => Ok(win::windows()),
            "uia" => Ok(uia::scan(unsafe { GetForegroundWindow() } as usize)),
            _ => Err("invalid probe".into()),
        };
        match r {
            Ok(v) => report(
                serde_json::json!({"ok":true,"count":v.len(),"results":v.iter().take(20).map(|i|serde_json::json!({"name":i.name,"path":i.path,"system_folder":system_folders::is_system(i),"detail":i.detail,"kind":format!("{:?}",i.kind),"steam_icon":steam::icon(&i.path)})).collect::<Vec<_>>()}),
            ),
            Err(e) => report(serde_json::json!({"ok":false,"error":e})),
        };
        return;
    }
    unsafe {
        let old = FindWindowW(wide(CLASS).as_ptr(), null());
        if !old.is_null() {
            let m = match args.get(1).map(String::as_str) {
                Some("--favorites") => FAV,
                Some("--exit") => WM_CLOSE,
                Some("--uia") => UIA,
                Some("--appearance") => WM_COMMAND,
                _ => SHOW,
            };
            PostMessageW(old, m, if m == WM_COMMAND { M_APPEARANCE } else { 0 }, 0);
            return;
        }
        if args.get(1).is_some_and(|s| s == "--exit") {
            return;
        }
        use windows_sys::Win32::UI::HiDpi::*;
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        appearance::reload();
        let cls = wide(CLASS);
        let oc = wide(OVERLAY);
        let mut wc = WNDCLASSW::default();
        wc.hInstance = module();
        let app_icon = LoadIconW(module(), APP_ICON);
        wc.hIcon = if app_icon.is_null() {
            LoadIconW(null_mut(), IDI_APPLICATION)
        } else {
            app_icon
        };
        wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
        wc.style = CS_DROPSHADOW;
        wc.lpfnWndProc = Some(proc);
        wc.lpszClassName = cls.as_ptr();
        RegisterClassW(&wc);
        let pc = wide("LiteLauncher.Favorites");
        wc.lpszClassName = pc.as_ptr();
        RegisterClassW(&wc);
        let fc = wide(actions::CLASS_NAME);
        wc.lpszClassName = fc.as_ptr();
        wc.lpfnWndProc = Some(actions::fly_proc);
        RegisterClassW(&wc);
        wc.style = CS_DROPSHADOW;
        wc.hCursor = LoadCursorW(null_mut(), IDC_HAND);
        wc.lpfnWndProc = Some(overlay_proc);
        wc.lpszClassName = oc.as_ptr();
        RegisterClassW(&wc);
        let owner = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            wide("STATIC").as_ptr(),
            null(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            module(),
            null(),
        );
        let popup = |cls: &[u16]| {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                cls.as_ptr(),
                wide("LiteLauncher").as_ptr(),
                WS_POPUP | WS_CLIPCHILDREN,
                0,
                0,
                1,
                1,
                owner,
                null_mut(),
                module(),
                null(),
            )
        };
        let h = popup(&cls);
        let panel = popup(&pc);
        let fly_hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            fc.as_ptr(),
            wide("LiteLauncher · 操作").as_ptr(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            owner,
            null_mut(),
            module(),
            null(),
        );
        if h.is_null() || panel.is_null() || fly_hwnd.is_null() {
            return;
        }
        MAIN.store(h as usize, Ordering::Relaxed);
        let make_edit = |parent| {
            let e = child(parent, "EDIT", "", ES_AUTOHSCROLL as u32, 11);
            SetWindowSubclass(e, Some(edit_proc), 1, 0);
            e
        };
        let edit = make_edit(h);
        let panel_edit = child(
            panel,
            "EDIT",
            "",
            ES_AUTOHSCROLL as u32 | ES_CENTER as u32,
            15,
        );
        ShowWindow(panel_edit, SW_HIDE);
        DragAcceptFiles(panel, 1);
        let overlay = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            oc.as_ptr(),
            null(),
            WS_POPUP,
            0,
            0,
            200,
            36,
            owner,
            null_mut(),
            module(),
            null(),
        );
        let (tx, rx) = mpsc::channel();
        let initial = cfg.clone();
        let (warm, signal) = mpsc::channel();
        thread::spawn(move || process_search(rx, initial, signal));
        let primary_registered =
            RegisterHotKey(h, HID_PRIMARY, MOD_ALT | MOD_NOREPEAT, VK_SPACE as u32) != 0;
        capture::FALLBACK.store((!primary_registered) as u8, Ordering::Relaxed);
        let keyboard = SetWindowsHookExW(WH_KEYBOARD_LL, Some(search_keyboard_hook), module(), 0);
        let sk = RegisterHotKey(
            h,
            HID_SEARCH,
            MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT,
            VK_F11 as u32,
        ) != 0;
        let fk = RegisterHotKey(
            h,
            HID_FAV,
            MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT,
            VK_F12 as u32,
        ) != 0;
        let uk = RegisterHotKey(
            h,
            HID_UIA,
            MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT,
            VK_F10 as u32,
        ) != 0;
        let event = SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            null_mut(),
            Some(event_hook),
            0,
            0,
            WINEVENT_OUTOFCONTEXT,
        );
        let mut n = NOTIFYICONDATAW::default();
        n.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        n.hWnd = h;
        n.uID = 1;
        n.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        n.uCallbackMessage = TRAY;
        let tray_icon = LoadImageW(
            module(),
            APP_ICON,
            IMAGE_ICON,
            GetSystemMetrics(SM_CXSMICON),
            GetSystemMetrics(SM_CYSMICON),
            LR_SHARED,
        ) as HICON;
        n.hIcon = if tray_icon.is_null() {
            wc.hIcon
        } else {
            tray_icon
        };
        copy_wide(&mut n.szTip, "LiteLauncher · 原生轻量搜索");
        let tray_registered = Shell_NotifyIconW(NIM_ADD, &n) != 0;
        let mut a = App {
            h,
            edit,
            panel,
            panel_edit,
            search_edit: edit,
            ui: Surface::default(),
            fly: actions::Flyout::default(),
            dial: dial::Dial::default(),
            overlay,
            items: Vec::new(),
            controls: Vec::new(),
            cfg,
            mode: Mode::Search,
            selection: Default::default(),
            gen: 0,
            target: null_mut(),
            focus_pending: null_mut(),
            dialog: null_mut(),
            dialog_retries: 0,
            dest: jump::Destination::default(),
            tx,
            warm: Some(warm),
            mouse: null_mut(),
            keyboard,
            primary_registered,
            event,
            ctrl_g_registered: false,
            search_key: sk,
            fav_key: fk,
            uia_key: uk,
        };
        a.fly.hwnd = fly_hwnd;
        a.middle_apply();

        let state = serde_json::json!({"app_icon_loaded":!app_icon.is_null(),"tray_icon_loaded":!tray_icon.is_null(),"tray_registered":tray_registered,"backend":a.cfg.backend,"pid": windows_sys::Win32::System::Threading::GetCurrentProcessId(),"alt_space_registered":a.primary_registered,"alt_space_fallback_hook":!a.primary_registered&&!a.keyboard.is_null(),"double_ctrl":a.cfg.double_ctrl&&!a.keyboard.is_null(),"middle_mouse":a.cfg.middle_mouse,"middle_hook":!a.mouse.is_null(),"fallback_search":a.search_key,"fallback_favorites":a.fav_key,"uia_hotkey":a.uia_key});
        let _ = std::fs::write(
            model::config_path().with_file_name("startup-state.json"),
            state.to_string(),
        );
        if !(a.search_key
            && a.fav_key
            && a.uia_key
            && (a.primary_registered || !a.keyboard.is_null()))
        {
            a.notice("部分试用快捷键冲突，请用托盘图标")
        }
        APP.with(|s| *s.borrow_mut() = Some(a));
        if args.get(1).is_some_and(|s| s == "--favorites") {
            PostMessageW(h, FAV, 0, 0);
        } else if args.get(1).is_some_and(|s| s == "--show") {
            PostMessageW(h, SHOW, 0, 0);
        } else if args.get(1).is_some_and(|s| s == "--uia") {
            PostMessageW(h, UIA, 0, 0);
        } else if args.get(1).is_some_and(|s| s == "--appearance") {
            PostMessageW(h, WM_COMMAND, M_APPEARANCE, 0);
        }
        post(FOREGROUND, 0, 0);
        let mut m = MSG::default();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            if settings::dialog_message(&mut m) {
                continue;
            }
            if m.message == WM_KEYDOWN
                && (m.hwnd == edit || m.hwnd == panel_edit || m.hwnd == panel)
            {
                let key = m.wParam as u16;
                if m.hwnd == edit || m.hwnd == panel_edit {
                    use windows_sys::Win32::UI::Input::Ime::*;
                    let ctx = ImmGetContext(m.hwnd);
                    if !ctx.is_null() {
                        let composing =
                            ImmGetCompositionStringW(ctx, GCS_COMPSTR, null_mut(), 0) > 0;
                        ImmReleaseContext(m.hwnd, ctx);
                        if composing {
                            TranslateMessage(&m);
                            DispatchMessageW(&m);
                            continue;
                        }
                    }
                }
                let ctrl = GetKeyState(VK_CONTROL as i32) < 0;
                if m.hwnd == panel_edit {
                    if key == VK_RETURN || key == VK_ESCAPE {
                        with(|a| a.finish_name(key == VK_RETURN));
                        continue;
                    }
                    if ctrl && key == b'A' as u16 {
                        SendMessageW(panel_edit, 0xb1, 0, -1);
                        continue;
                    }
                    TranslateMessage(&m);
                    DispatchMessageW(&m);
                    continue;
                }
                let mut handled = false;
                with(|a| handled = a.action_key(key, ctrl));
                if handled {
                    continue;
                }
                if m.hwnd == panel {
                    with(|a| a.dial_key(key, ctrl));
                    continue;
                }
                if matches!(key, VK_TAB | VK_ESCAPE) {
                    with(|a| {
                        if a.mode == Mode::Selection && (key == VK_TAB || a.selection.review) {
                            handled = true;
                            a.review()
                        }
                    });
                    if handled {
                        continue;
                    }
                }
                let mut selection_mode = false;
                with(|a| selection_mode = a.mode == Mode::Selection);
                if !selection_mode
                    && (key == VK_APPS
                        || (ctrl && key == b'O' as u16)
                        || (key == VK_F10 && GetKeyState(VK_SHIFT as i32) < 0)
                        || (key == VK_RIGHT
                            && !ctrl
                            && SendMessageW(m.hwnd, 0xb0, 0, 0) as u32
                                == GetWindowTextLengthW(m.hwnd) as u32 * 65537))
                {
                    post(ACTIONS, 0, 0);
                    continue;
                }
                if key == VK_ESCAPE {
                    with(|a| a.hide());
                    continue;
                }
                if key == VK_RETURN {
                    with(|a| a.run());
                    continue;
                }
                if key == VK_UP || key == VK_DOWN || key == VK_PRIOR || key == VK_NEXT {
                    with(|a| a.navigate(key));
                    continue;
                }
                if key == VK_TAB {
                    with(|a| a.command(BTN_FAV));
                    continue;
                }
                if key == b'D' as u16 && GetKeyState(VK_CONTROL as i32) < 0 {
                    with(|a| {
                        if !a.ui.busy {
                            a.pin()
                        }
                    });
                    continue;
                }
                if key == b'A' as u16 && GetKeyState(VK_CONTROL as i32) < 0 {
                    SendMessageW(m.hwnd, 0xb1, 0, -1);
                    continue;
                }
            }
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
}
