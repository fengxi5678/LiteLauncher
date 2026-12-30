use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub portable_roots: Vec<String>,
    pub exclude_h_roots: Vec<String>,
    pub backend: String,
    pub favorites: Vec<Favorite>,
    pub middle_mouse: String,
    pub dialog_button: bool,
    pub ctrl_g: bool,
    pub double_ctrl: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Favorite {
    pub name: String,
    pub path: String,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            portable_roots: std::env::var_os("SCOOP")
                .map(PathBuf::from)
                .or_else(|| std::env::var_os("USERPROFILE").map(|s| PathBuf::from(s).join("scoop")))
                .map(|s| vec![s.join("apps").display().to_string()])
                .unwrap_or_default(),
            exclude_h_roots: vec![
                "Windows".into(),
                "Program Files".into(),
                "Program Files (x86)".into(),
                "Users".into(),
                "$RECYCLE.BIN".into(),
                "System Volume Information".into(),
                "scoop".into(),
            ],
            backend: "arke".into(),
            favorites: Vec::new(),
            middle_mouse: "plain".into(),
            dialog_button: false,
            ctrl_g: false,
            double_ctrl: true,
        }
    }
}
pub fn config_path() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."))
        .join("config.json")
}
impl Config {
    pub fn load() -> Self {
        fs::read_to_string(config_path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }
    pub fn save(&self) -> std::io::Result<()> {
        let p = config_path();
        let tmp = p.with_extension("json.tmp");
        fs::write(
            &tmp,
            serde_json::to_vec_pretty(self).map_err(std::io::Error::other)?,
        )?;
        use windows_sys::Win32::Storage::FileSystem::{
            MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
        };
        let a = crate::win::wide_os(tmp.as_os_str());
        let b = crate::win::wide_os(p.as_os_str());
        if unsafe {
            MoveFileExW(
                a.as_ptr(),
                b.as_ptr(),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        } == 0
        {
            return Err(std::io::Error::last_os_error());
        }
        Ok(())
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    App,
    File,
    Folder,
    Window,
    Control,
}
#[derive(Clone, Debug)]
pub struct Item {
    pub name: String,
    pub detail: String,
    pub path: String,
    pub kind: Kind,
    pub hwnd: usize,
    pub index: i32,
}
impl Item {
    pub fn file(path: String, folder: bool) -> Self {
        let p = Path::new(&path);
        let name = p
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(&path)
            .to_owned();
        Self {
            name,
            detail: path.clone(),
            path,
            kind: if folder { Kind::Folder } else { Kind::File },
            hwnd: 0,
            index: 0,
        }
    }
    pub fn app(p: &Path) -> Self {
        let path = p.to_string_lossy().into_owned();
        let name = p
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        Self {
            name,
            detail: path.clone(),
            path,
            kind: Kind::App,
            hwnd: 0,
            index: 0,
        }
    }
}
pub(crate) fn is_helper(s: &str) -> bool {
    let s = s.to_lowercase();
    [
        "unins",
        "uninstall",
        "卸载",
        "setup",
        "updater",
        "crash",
        "helper",
        "reporter",
        "maintenancetool",
        "vcredist",
        "vc_redist",
        "redist",
        "uninst",
        "installer",
        "install_",
        "webview",
        "elevat",
        "repair",
        "unpack",
    ]
    .iter()
    .any(|x| s.contains(x))
}
fn skip_dir(s: &str) -> bool {
    let s = s.to_lowercase();
    [
        "node_modules",
        "startup",
        "target",
        "_internal",
        "resources",
        "locales",
        "cache",
        "caches",
        "temp",
        "tmp",
        "data",
        "logs",
        "log",
        "plugins",
        "plugin",
        "dll",
        "lib",
        "libs",
        "locale",
        "runtime",
        "runtimes",
        "redist",
        "drivers",
        "docs",
        "doc",
        "assets",
        "images",
        "fonts",
        "__pycache__",
        "appdata",
        "user data",
        "crashpad",
        "backup",
        "test",
        "tests",
        "packages",
        "build",
    ]
    .contains(&s.as_str())
        || s.starts_with('.')
}
fn scan_dir(
    dir: &Path,
    depth: usize,
    out: &mut Vec<Item>,
    seen: &mut HashSet<String>,
    mode: u8,
    budget: &mut usize,
) {
    if *budget == 0 {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        if *budget == 0 {
            break;
        }
        *budget -= 1;
        let p = e.path();
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_dir() && depth > 0 {
            if !skip_dir(&e.file_name().to_string_lossy()) {
                scan_dir(&p, depth - 1, out, seen, mode, budget)
            }
        } else if ft.is_file() {
            let ext = p
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_lowercase();
            let allowed = if mode == 0 {
                (ext == "lnk" || ext == "url")
                    && !is_helper(&p.file_stem().unwrap_or_default().to_string_lossy())
            } else {
                ext == "exe" && !is_helper(&p.file_stem().unwrap_or_default().to_string_lossy())
            };
            if allowed {
                let key = p.to_string_lossy().to_lowercase();
                if seen.insert(key) {
                    out.push(Item::app(&p))
                }
            }
        }
    }
}
pub fn catalog(config: &Config) -> Vec<Item> {
    let mut out = desktop_apps(config);
    out.extend(crate::win::packaged_apps());
    out
}
pub fn desktop_apps(config: &Config) -> Vec<Item> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut budget = 200_000usize;
    for var in ["APPDATA", "PROGRAMDATA"] {
        if let Some(base) = std::env::var_os(var) {
            scan_dir(
                &PathBuf::from(base).join(r"Microsoft\Windows\Start Menu\Programs"),
                6,
                &mut out,
                &mut seen,
                0,
                &mut budget,
            )
        }
    }
    crate::installed::supplement(&mut out, &mut seen);
    crate::steam::supplement(&mut out, &mut seen);
    for root in &config.portable_roots {
        let path = Path::new(root);
        if path.is_absolute() && path.parent().is_none() {
            if let Ok(rd) = fs::read_dir(path) {
                for e in rd.flatten() {
                    let name = e.file_name().to_string_lossy().into_owned();
                    if config
                        .exclude_h_roots
                        .iter()
                        .any(|s| s.eq_ignore_ascii_case(&name))
                        || skip_dir(&name)
                    {
                        continue;
                    }
                    if e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                        scan_dir(&e.path(), 2, &mut out, &mut seen, 1, &mut budget)
                    } else if e
                        .path()
                        .extension()
                        .and_then(|s| s.to_str())
                        .unwrap_or("")
                        .eq_ignore_ascii_case("exe")
                        && !is_helper(&name)
                    {
                        out.push(Item::app(&e.path()))
                    }
                }
            }
        } else if path
            .file_name()
            .is_some_and(|s| s.eq_ignore_ascii_case("apps"))
            && root.to_ascii_lowercase().contains("scoop")
        {
            if let Ok(rd) = fs::read_dir(path) {
                for e in rd.flatten() {
                    let current = e.path().join("current");
                    if current.is_dir() {
                        scan_dir(&current, 2, &mut out, &mut seen, 1, &mut budget)
                    }
                }
            }
        } else {
            scan_dir(path, 4, &mut out, &mut seen, 1, &mut budget)
        }
    }
    out
}
#[derive(Default)]
struct Key {
    name: String,
    initials: String,
    full: String,
}
impl Key {
    fn new(name: &str) -> Self {
        use pinyin::ToPinyin;
        let name = name.to_lowercase();
        let mut initials = String::new();
        let mut full = String::new();
        if !name.is_ascii() {
            for c in name.chars() {
                if let Some(py) = c.to_pinyin() {
                    let syllable = py.plain();
                    if let Some(first) = syllable.chars().next() {
                        initials.push(first);
                    }
                    full.push_str(syllable);
                } else if c.is_ascii_alphanumeric() {
                    initials.push(c);
                    full.push(c);
                }
            }
        }
        Self {
            name,
            initials,
            full,
        }
    }
    fn rank(&self, q: &str) -> Option<i32> {
        let n = self.name.as_str();
        let initials = self.initials.as_str();
        let full = self.full.as_str();
        if q.is_empty() {
            return Some(0);
        }
        if n == q {
            return Some(1000);
        }
        if n.starts_with(q) {
            return Some(800 - (n.len().min(120) as i32));
        }
        if let Some(at) = n.find(q) {
            return Some(600 - (at.min(120) as i32));
        }
        if !initials.is_empty() && q.is_ascii() && q.bytes().all(|b| b.is_ascii_alphanumeric()) {
            if initials == q || full == q {
                return Some(960);
            }
            if initials.starts_with(q) || full.starts_with(q) {
                return Some(740 - initials.len().min(100) as i32);
            }
            if q.len() >= 2 && (initials.contains(q) || full.contains(q)) {
                return Some(510);
            }
        }
        let mut it = q.chars();
        let mut need = it.next();
        let mut gap = 0;
        for ch in n.chars() {
            if need == Some(ch) {
                need = it.next();
                if need.is_none() {
                    return Some(300 - gap);
                }
            } else {
                gap += 1
            }
        }
        None
    }
}
pub fn score(name: &str, query: &str) -> Option<i32> {
    Key::new(name).rank(&query.trim().to_lowercase())
}
fn alias(i: &Item) -> Option<Key> {
    if i.kind != Kind::App {
        return None;
    }
    let stem = Path::new(&i.path).file_stem()?.to_str()?;
    (!stem.is_empty() && stem != i.name).then(|| Key::new(stem))
}
pub fn item_score(i: &Item, q: &str) -> Option<i32> {
    let q = q.trim().to_lowercase();
    Key::new(&i.name)
        .rank(&q)
        .max(alias(i).and_then(|k| k.rank(&q)).map(|n| n - 50))
}
/// A bounded in-memory application catalog. File lookups always go to the selected backend.
pub struct Apps(Vec<(Item, Key, Option<Key>)>);
impl Apps {
    pub fn new(items: Vec<Item>) -> Self {
        Self(
            items
                .into_iter()
                .map(|i| {
                    let key = Key::new(&i.name);
                    let other = alias(&i);
                    (i, key, other)
                })
                .collect(),
        )
    }
    pub fn append(&mut self, extra: Vec<Item>) {
        self.0.extend(Self::new(extra).0);
    }
    pub fn find(&self, q: &str, limit: usize) -> Vec<Item> {
        let q = q.trim().to_lowercase();
        let mut hits: Vec<_> = self
            .0
            .iter()
            .filter_map(|(i, key, other)| {
                let rank = key
                    .rank(&q)
                    .max(other.as_ref().and_then(|k| k.rank(&q)).map(|n| n - 50))?;
                Some((std::cmp::Reverse(rank), &key.name, &i.detail, i))
            })
            .collect();
        let order = |a: &(std::cmp::Reverse<i32>, &String, &String, &Item),
                     b: &(std::cmp::Reverse<i32>, &String, &String, &Item)| {
            a.0.cmp(&b.0)
                .then_with(|| a.1.cmp(b.1))
                .then_with(|| a.2.cmp(b.2))
        };
        if hits.len() > limit {
            hits.select_nth_unstable_by(limit, order);
            hits.truncate(limit);
        }
        hits.sort_by(order);
        hits.into_iter().map(|(_, _, _, i)| i.clone()).collect()
    }
}
pub fn match_items(items: &[Item], query: &str, limit: usize) -> Vec<Item> {
    let mut out: Vec<_> = items
        .iter()
        .filter_map(|i| item_score(i, query).map(|s| (s, i)))
        .collect();
    out.sort_by(|(sa, a), (sb, b)| {
        sb.cmp(sa)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.detail.cmp(&b.detail))
    });
    out.into_iter()
        .take(limit)
        .map(|(_, i)| i.clone())
        .collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn portable_same_rank() {
        let a = Item::app(Path::new(r"H:\A\hello.exe"));
        let b = Item::app(Path::new(r"C:\Start\hello.lnk"));
        assert_eq!(score(&a.name, "hello"), score(&b.name, "hello"));
        assert_eq!(match_items(&[a, b], "hello", 5).len(), 2)
    }
    #[test]
    fn ranks() {
        assert!(score("Chrome", "chrome").unwrap() > score("Chrome beta", "chrome").unwrap());
        assert!(score("Notepad", "xyz").is_none());
    }
    #[test]
    fn excludes_helpers() {
        assert!(is_helper("Updater.exe"));
        assert!(!is_helper("BiliDesk.exe"));
    }
}

#[test]
fn chinese_queries() {
    for q in ["bdwp", "BDWP", "百度网盘", "baiduwangpan", "bd", "网盘"] {
        assert!(score("百度网盘", q).is_some());
    }
    assert!(score("微信", "wx").is_some());
    assert!(score("微信", "wd").is_none());
    assert!(score("百度网盘", "bdwp") > score("百度网盘助手", "bdwp"));
}

#[test]
fn cached_ranking_matches_direct() {
    let mut items = vec![];
    for n in [
        "微信",
        "百度网盘",
        "云盘",
        "百度网盘助手",
        "Chrome",
        "Chrome Beta",
    ] {
        let mut i = Item::app(Path::new(&format!(r"H:\apps\{n}.exe")));
        i.name = n.to_owned();
        items.push(i);
    }
    let apps = Apps::new(items.clone());
    for q in ["wx", "bdwp", "baidu", "网盘", "ch", "p", "notfound"] {
        let a = apps.find(q, 2);
        let b = match_items(&items, q, 2);
        assert!(a.iter().map(|i| &i.name).eq(b.iter().map(|i| &i.name)));
    }
}
