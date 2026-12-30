use super::*;
use appearance::{Appearance, Colors, Palette, Preset};
use std::cell::Cell;
use windows_sys::Win32::UI::{Controls::Dialogs::*, HiDpi::*};

const CLASS_NAME: &str = "LiteLauncher.Appearance";
const W: i32 = 784;
const H: i32 = 580;
const FONT: i32 = 101;
const COLOR: i32 = 200;
const APPLY: i32 = 400;
const RESET: i32 = 401;
const CLOSE: i32 = 402;
const OPEN_JSON: i32 = 403;
const REPAINT_TIMER: usize = 20;
const NUMS: [(&str, i32, i32, i32); 11] = [
    ("搜索字号", 14, 32, 1),
    ("结果字号", 11, 24, 1),
    ("次要字号", 9, 18, 1),
    ("搜索字重", 100, 900, 100),
    ("结果字重", 100, 900, 100),
    ("次要字重", 100, 900, 100),
    ("整体缩放", 75, 150, 5),
    ("搜索窗口宽度", 480, 1200, 20),
    ("快速面板宽度", 360, 800, 20),
    ("结果行高", 55, 100, 5),
    ("最大显示行数", 1, 12, 1),
];
const PAGES: [(&str, &str, &str); 4] = [
    ("主题", "\u{e790}", "选一种适合当下的视觉氛围"),
    ("字体", "\u{e8d2}", "独立调整各级文字，保持舒适的阅读节奏"),
    (
        "布局",
        "\u{e8a4}",
        "控制窗口尺寸、列表密度与显示行数（字号独立设置）",
    ),
    ("配色", "\u{e2b1}", "细调每种颜色，编辑后自动切换为自定义"),
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Hit {
    None,
    Nav(usize),
    Theme(Preset),
    FontDrop,
    FontRow(usize),
    FontScroll(i32),
    PickColor(usize),
    Zebra,
    Step(usize, i32),
    Reset,
    Json,
    Close,
    Apply,
}
#[derive(Clone, Copy)]
struct BoxR(i32, i32, i32, i32);
impl BoxR {
    fn inside(self, x: i32, y: i32) -> bool {
        x >= self.0 && x < self.2 && y >= self.1 && y < self.3
    }
    fn inset(self, n: i32) -> Self {
        Self(self.0 + n, self.1 + n, self.2 - n, self.3 - n)
    }
}
thread_local! {
    static WINDOW: Cell<HWND> = const { Cell::new(null_mut()) };
    static SCALE: Cell<i32> = const { Cell::new(96) };
    static PAGE: Cell<usize> = const { Cell::new(0) };
    static PRESET: Cell<Preset> = const { Cell::new(Preset::Light) };
    static ZEBRA: Cell<bool> = const { Cell::new(false) };
    static CUSTOM: RefCell<Colors> = RefCell::new(Colors::default());
    static STATUS: RefCell<String> = const { RefCell::new(String::new()) };
    static DIRTY: Cell<bool> = const { Cell::new(false) };
    static FONTS: Cell<[HFONT;5]> = const { Cell::new([null_mut();5]) };
    static CHANGING: Cell<bool> = const { Cell::new(false) };
    static HOVER: Cell<Hit> = const { Cell::new(Hit::None) };
    static REPAINT_COUNT: Cell<u8> = const { Cell::new(0) };
    static AVAILABLE_FONTS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static FONT_LIST: RefCell<FontList> = RefCell::new(FontList::default());
}
#[derive(Default)]
struct FontList {
    open: bool,
    entries: Vec<String>,
    first: usize,
    selected: usize,
}
const FONT_ROWS: usize = 8;
const FONT_ROW_H: i32 = 30;
const FONT_LIST_BOX: BoxR = BoxR(346, 190, 750, 468);
const FONT_LIST_TOP: i32 = 218;
const FONT_BUTTON: BoxR = BoxR(708, 145, 750, 185);
fn font_open() -> bool {
    FONT_LIST.with(|f| f.borrow().open)
}
fn filter_fonts(names: &[String], query: &str) -> Vec<String> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return names.to_vec();
    }
    let mut result: Vec<_> = names
        .iter()
        .filter(|n| n.to_lowercase().contains(&q))
        .cloned()
        .collect();
    result.sort_by_key(|n| (!n.to_lowercase().starts_with(&q), n.to_lowercase()));
    result
}
unsafe extern "system" fn enum_font(
    lf: *const LOGFONTW,
    _tm: *const TEXTMETRICW,
    _typ: u32,
    l: LPARAM,
) -> i32 {
    if lf.is_null() {
        return 1;
    }
    let name = win::from_wide(&(*lf).lfFaceName);
    if !name.is_empty() && !name.starts_with('@') {
        (*(l as *mut Vec<String>)).push(name);
    }
    1
}
unsafe fn installed_fonts(h: HWND) {
    let dc = GetDC(h);
    let mut lf = LOGFONTW::default();
    lf.lfCharSet = DEFAULT_CHARSET as u8;
    let mut names = Vec::<String>::new();
    EnumFontFamiliesExW(dc, &lf, Some(enum_font), &mut names as *mut _ as LPARAM, 0);
    ReleaseDC(h, dc);
    let current = field(h, FONT);
    if !current.is_empty() {
        names.push(current);
    }
    names.sort_by_key(|n| n.to_lowercase());
    names.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    AVAILABLE_FONTS.with(|n| *n.borrow_mut() = names);
}
unsafe fn show_fonts(h: HWND, filter: bool) {
    if AVAILABLE_FONTS.with(|n| n.borrow().is_empty()) {
        installed_fonts(h);
    }
    let current = field(h, FONT);
    let entries =
        AVAILABLE_FONTS.with(|n| filter_fonts(&n.borrow(), if filter { &current } else { "" }));
    let selected = entries.iter().position(|n| n == &current).unwrap_or(0);
    let first = selected
        .saturating_sub(FONT_ROWS / 2)
        .min(entries.len().saturating_sub(FONT_ROWS));
    FONT_LIST.with(|f| {
        *f.borrow_mut() = FontList {
            open: true,
            entries,
            first,
            selected,
        }
    });
    HOVER.with(|v| v.set(Hit::None));
    update_edits(h);
}
unsafe fn close_fonts(h: HWND) {
    if font_open() {
        FONT_LIST.with(|f| f.borrow_mut().open = false);
        HOVER.with(|v| v.set(Hit::None));
        update_edits(h);
    }
}
unsafe fn select_font(h: HWND, index: usize) {
    let name = FONT_LIST.with(|f| f.borrow().entries.get(index).cloned());
    if let Some(name) = name {
        CHANGING.with(|v| v.set(true));
        set(h, FONT, &name);
        CHANGING.with(|v| v.set(false));
        close_fonts(h);
        changed(h);
    }
}
fn scroll_fonts(amount: i32) {
    FONT_LIST.with(|f| {
        let mut f = f.borrow_mut();
        let last = f.entries.len().saturating_sub(FONT_ROWS);
        f.first = (f.first as i32 + amount).clamp(0, last as i32) as usize;
    });
}
fn move_font(amount: i32) {
    FONT_LIST.with(|f| {
        let mut f = f.borrow_mut();
        if f.entries.is_empty() {
            return;
        }
        f.selected = (f.selected as i32 + amount).clamp(0, f.entries.len() as i32 - 1) as usize;
        if f.selected < f.first {
            f.first = f.selected;
        } else if f.selected >= f.first + FONT_ROWS {
            f.first = f.selected - FONT_ROWS + 1;
        }
    });
}
fn px(v: i32) -> i32 {
    SCALE.with(|s| (v * s.get() + 48) / 96)
}
fn logical(v: i32) -> i32 {
    SCALE.with(|s| (v * 96 + s.get() / 2) / s.get().max(1))
}
fn page() -> usize {
    PAGE.with(Cell::get)
}
fn preset() -> Preset {
    PRESET.with(Cell::get)
}
fn repaint(h: HWND) {
    unsafe {
        InvalidateRect(h, null(), 0);
    }
}
fn message(s: &str) {
    STATUS.with(|v| *v.borrow_mut() = s.to_string());
}
fn changed(h: HWND) {
    DIRTY.with(|v| v.set(true));
    message("有未应用的修改");
    repaint(h);
}
unsafe fn field(h: HWND, id: i32) -> String {
    win::title(GetDlgItem(h, id))
}
unsafe fn set(h: HWND, id: i32, v: &str) {
    SetWindowTextW(GetDlgItem(h, id), wide(v).as_ptr());
}
unsafe fn colors(h: HWND) -> Colors {
    let v: [String; 11] = std::array::from_fn(|i| field(h, COLOR + i as i32));
    Colors::from_values(std::array::from_fn(|i| v[i].trim()))
}
fn valid_colors(c: &Colors) -> bool {
    c.values().iter().all(|v| appearance::color(v).is_some())
}
fn chrome(h: HWND) -> Palette {
    let p = preset();
    let mode = if p == Preset::Custom {
        let bg = unsafe { appearance::color(&field(h, COLOR)).unwrap_or(0xffffff) };
        let brightness =
            ((bg & 255) * 299 + ((bg >> 8) & 255) * 587 + ((bg >> 16) & 255) * 114) / 1000;
        if brightness < 118 {
            Preset::Dark
        } else {
            Preset::Light
        }
    } else {
        p
    };
    Palette::from(&Colors::preset(mode))
}
fn contrast(c: u32) -> u32 {
    let n = ((c & 255) * 299 + ((c >> 8) & 255) * 587 + ((c >> 16) & 255) * 114) / 1000;
    if n > 144 {
        0x18201d
    } else {
        0xffffff
    }
}
unsafe fn set_colors(h: HWND, c: &Colors) {
    CHANGING.with(|v| v.set(true));
    for (i, v) in c.values().iter().enumerate() {
        set(h, COLOR + i as i32, v);
    }
    CHANGING.with(|v| v.set(false));
}
unsafe fn set_values(h: HWND, a: &Appearance) {
    PRESET.with(|v| v.set(a.preset));
    ZEBRA.with(|v| v.set(a.zebra));
    CUSTOM.with(|v| *v.borrow_mut() = a.custom.clone());
    CHANGING.with(|v| v.set(true));
    set(h, FONT, &a.font_family);
    let n = [
        a.search_size,
        a.title_size,
        a.detail_size,
        a.search_weight,
        a.title_weight,
        a.detail_weight,
        a.scale_percent,
        a.search_width,
        a.favorites_width,
        a.row_height,
        a.max_rows,
    ];
    for (i, v) in n.iter().enumerate() {
        set(h, FONT + 1 + i as i32, &v.to_string());
    }
    CHANGING.with(|v| v.set(false));
    set_colors(h, &a.colors());
}
unsafe fn choose(h: HWND, p: Preset) {
    if preset() == p {
        return;
    }
    if preset() == Preset::Custom {
        let c = colors(h);
        if valid_colors(&c) {
            CUSTOM.with(|v| *v.borrow_mut() = c);
        }
    }
    PRESET.with(|v| v.set(p));
    let c = if p == Preset::Custom {
        CUSTOM.with(|v| v.borrow().clone())
    } else {
        Colors::preset(p)
    };
    set_colors(h, &c);
    changed(h);
    update_edits(h);
}
unsafe fn fields(h: HWND) -> Result<Appearance, String> {
    let mut a = appearance::current();
    a.preset = preset();
    a.font_family = field(h, FONT).trim().to_owned();
    if a.font_family.is_empty() || a.font_family.encode_utf16().count() > 31 {
        return Err("请填写有效的字体名称（最多 31 字符）".into());
    }
    let mut v = [0; 11];
    for (i, (label, min, max, _)) in NUMS.iter().enumerate() {
        let Some(n) = field(h, FONT + 1 + i as i32)
            .trim()
            .parse::<i32>()
            .ok()
            .filter(|n| (*min..=*max).contains(n))
        else {
            return Err(format!("{label}：请输入 {min}–{max}"));
        };
        v[i] = n;
    }
    [
        a.search_size,
        a.title_size,
        a.detail_size,
        a.search_weight,
        a.title_weight,
        a.detail_weight,
        a.scale_percent,
        a.search_width,
        a.favorites_width,
        a.row_height,
        a.max_rows,
    ] = v;
    a.zebra = ZEBRA.with(Cell::get);
    let c = colors(h);
    for (i, v) in c.values().iter().enumerate() {
        if appearance::color(v).is_none() {
            return Err(format!("{}：请输入 #RRGGBB 格式", Colors::LABELS[i]));
        }
    }
    a.custom = if a.preset == Preset::Custom {
        c
    } else {
        CUSTOM.with(|v| v.borrow().clone())
    };
    Ok(a)
}
unsafe fn pick_color(h: HWND, i: usize) {
    let mut custom = [0u32; 16];
    let mut cc = CHOOSECOLORW::default();
    cc.lStructSize = std::mem::size_of::<CHOOSECOLORW>() as u32;
    cc.hwndOwner = h;
    cc.rgbResult = appearance::color(&field(h, COLOR + i as i32)).unwrap_or(0);
    cc.lpCustColors = custom.as_mut_ptr();
    cc.Flags = CC_RGBINIT | CC_FULLOPEN;
    if ChooseColorW(&mut cc) != 0 {
        set(h, COLOR + i as i32, &appearance::hex(cc.rgbResult));
    }
}
fn nav(i: usize) -> BoxR {
    let y = 96 + i as i32 * 49;
    BoxR(18, y, 164, y + 42)
}
fn card(i: usize) -> BoxR {
    let x = 200 + (i % 2) as i32 * 282;
    let y = 146 + (i / 2) as i32 * 168;
    BoxR(x, y, x + 266, y + 152)
}
fn color_box(i: usize) -> BoxR {
    let x = 200 + (i / 6) as i32 * 282;
    let y = 141 + (i % 6) as i32 * 57;
    BoxR(x, y + 20, x + 266, y + 54)
}
fn num_box(i: usize) -> BoxR {
    if i < 6 {
        let x = if i < 3 { 346 } else { 592 };
        let y = 236 + (i % 3) as i32 * 62;
        BoxR(x, y, x + 158, y + 38)
    } else {
        let y = 145 + (i - 6) as i32 * 59;
        BoxR(584, y, 750, y + 38)
    }
}
const FONT_BOX: BoxR = BoxR(346, 145, 750, 185);
const ZEBRA_BOX: BoxR = BoxR(200, 452, 750, 503);
const RESET_BOX: BoxR = BoxR(18, 440, 164, 480);
const JSON_BOX: BoxR = BoxR(18, 485, 164, 525);
const TOP_CLOSE: BoxR = BoxR(733, 15, 767, 49);
const CLOSE_BOX: BoxR = BoxR(574, 538, 654, 566);
const APPLY_BOX: BoxR = BoxR(665, 534, 758, 570);

fn hit(p: usize, x: i32, y: i32) -> Hit {
    if p == 1 && FONT_BUTTON.inside(x, y) {
        return Hit::FontDrop;
    }
    if p == 1 && font_open() && FONT_LIST_BOX.inside(x, y) {
        if x >= 730 {
            return Hit::FontScroll(if y < (FONT_LIST_BOX.1 + FONT_LIST_BOX.3) / 2 {
                -4
            } else {
                4
            });
        }
        if y >= FONT_LIST_TOP && y < FONT_LIST_TOP + FONT_ROW_H * FONT_ROWS as i32 {
            let i = ((y - FONT_LIST_TOP) / FONT_ROW_H) as usize;
            return FONT_LIST.with(|f| {
                let f = f.borrow();
                let idx = f.first + i;
                if idx < f.entries.len() {
                    Hit::FontRow(idx)
                } else {
                    Hit::None
                }
            });
        }
        return Hit::None;
    }
    if TOP_CLOSE.inside(x, y) || CLOSE_BOX.inside(x, y) {
        return Hit::Close;
    }
    if APPLY_BOX.inside(x, y) {
        return Hit::Apply;
    }
    if RESET_BOX.inside(x, y) {
        return Hit::Reset;
    }
    if JSON_BOX.inside(x, y) {
        return Hit::Json;
    }
    for i in 0..4 {
        if nav(i).inside(x, y) {
            return Hit::Nav(i);
        }
    }
    match p {
        0 => {
            for i in 0..4 {
                if card(i).inside(x, y) {
                    return Hit::Theme(Preset::ALL[i]);
                }
            }
        }
        1 | 2 => {
            if p == 2 && ZEBRA_BOX.inside(x, y) {
                return Hit::Zebra;
            }
            for i in if p == 1 { 0..6 } else { 6..11 } {
                let r = num_box(i);
                if BoxR(r.0, r.1, r.0 + 34, r.3).inside(x, y) {
                    return Hit::Step(i, -1);
                }
                if BoxR(r.2 - 34, r.1, r.2, r.3).inside(x, y) {
                    return Hit::Step(i, 1);
                }
            }
        }
        3 => {
            for i in 0..11 {
                let r = color_box(i);
                if BoxR(r.2 - 51, r.1, r.2, r.3).inside(x, y) {
                    return Hit::PickColor(i);
                }
            }
        }
        _ => {}
    }
    Hit::None
}
unsafe fn update_edits(h: HWND) {
    let p = page();
    let dropdown = font_open();
    // Native EDIT uses top-aligned text. Center its measured line height within
    // the parent pill so the numeric values, +/- signs and labels share a baseline.
    let dc = GetDC(h);
    let f = FONTS.with(|v| v.get()[2]);
    let old = SelectObject(dc, f as _);
    let mut tm = TEXTMETRICW::default();
    let measured = if GetTextMetricsW(dc, &mut tm) != 0 {
        tm.tmHeight + 2
    } else {
        px(20)
    };
    SelectObject(dc, old);
    ReleaseDC(h, dc);
    let position = |id: i32, r: Option<BoxR>| {
        let e = GetDlgItem(h, id);
        if e.is_null() {
            return;
        }
        if let Some(r) = r {
            let mid = (px(r.1) + px(r.3)) / 2;
            let height = measured.min(px(r.3 - r.1));
            SetWindowPos(
                e,
                null_mut(),
                px(r.0),
                mid - height / 2,
                px(r.2 - r.0),
                height,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            InvalidateRect(e, null(), 1);
        } else {
            ShowWindow(e, SW_HIDE);
        }
    };
    position(
        FONT,
        if p == 1 {
            Some(BoxR(
                FONT_BOX.0 + 12,
                FONT_BOX.1 + 3,
                FONT_BOX.2 - 49,
                FONT_BOX.3 - 3,
            ))
        } else {
            None
        },
    );
    for i in 0..11 {
        let r = num_box(i);
        position(
            FONT + 1 + i as i32,
            if p == 1 && i < 6 && !dropdown || p == 2 && i >= 6 {
                Some(BoxR(r.0 + 35, r.1 + 3, r.2 - 35, r.3 - 3))
            } else {
                None
            },
        );
        let r = color_box(i);
        position(
            COLOR + i as i32,
            if p == 3 {
                Some(BoxR(r.0 + 11, r.1 + 3, r.2 - 61, r.3 - 3))
            } else {
                None
            },
        );
    }
    repaint(h);
}
unsafe fn add_edit(h: HWND, id: i32, numeric: bool, center: bool) {
    let style = WS_CHILD
        | WS_TABSTOP
        | ES_AUTOHSCROLL as u32
        | if numeric { ES_NUMBER as u32 } else { 0 }
        | if center { ES_CENTER as u32 } else { 0 };
    let e = CreateWindowExW(
        0,
        wide("EDIT").as_ptr(),
        null(),
        style,
        0,
        0,
        10,
        10,
        h,
        id as isize as HMENU,
        module(),
        null(),
    );
    FONTS.with(|v| SendMessageW(e, WM_SETFONT, v.get()[2] as usize, 0));
    SendMessageW(
        e,
        0x00c5,
        if numeric {
            5
        } else if id >= COLOR {
            7
        } else {
            31
        },
        0,
    );
}

unsafe fn rect_fill(dc: HDC, r: BoxR, c: u32, round: i32) {
    fill(dc, px(r.0), px(r.1), px(r.2) - 1, px(r.3) - 1, c, px(round));
}
unsafe fn outline(dc: HDC, r: BoxR, b: u32, c: u32, round: i32) {
    rect_fill(dc, r, b, round);
    rect_fill(dc, r.inset(1), c, (round - 2).max(0));
}
unsafe fn label(dc: HDC, f: HFONT, s: &str, r: BoxR, c: u32, flags: u32) {
    text(dc, f, s, px(r.0), px(r.1), px(r.2), px(r.3), c, flags);
}
unsafe fn button(dc: HDC, r: BoxR, s: &str, action: Hit, c: Palette, primary: bool) {
    let fs = FONTS.with(Cell::get);
    let hot = HOVER.with(Cell::get) == action;
    let bg = if primary {
        c.accent
    } else if hot {
        c.selected
    } else {
        c.surface
    };
    rect_fill(dc, r, bg, 13);
    label(
        dc,
        fs[2],
        s,
        r,
        if primary { contrast(bg) } else { c.ink },
        DT_CENTER | DT_END_ELLIPSIS,
    );
}
unsafe fn preview_card(dc: HDC, r: BoxR, c: Palette) {
    let fs = FONTS.with(Cell::get);
    outline(dc, r, c.border, c.bg, 12);
    label(
        dc,
        fs[4],
        "\u{e721}",
        BoxR(r.0 + 9, r.1 + 1, r.0 + 27, r.1 + 24),
        c.accent,
        DT_CENTER,
    );
    label(
        dc,
        fs[3],
        "搜索应用、文件或窗口",
        BoxR(r.0 + 30, r.1 + 2, r.2 - 8, r.1 + 24),
        c.placeholder,
        DT_END_ELLIPSIS,
    );
    rect_fill(
        dc,
        BoxR(r.0 + 7, r.1 + 25, r.2 - 7, r.1 + 46),
        c.selected,
        8,
    );
    rect_fill(
        dc,
        BoxR(r.0 + 13, r.1 + 30, r.0 + 25, r.1 + 42),
        c.accent,
        5,
    );
    label(
        dc,
        fs[3],
        "常用应用",
        BoxR(r.0 + 33, r.1 + 25, r.2 - 8, r.1 + 46),
        c.ink,
        DT_END_ELLIPSIS,
    );
    rect_fill(
        dc,
        BoxR(r.0 + 13, r.1 + 52, r.0 + 25, r.1 + 64),
        c.surface,
        5,
    );
    label(
        dc,
        fs[3],
        "文件与窗口",
        BoxR(r.0 + 33, r.1 + 47, r.2 - 8, r.1 + 69),
        c.muted,
        DT_END_ELLIPSIS,
    );
}
unsafe fn stepper(dc: HDC, h: HWND, i: usize, c: Palette) {
    let fs = FONTS.with(Cell::get);
    let r = num_box(i);
    let focus = GetFocus() == GetDlgItem(h, FONT + 1 + i as i32);
    outline(dc, r, if focus { c.accent } else { c.line }, c.surface, 12);
    let a = BoxR(r.0 + 4, r.1 + 4, r.0 + 33, r.3 - 4);
    let b = BoxR(r.2 - 33, r.1 + 4, r.2 - 4, r.3 - 4);
    if HOVER.with(Cell::get) == Hit::Step(i, -1) {
        rect_fill(dc, a, c.selected, 9);
    }
    if HOVER.with(Cell::get) == Hit::Step(i, 1) {
        rect_fill(dc, b, c.selected, 9);
    }
    label(dc, fs[0], "−", a, c.muted, DT_CENTER);
    label(dc, fs[0], "+", b, c.accent, DT_CENTER);
}
unsafe fn paint_font_list(dc: HDC, c: Palette) {
    if !font_open() {
        return;
    }
    let fs = FONTS.with(Cell::get);
    let r = FONT_LIST_BOX;
    outline(dc, r, c.border, c.bg, 14);
    FONT_LIST.with(|list| {
        let list = list.borrow();
        label(
            dc,
            fs[3],
            &format!("已安装字体  ·  {} 项", list.entries.len()),
            BoxR(r.0 + 13, r.1 + 2, r.2 - 20, r.1 + 27),
            c.muted,
            DT_END_ELLIPSIS,
        );
        if list.entries.is_empty() {
            label(
                dc,
                fs[2],
                "没有匹配字体",
                BoxR(r.0 + 12, FONT_LIST_TOP, r.2 - 12, r.3 - 5),
                c.muted,
                DT_CENTER,
            );
            return;
        }
        for (i, n) in list
            .entries
            .iter()
            .enumerate()
            .skip(list.first)
            .take(FONT_ROWS)
        {
            let y = FONT_LIST_TOP + (i - list.first) as i32 * FONT_ROW_H;
            let row = BoxR(r.0 + 7, y, r.2 - 21, y + FONT_ROW_H - 2);
            let selected = i == list.selected;
            if selected || HOVER.with(Cell::get) == Hit::FontRow(i) {
                rect_fill(dc, row, c.selected, 8);
            }
            label(
                dc,
                fs[2],
                n,
                BoxR(row.0 + 9, row.1, row.2 - 8, row.3),
                if selected { c.accent } else { c.ink },
                DT_END_ELLIPSIS,
            );
        }
        let track = FONT_ROWS as i32 * FONT_ROW_H;
        if list.entries.len() > FONT_ROWS {
            let thumb = (track * FONT_ROWS as i32 / list.entries.len() as i32).max(19);
            let y = FONT_LIST_TOP
                + (track - thumb) * list.first as i32 / (list.entries.len() - FONT_ROWS) as i32;
            rect_fill(
                dc,
                BoxR(r.2 - 12, FONT_LIST_TOP, r.2 - 6, FONT_LIST_TOP + track),
                c.surface,
                6,
            );
            rect_fill(dc, BoxR(r.2 - 12, y, r.2 - 6, y + thumb), c.scroll, 6);
        }
    });
}
unsafe fn paint_panel(h: HWND, target: HDC) {
    let c = chrome(h);
    let fs = FONTS.with(Cell::get);
    let w = px(W);
    let ht = px(H);
    let dc = CreateCompatibleDC(target);
    let bmp = CreateCompatibleBitmap(target, w, ht);
    let old = SelectObject(dc, bmp as _);
    SetBkMode(dc, TRANSPARENT as _);
    rect_fill(dc, BoxR(0, 0, W, H), c.border, 22);
    rect_fill(dc, BoxR(1, 1, W - 1, H - 1), c.bg, 20);
    rect_fill(dc, BoxR(1, 1, 180, H - 1), c.surface, 20);
    // Square off only the inner sidebar edge. The outside retains the launcher radius.
    rect_fill(dc, BoxR(154, 1, 180, H - 1), c.surface, 0);
    rect_fill(dc, BoxR(180, 28, 181, H - 28), c.line, 0);
    let app_icon = LoadIconW(module(), APP_ICON);
    if !app_icon.is_null() {
        DrawIconEx(
            dc,
            px(22),
            px(24),
            app_icon,
            px(34),
            px(34),
            0,
            null_mut(),
            DI_NORMAL,
        );
    }
    label(
        dc,
        fs[1],
        "外观设置",
        BoxR(66, 19, 166, 48),
        c.ink,
        DT_END_ELLIPSIS,
    );
    label(
        dc,
        fs[3],
        "LiteLauncher",
        BoxR(66, 46, 166, 65),
        c.muted,
        DT_END_ELLIPSIS,
    );
    let p = page();
    for i in 0..4 {
        let r = nav(i);
        let sel = p == i;
        if sel || HOVER.with(Cell::get) == Hit::Nav(i) {
            rect_fill(dc, r, c.selected, 13);
        }
        if sel {
            rect_fill(dc, BoxR(r.0 + 4, r.1 + 10, r.0 + 7, r.3 - 10), c.accent, 4);
        }
        label(
            dc,
            fs[4],
            PAGES[i].1,
            BoxR(r.0 + 14, r.1, r.0 + 40, r.3),
            if sel { c.accent } else { c.muted },
            DT_CENTER,
        );
        label(
            dc,
            fs[2],
            PAGES[i].0,
            BoxR(r.0 + 46, r.1, r.2 - 7, r.3),
            if sel { c.accent } else { c.ink },
            DT_END_ELLIPSIS,
        );
    }
    for (r, s, id, ic) in [
        (RESET_BOX, "恢复默认", Hit::Reset, "\u{e777}"),
        (JSON_BOX, "JSON 配置", Hit::Json, "\u{e943}"),
    ] {
        if HOVER.with(Cell::get) == id {
            rect_fill(dc, r, c.selected, 12);
        }
        label(
            dc,
            fs[4],
            ic,
            BoxR(r.0 + 8, r.1, r.0 + 36, r.3),
            c.muted,
            DT_CENTER,
        );
        label(
            dc,
            fs[3],
            s,
            BoxR(r.0 + 40, r.1, r.2 - 4, r.3),
            c.muted,
            DT_END_ELLIPSIS,
        );
    }
    label(
        dc,
        fs[3],
        "本地 · 无需重启",
        BoxR(25, 543, 164, 566),
        c.muted,
        DT_END_ELLIPSIS,
    );
    label(
        dc,
        fs[0],
        PAGES[p].0,
        BoxR(200, 26, 700, 65),
        c.ink,
        DT_END_ELLIPSIS,
    );
    label(
        dc,
        fs[2],
        PAGES[p].2,
        BoxR(200, 73, 750, 104),
        c.muted,
        DT_END_ELLIPSIS,
    );
    if HOVER.with(Cell::get) == Hit::Close {
        rect_fill(dc, TOP_CLOSE, c.selected, 10);
    }
    label(dc, fs[4], "\u{e711}", TOP_CLOSE, c.muted, DT_CENTER);
    rect_fill(dc, BoxR(200, 116, 750, 117), c.line, 0);
    match p {
        0 => {
            let names = [
                ("浅色", "干净明亮"),
                ("深色", "石墨蓝灰"),
                ("羊皮纸", "柔和暖调"),
                ("自定义", "我的配色"),
            ];
            for i in 0..4 {
                let r = card(i);
                let mode = Preset::ALL[i];
                let sel = preset() == mode;
                let hot = HOVER.with(Cell::get) == Hit::Theme(mode);
                let custom = if preset() == Preset::Custom {
                    colors(h)
                } else {
                    CUSTOM.with(|v| v.borrow().clone())
                };
                let pc = Palette::from(&if mode == Preset::Custom {
                    custom
                } else {
                    Colors::preset(mode)
                });
                outline(
                    dc,
                    r,
                    if sel {
                        c.accent
                    } else if hot {
                        c.border
                    } else {
                        c.line
                    },
                    if sel || hot { c.surface } else { c.bg },
                    18,
                );
                if sel {
                    outline(dc, r.inset(1), c.accent, c.surface, 16);
                }
                label(
                    dc,
                    fs[1],
                    names[i].0,
                    BoxR(r.0 + 16, r.1 + 9, r.2 - 50, r.1 + 38),
                    c.ink,
                    DT_END_ELLIPSIS,
                );
                label(
                    dc,
                    fs[3],
                    names[i].1,
                    BoxR(r.0 + 16, r.1 + 36, r.2 - 40, r.1 + 55),
                    c.muted,
                    DT_END_ELLIPSIS,
                );
                if sel {
                    rect_fill(
                        dc,
                        BoxR(r.2 - 32, r.1 + 14, r.2 - 12, r.1 + 34),
                        c.accent,
                        20,
                    );
                    label(
                        dc,
                        fs[4],
                        "\u{e73e}",
                        BoxR(r.2 - 32, r.1 + 14, r.2 - 12, r.1 + 34),
                        contrast(c.accent),
                        DT_CENTER,
                    );
                }
                preview_card(dc, BoxR(r.0 + 14, r.1 + 64, r.2 - 14, r.3 - 12), pc);
            }
            label(
                dc,
                fs[3],
                "点击卡片选择配色，字体与布局设置会保留。",
                BoxR(200, 483, 750, 515),
                c.muted,
                DT_END_ELLIPSIS,
            );
        }
        1 => {
            label(
                dc,
                fs[1],
                "字体名称",
                BoxR(200, 145, 341, 185),
                c.ink,
                DT_END_ELLIPSIS,
            );
            outline(
                dc,
                FONT_BOX,
                if GetFocus() == GetDlgItem(h, FONT) || font_open() {
                    c.accent
                } else {
                    c.line
                },
                c.surface,
                12,
            );
            let arrow = FONT_BUTTON.inset(4);
            if HOVER.with(Cell::get) == Hit::FontDrop || font_open() {
                rect_fill(dc, arrow, c.selected, 9);
            }
            label(
                dc,
                fs[4],
                if font_open() { "\u{e70e}" } else { "\u{e70d}" },
                arrow,
                c.accent,
                DT_CENTER,
            );
            label(
                dc,
                fs[3],
                "输入文字筛选，或展开选择已安装字体",
                BoxR(346, 186, 750, 204),
                c.muted,
                DT_END_ELLIPSIS,
            );
            label(
                dc,
                fs[3],
                "文本级别",
                BoxR(200, 205, 335, 229),
                c.muted,
                DT_END_ELLIPSIS,
            );
            label(
                dc,
                fs[3],
                "字号  /  px",
                BoxR(346, 205, 504, 229),
                c.muted,
                DT_CENTER,
            );
            label(
                dc,
                fs[3],
                "字重  /  100–900",
                BoxR(592, 205, 750, 229),
                c.muted,
                DT_CENTER,
            );
            for (i, n) in ["搜索框", "结果标题", "次要信息"].iter().enumerate() {
                let y = 236 + i as i32 * 62;
                label(
                    dc,
                    fs[2],
                    n,
                    BoxR(200, y, 341, y + 38),
                    c.ink,
                    DT_END_ELLIPSIS,
                );
                stepper(dc, h, i, c);
                stepper(dc, h, i + 3, c);
            }
            let pr = BoxR(200, 430, 750, 512);
            let pc = Palette::from(&colors(h));
            outline(dc, pr, pc.border, pc.bg, 14);
            rect_fill(dc, BoxR(210, 467, 740, 504), pc.selected, 9);
            let face = field(h, FONT);
            let n = |i: usize| field(h, FONT + 1 + i as i32).parse::<i32>().unwrap_or(15);
            let ff = font(px(n(0).clamp(14, 32)), n(3).clamp(100, 900), &face);
            let ft = font(px(n(1).clamp(11, 24)), n(4).clamp(100, 900), &face);
            let fd = font(px(n(2).clamp(9, 18)), n(5).clamp(100, 900), &face);
            label(
                dc,
                ff,
                "搜索应用、文件或窗口",
                BoxR(219, 433, 740, 465),
                pc.placeholder,
                DT_END_ELLIPSIS,
            );
            label(
                dc,
                ft,
                "示例应用",
                BoxR(220, 468, 456, 504),
                pc.ink,
                DT_END_ELLIPSIS,
            );
            label(
                dc,
                fd,
                "字体效果实时预览",
                BoxR(460, 468, 730, 504),
                pc.muted,
                DT_RIGHT | DT_END_ELLIPSIS,
            );
            for f in [ff, ft, fd] {
                if !f.is_null() {
                    DeleteObject(f as _);
                }
            }
            paint_font_list(dc, c);
        }
        2 => {
            for i in 6..11 {
                let r = num_box(i);
                let (n, min, max, _) = NUMS[i];
                label(
                    dc,
                    fs[1],
                    n,
                    BoxR(200, r.1, 460, r.1 + 23),
                    c.ink,
                    DT_END_ELLIPSIS,
                );
                let unit = if i == 6 {
                    "%"
                } else if i == 10 {
                    "行"
                } else {
                    "px"
                };
                label(
                    dc,
                    fs[3],
                    &format!("{min} – {max} {unit}"),
                    BoxR(200, r.1 + 24, 460, r.3 + 4),
                    c.muted,
                    DT_END_ELLIPSIS,
                );
                stepper(dc, h, i, c);
                rect_fill(dc, BoxR(200, r.3 + 9, 750, r.3 + 10), c.line, 0);
            }
            let checked = ZEBRA.with(Cell::get);
            if HOVER.with(Cell::get) == Hit::Zebra {
                rect_fill(dc, ZEBRA_BOX, c.surface, 12);
            }
            label(
                dc,
                fs[1],
                "隔行底色",
                BoxR(208, 452, 550, 476),
                c.ink,
                DT_END_ELLIPSIS,
            );
            label(
                dc,
                fs[3],
                "结果列表交替显示两种背景色",
                BoxR(208, 477, 550, 502),
                c.muted,
                DT_END_ELLIPSIS,
            );
            let sw = BoxR(704, 464, 746, 488);
            rect_fill(dc, sw, if checked { c.accent } else { c.scroll }, 24);
            let x = if checked { sw.2 - 20 } else { sw.0 + 3 };
            rect_fill(dc, BoxR(x, sw.1 + 3, x + 17, sw.3 - 3), 0xffffff, 18);
        }
        3 => {
            for i in 0..11 {
                let r = color_box(i);
                let v = field(h, COLOR + i as i32);
                label(
                    dc,
                    fs[3],
                    Colors::LABELS[i],
                    BoxR(r.0, r.1 - 21, r.2, r.1 - 1),
                    c.muted,
                    DT_END_ELLIPSIS,
                );
                outline(
                    dc,
                    r,
                    if GetFocus() == GetDlgItem(h, COLOR + i as i32) {
                        c.accent
                    } else {
                        c.line
                    },
                    c.surface,
                    11,
                );
                let sw = BoxR(r.2 - 43, r.1 + 5, r.2 - 6, r.3 - 5);
                let value = appearance::color(&v).unwrap_or(c.bg);
                outline(
                    dc,
                    sw,
                    if HOVER.with(Cell::get) == Hit::PickColor(i) {
                        c.accent
                    } else {
                        c.border
                    },
                    value,
                    8,
                );
                if HOVER.with(Cell::get) == Hit::PickColor(i) {
                    label(dc, fs[4], "\u{e790}", sw, contrast(value), DT_CENTER);
                }
            }
            label(
                dc,
                fs[3],
                "输入 HEX 色值，或点击色块打开取色器。",
                BoxR(200, 489, 750, 515),
                c.muted,
                DT_END_ELLIPSIS,
            );
        }
        _ => {}
    }
    rect_fill(dc, BoxR(200, 522, 750, 523), c.line, 0);
    let dirty = DIRTY.with(Cell::get);
    rect_fill(
        dc,
        BoxR(202, 548, 210, 556),
        if dirty { c.accent } else { c.scroll },
        8,
    );
    STATUS.with(|v| {
        let v = v.borrow();
        label(
            dc,
            fs[3],
            if v.is_empty() { "已应用" } else { &v },
            BoxR(218, 533, 564, 570),
            c.muted,
            DT_END_ELLIPSIS,
        );
    });
    button(dc, CLOSE_BOX, "关闭", Hit::Close, c, false);
    button(dc, APPLY_BOX, "应用", Hit::Apply, c, true);
    BitBlt(target, 0, 0, w, ht, dc, 0, 0, SRCCOPY);
    SelectObject(dc, old);
    DeleteObject(bmp as _);
    DeleteDC(dc);
}
unsafe fn action(h: HWND, id: Hit) {
    if font_open() && !matches!(id, Hit::FontDrop | Hit::FontRow(_) | Hit::FontScroll(_)) {
        close_fonts(h);
        // A click outside a dropped list dismisses it; do not change a covered control.
        if matches!(id, Hit::Step(..) | Hit::None) {
            return;
        }
    }
    match id {
        Hit::FontDrop => {
            if font_open() {
                close_fonts(h);
            } else {
                show_fonts(h, false);
                let e = GetDlgItem(h, FONT);
                SetFocus(e);
                SendMessageW(e, 0x00b1, 0, -1);
            }
        }
        Hit::FontRow(i) => select_font(h, i),
        Hit::FontScroll(amount) => {
            scroll_fonts(amount);
            HOVER.with(|v| v.set(Hit::None));
            repaint(h);
        }

        Hit::Nav(i) => {
            SetFocus(h);
            PAGE.with(|v| v.set(i));
            HOVER.with(|v| v.set(Hit::None));
            update_edits(h);
        }
        Hit::Theme(p) => choose(h, p),
        Hit::PickColor(i) => pick_color(h, i),
        Hit::Zebra => {
            ZEBRA.with(|v| v.set(!v.get()));
            changed(h);
        }
        Hit::Step(i, d) => {
            let (_, lo, hi, step) = NUMS[i];
            let v = field(h, FONT + 1 + i as i32)
                .parse::<i32>()
                .unwrap_or(lo)
                .saturating_add(d * step)
                .clamp(lo, hi);
            set(h, FONT + 1 + i as i32, &v.to_string());
        }
        Hit::Reset => {
            set_values(h, &Appearance::default());
            changed(h);
            message("已恢复默认预览，请点击应用");
            update_edits(h);
        }
        Hit::Json => {
            if !appearance::path().exists() {
                let _ = appearance::save(appearance::current());
            }
            win::shell_open(&appearance::path().to_string_lossy());
        }
        Hit::Apply => {
            match fields(h).and_then(|a| appearance::save(a).map_err(|e| e.to_string())) {
                Ok(()) => {
                    set_values(h, &appearance::current());
                    DIRTY.with(|v| v.set(false));
                    message("已应用 · Alt+Space 查看效果");
                    post(APPEARANCE_CHANGED, 0, 0);
                    update_edits(h);
                }
                Err(e) => {
                    message(&e);
                    repaint(h);
                }
            }
        }
        Hit::Close => {
            DestroyWindow(h);
        }
        Hit::None => {}
    }
}
unsafe extern "system" fn proc_settings(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_NCHITTEST => {
            let mut pt = POINT {
                x: l as i16 as i32,
                y: (l >> 16) as i16 as i32,
            };
            ScreenToClient(h, &mut pt);
            if pt.y < px(65) && pt.x < px(720) {
                HTCAPTION as isize
            } else {
                HTCLIENT as isize
            }
        }
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(h, &mut ps);
            if !GetDlgItem(h, FONT).is_null() {
                paint_panel(h, dc);
            }
            EndPaint(h, &ps);
            0
        }
        WM_CTLCOLOREDIT => {
            let c = chrome(h);
            SetBkColor(w as HDC, c.surface);
            SetTextColor(w as HDC, c.ink);
            SetDCBrushColor(w as HDC, c.surface);
            GetStockObject(DC_BRUSH) as isize
        }
        WM_MOUSEMOVE => {
            let now = hit(
                page(),
                logical(l as i16 as i32),
                logical((l >> 16) as i16 as i32),
            );
            HOVER.with(|v| {
                if v.replace(now) != now {
                    repaint(h);
                }
            });
            SetCursor(LoadCursorW(
                null_mut(),
                if now == Hit::None {
                    IDC_ARROW
                } else {
                    IDC_HAND
                },
            ));
            0
        }
        WM_LBUTTONUP => {
            let x = logical(l as i16 as i32);
            let y = logical((l >> 16) as i16 as i32);
            let id = hit(page(), x, y);
            if !(font_open() && FONT_LIST_BOX.inside(x, y) && id == Hit::None) {
                action(h, id);
            }
            0
        }
        WM_MOUSEWHEEL if font_open() => {
            let n = (w >> 16) as i16;
            scroll_fonts(if n > 0 { -3 } else { 3 });
            HOVER.with(|v| v.set(Hit::None));
            repaint(h);
            0
        }
        WM_TIMER if w == REPAINT_TIMER => {
            RedrawWindow(
                h,
                null(),
                null_mut(),
                RDW_INVALIDATE | RDW_ALLCHILDREN | RDW_UPDATENOW | RDW_FRAME,
            );
            REPAINT_COUNT.with(|v| {
                let n = v.get() + 1;
                v.set(n);
                if n >= 3 {
                    KillTimer(h, REPAINT_TIMER);
                }
            });
            0
        }
        WM_COMMAND => {
            let id = (w & 0xffff) as i32;
            let code = (w >> 16) & 0xffff;
            if id == APPLY || id == IDOK {
                action(h, Hit::Apply);
            } else if id == CLOSE || id == IDCANCEL {
                action(h, Hit::Close);
            } else if id == RESET {
                action(h, Hit::Reset);
            } else if id == OPEN_JSON {
                action(h, Hit::Json);
            } else if code == EN_CHANGE as usize && !CHANGING.with(Cell::get) {
                if (COLOR..COLOR + 11).contains(&id) {
                    PRESET.with(|v| v.set(Preset::Custom));
                }
                if id == FONT && page() == 1 {
                    show_fonts(h, true);
                }
                changed(h);
            } else if code == EN_SETFOCUS as usize || code == EN_KILLFOCUS as usize {
                repaint(h);
            }
            0
        }
        WM_CLOSE => {
            DestroyWindow(h);
            0
        }
        WM_DESTROY => {
            WINDOW.with(|v| v.set(null_mut()));
            FONTS.with(|v| {
                for f in v.replace([null_mut(); 5]) {
                    if !f.is_null() {
                        DeleteObject(f as _);
                    }
                }
            });
            0
        }
        _ => DefWindowProcW(h, msg, w, l),
    }
}
pub unsafe fn dialog_message(m: &mut MSG) -> bool {
    let h = WINDOW.with(Cell::get);
    if h.is_null() || (m.hwnd != h && IsChild(h, m.hwnd) == 0) {
        return false;
    }
    if m.message == WM_MOUSEWHEEL && font_open() {
        scroll_fonts(if (m.wParam >> 16) as i16 > 0 { -3 } else { 3 });
        repaint(h);
        return true;
    }
    if m.message == WM_KEYDOWN {
        let key = m.wParam as u16;
        let ctrl = GetKeyState(VK_CONTROL as i32) < 0;
        if font_open() {
            match key {
                VK_UP | VK_DOWN | VK_PRIOR | VK_NEXT => {
                    move_font(match key {
                        VK_UP => -1,
                        VK_DOWN => 1,
                        VK_PRIOR => -(FONT_ROWS as i32),
                        _ => FONT_ROWS as i32,
                    });
                    repaint(h);
                    return true;
                }
                VK_RETURN if !ctrl => {
                    let i = FONT_LIST.with(|f| f.borrow().selected);
                    select_font(h, i);
                    return true;
                }
                VK_ESCAPE | VK_TAB => {
                    close_fonts(h);
                    if key == VK_ESCAPE {
                        return true;
                    }
                }
                _ => {}
            }
        } else if page() == 1 && GetFocus() == GetDlgItem(h, FONT) && key == VK_DOWN {
            show_fonts(h, false);
            return true;
        }
        if key == VK_ESCAPE {
            DestroyWindow(h);
            return true;
        }
        if ctrl && key == b'S' as u16 || key == VK_RETURN {
            action(h, Hit::Apply);
            return true;
        }
        if ctrl && (49..=52).contains(&key) {
            action(h, Hit::Nav((key - 49) as usize));
            return true;
        }
    }
    IsDialogMessageW(h, m) != 0
}
pub unsafe fn open(owner: HWND) {
    let old = WINDOW.with(Cell::get);
    if !old.is_null() {
        ShowWindow(old, SW_SHOW);
        SetForegroundWindow(old);
        return;
    }
    let cls = wide(CLASS_NAME);
    let mut wc = WNDCLASSW::default();
    wc.hInstance = module();
    wc.lpfnWndProc = Some(proc_settings);
    wc.style = CS_DROPSHADOW;
    wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
    wc.hIcon = LoadIconW(module(), APP_ICON);
    wc.lpszClassName = cls.as_ptr();
    RegisterClassW(&wc);
    let mon = MonitorFromPoint(win::cursor(), MONITOR_DEFAULTTONEAREST);
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if GetMonitorInfoW(mon, &mut mi) == 0 {
        return;
    }
    let (mut dx, mut dy) = (96, 96);
    GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
    let r = mi.rcWork;
    let dpi = (dx as i32)
        .min(((r.right - r.left - 40) * 96 / W).max(72))
        .min(((r.bottom - r.top - 40) * 96 / H).max(72));
    FONT_LIST.with(|f| *f.borrow_mut() = FontList::default());
    AVAILABLE_FONTS.with(|f| f.borrow_mut().clear());
    SCALE.with(|s| s.set(dpi));
    PAGE.with(|s| s.set(0));
    HOVER.with(|s| s.set(Hit::None));
    DIRTY.with(|s| s.set(false));
    message("");
    let (w, ht) = (px(W), px(H));
    let h = CreateWindowExW(
        WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_CONTROLPARENT | WS_EX_COMPOSITED,
        cls.as_ptr(),
        wide("LiteLauncher · 外观设置").as_ptr(),
        WS_POPUP | WS_CLIPCHILDREN,
        r.left + (r.right - r.left - w) / 2,
        r.top + (r.bottom - r.top - ht) / 2,
        w,
        ht,
        owner,
        null_mut(),
        module(),
        null(),
    );
    if h.is_null() {
        return;
    }
    let region = CreateRoundRectRgn(0, 0, w + 1, ht + 1, px(22), px(22));
    if SetWindowRgn(h, region, 0) == 0 {
        DeleteObject(region as _);
    }
    WINDOW.with(|v| v.set(h));
    FONTS.with(|v| {
        v.set([
            font(px(25), 600, "Microsoft YaHei UI"),
            font(px(16), 600, "Microsoft YaHei UI"),
            font(px(15), 400, "Microsoft YaHei UI"),
            font(px(12), 400, "Microsoft YaHei UI"),
            font(px(15), 400, "Segoe MDL2 Assets"),
        ])
    });
    add_edit(h, FONT, false, false);
    for i in 0..11 {
        add_edit(h, FONT + 1 + i, true, true);
        add_edit(h, COLOR + i, false, false);
    }
    set_values(h, &appearance::current());
    DIRTY.with(|v| v.set(false));
    message("");
    update_edits(h);
    ShowWindow(h, SW_SHOW);
    SetForegroundWindow(h);
    SetFocus(h);
    RedrawWindow(
        h,
        null(),
        null_mut(),
        RDW_INVALIDATE | RDW_ALLCHILDREN | RDW_UPDATENOW,
    );
    REPAINT_COUNT.with(|c| c.set(0));
    SetTimer(h, REPAINT_TIMER, 120, None);
}
#[test]
fn settings_hit_targets() {
    assert_eq!(hit(0, 215, 160), Hit::Theme(Preset::Light));
    assert_eq!(hit(0, 500, 160), Hit::Theme(Preset::Dark));
    assert_eq!(hit(0, 215, 330), Hit::Theme(Preset::Parchment));
    assert_eq!(hit(1, 350, 248), Hit::Step(0, -1));
    assert_eq!(hit(2, 730, 477), Hit::Zebra);
    assert_eq!(hit(3, 447, 176), Hit::PickColor(0));
    assert_eq!(hit(0, 705, 550), Hit::Apply);
}

#[test]
fn font_list_filters_and_orders() {
    let names = vec![
        "Microsoft YaHei UI".to_string(),
        "Cascadia Code".to_string(),
        "Code New Roman".to_string(),
        "寒蝉德黑体".to_string(),
    ];
    assert_eq!(
        filter_fonts(&names, "code"),
        vec!["Code New Roman", "Cascadia Code"]
    );
    assert_eq!(filter_fonts(&names, "寒蝉"), vec!["寒蝉德黑体"]);
    assert_eq!(filter_fonts(&names, " "), names);
    assert!(filter_fonts(&names, "notinstalled").is_empty());
    assert_eq!(hit(1, 730, 163), Hit::FontDrop);
}
