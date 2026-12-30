use serde::{Deserialize, Serialize};
use std::{cell::RefCell, fs, path::PathBuf};
use windows_sys::Win32::Storage::FileSystem::{
    MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Preset {
    #[default]
    Light,
    Dark,
    Parchment,
    Custom,
}
impl Preset {
    pub const ALL: [Self; 4] = [Self::Light, Self::Dark, Self::Parchment, Self::Custom];
    pub fn index(self) -> usize {
        Self::ALL.iter().position(|p| *p == self).unwrap_or(0)
    }
}

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Colors {
    pub background: String,
    pub foreground: String,
    pub muted: String,
    pub accent: String,
    pub selection: String,
    pub alternate: String,
    pub border: String,
    pub divider: String,
    pub surface: String,
    pub placeholder: String,
    pub scrollbar: String,
}
impl Colors {
    pub const LABELS: [&'static str; 11] = [
        "背景",
        "正文",
        "次要文字",
        "强调色",
        "选中背景",
        "交错背景",
        "外框",
        "分隔线",
        "次级背景",
        "占位提示",
        "滚动条",
    ];
    pub fn values(&self) -> [&str; 11] {
        [
            &self.background,
            &self.foreground,
            &self.muted,
            &self.accent,
            &self.selection,
            &self.alternate,
            &self.border,
            &self.divider,
            &self.surface,
            &self.placeholder,
            &self.scrollbar,
        ]
    }
    pub fn from_values(v: [&str; 11]) -> Self {
        let [background, foreground, muted, accent, selection, alternate, border, divider, surface, placeholder, scrollbar] =
            v.map(str::to_owned);
        Self {
            background,
            foreground,
            muted,
            accent,
            selection,
            alternate,
            border,
            divider,
            surface,
            placeholder,
            scrollbar,
        }
    }
    pub fn preset(p: Preset) -> Self {
        match p {
            Preset::Dark => Self::from_values([
                "#24272C", "#E8EAF0", "#AAB2BF", "#8CB7F1", "#35475C", "#292D34", "#41464E",
                "#363B44", "#30353D", "#929DAA", "#5B6574",
            ]),
            Preset::Parchment => Self::from_values([
                "#F5ECD9", "#493D30", "#857766", "#94623F", "#E8D7B8", "#EFE3CB", "#CBB99B",
                "#DFD0B4", "#EFE1C5", "#95836C", "#B7A384",
            ]),
            _ => Self::from_values([
                "#FFFFFF", "#192430", "#68798C", "#2D60C4", "#E9F3FF", "#F6F8FB", "#C6CFD9",
                "#E5EBF2", "#F3F6FA", "#8795A4", "#C1CDDA",
            ]),
        }
    }
    #[cfg(test)]
    pub fn valid(&self) -> bool {
        self.values().iter().all(|v| color(v).is_some())
    }
}
impl Default for Colors {
    fn default() -> Self {
        Self::preset(Preset::Light)
    }
}

pub fn color(s: &str) -> Option<u32> {
    let s = s.trim().strip_prefix('#')?;
    if s.len() != 6 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let n = u32::from_str_radix(s, 16).ok()?;
    Some(((n & 0xff) << 16) | (n & 0xff00) | (n >> 16))
}
pub fn hex(c: u32) -> String {
    format!(
        "#{:02X}{:02X}{:02X}",
        c & 255,
        (c >> 8) & 255,
        (c >> 16) & 255
    )
}

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub bg: u32,
    pub ink: u32,
    pub muted: u32,
    pub accent: u32,
    pub selected: u32,
    pub alternate: u32,
    pub border: u32,
    pub line: u32,
    pub surface: u32,
    pub placeholder: u32,
    pub scroll: u32,
}
impl From<&Colors> for Palette {
    fn from(c: &Colors) -> Self {
        let fallback = Colors::default();
        let v = c.values();
        let d = fallback.values();
        let [bg, ink, muted, accent, selected, alternate, border, line, surface, placeholder, scroll] =
            std::array::from_fn(|i| color(v[i]).or_else(|| color(d[i])).unwrap_or(0));
        Self {
            bg,
            ink,
            muted,
            accent,
            selected,
            alternate,
            border,
            line,
            surface,
            placeholder,
            scroll,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Appearance {
    pub preset: Preset,
    pub font_family: String,
    pub search_size: i32,
    pub title_size: i32,
    pub detail_size: i32,
    pub search_weight: i32,
    pub title_weight: i32,
    pub detail_weight: i32,
    pub scale_percent: i32,
    pub search_width: i32,
    pub favorites_width: i32,
    pub row_height: i32,
    pub max_rows: i32,
    pub zebra: bool,
    pub custom: Colors,
}
impl Default for Appearance {
    fn default() -> Self {
        Self {
            preset: Preset::Light,
            font_family: "Microsoft YaHei UI".into(),
            search_size: 21,
            title_size: 15,
            detail_size: 12,
            search_weight: 400,
            title_weight: 500,
            detail_weight: 400,
            scale_percent: 100,
            search_width: 648,
            favorites_width: 432,
            row_height: 55,
            max_rows: 7,
            zebra: false,
            custom: Colors::default(),
        }
    }
}
impl Appearance {
    pub fn normalize(&mut self) {
        self.font_family = self
            .font_family
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(31)
            .collect();
        if self.font_family.is_empty() {
            self.font_family = Self::default().font_family;
        }
        self.search_size = self.search_size.clamp(14, 32);
        self.title_size = self.title_size.clamp(11, 24);
        self.detail_size = self.detail_size.clamp(9, 18);
        self.search_weight = self.search_weight.clamp(100, 900);
        self.title_weight = self.title_weight.clamp(100, 900);
        self.detail_weight = self.detail_weight.clamp(100, 900);
        self.scale_percent = self.scale_percent.clamp(75, 150);
        self.search_width = self.search_width.clamp(480, 1200);
        self.favorites_width = self.favorites_width.clamp(360, 800);
        self.row_height = self.row_height.clamp(55, 100);
        self.max_rows = self.max_rows.clamp(1, 12);
        let default = Colors::default();
        let v = self.custom.values();
        let d = default.values();
        self.custom = Colors::from_values(std::array::from_fn(|i| {
            if color(v[i]).is_some() {
                v[i]
            } else {
                d[i]
            }
        }));
    }
    pub fn colors(&self) -> Colors {
        if self.preset == Preset::Custom {
            self.custom.clone()
        } else {
            Colors::preset(self.preset)
        }
    }
    // Layout and typography are independent; scale is applied exactly once.
    // Surface measures actual font line heights and grows only the necessary vertical areas.
    pub fn layout_percent(&self) -> i32 {
        self.scale_percent
    }
}
thread_local! {
    static ACTIVE:RefCell<(Appearance,Palette)>={
        let a=Appearance::default();
        let p=Palette::from(&a.colors());
        RefCell::new((a,p))
    };
}
pub fn current() -> Appearance {
    ACTIVE.with(|a| a.borrow().0.clone())
}
pub fn palette() -> Palette {
    ACTIVE.with(|a| a.borrow().1)
}
pub fn path() -> PathBuf {
    crate::model::config_path().with_file_name("appearance.json")
}
pub fn reload() {
    let mut a = fs::read_to_string(path())
        .ok()
        .and_then(|v| serde_json::from_str::<Appearance>(&v).ok())
        .unwrap_or_default();
    a.normalize();
    ACTIVE.with(|s| {
        let p = Palette::from(&a.colors());
        *s.borrow_mut() = (a, p)
    });
}
pub fn save(mut a: Appearance) -> std::io::Result<()> {
    a.normalize();
    let p = path();
    let t = p.with_extension("json.tmp");
    fs::write(
        &t,
        serde_json::to_vec_pretty(&a).map_err(std::io::Error::other)?,
    )?;
    let from = crate::win::wide_os(t.as_os_str());
    let to = crate::win::wide_os(p.as_os_str());
    if unsafe {
        MoveFileExW(
            from.as_ptr(),
            to.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    } == 0
    {
        return Err(std::io::Error::last_os_error());
    }
    ACTIVE.with(|s| {
        let p = Palette::from(&a.colors());
        *s.borrow_mut() = (a, p)
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rgb_color_bgr_roundtrip() {
        assert_eq!(color("#94623F"), Some(0x3f6294));
        assert_eq!(hex(0x3f6294), "#94623F");
        assert!(color("#1234").is_none());
        assert!(color("#GG0000").is_none());
    }
    #[test]
    fn all_presets_valid() {
        for p in Preset::ALL {
            let a = Appearance {
                preset: p,
                ..Default::default()
            };
            assert!(a.colors().valid());
            let pal = Palette::from(&a.colors());
            assert_ne!(pal.bg, pal.ink);
        }
    }
    #[test]
    fn layout_and_defaults() {
        let mut a: Appearance = serde_json::from_str("{}").unwrap();
        assert_eq!(a, Appearance::default());
        assert_eq!(a.layout_percent(), 100);
        a.title_size = 100;
        a.scale_percent = 200;
        a.custom.background = "bad".into();
        a.normalize();
        assert_eq!(a.title_size, 24);
        assert_eq!(a.scale_percent, 150);
        assert!(a.custom.valid());
        assert_eq!(a.layout_percent(), 150);
    }
}
