//! Installed Steam titles, from local library manifests. No game directory scans.
use crate::{
    model::{Item, Kind},
    win::wide,
};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::{OnceLock, RwLock},
};
use windows_sys::Win32::System::Registry::*;
#[derive(Clone)]
struct Entry {
    folder: PathBuf,
    icon: PathBuf,
    name: String,
}
static ENTRIES: OnceLock<RwLock<HashMap<u32, Entry>>> = OnceLock::new();
fn entries() -> &'static RwLock<HashMap<u32, Entry>> {
    ENTRIES.get_or_init(Default::default)
}
pub fn id(path: &str) -> Option<u32> {
    path.strip_prefix("steam://rungameid/")?
        .parse::<u32>()
        .ok()
        .filter(|n| *n > 0)
}
fn uri(n: u32) -> String {
    format!("steam://rungameid/{n}")
}
fn entry(path: &str) -> Option<Entry> {
    entries().read().ok()?.get(&id(path)?).cloned()
}
pub fn folder(path: &str) -> Option<PathBuf> {
    Some(entry(path)?.folder)
}
pub fn icon(path: &str) -> Option<PathBuf> {
    Some(entry(path)?.icon)
}
pub fn describe(item: &mut Item) {
    if let Some(e) = entry(&item.path) {
        item.detail = format!("Steam · {}", e.folder.display());
    }
}
fn bounded_read(p: &Path, max: u64) -> Option<String> {
    if fs::metadata(p).ok()?.len() > max {
        return None;
    }
    let b = fs::read(p).ok()?;
    if b.starts_with(&[0xff, 0xfe]) {
        return Some(String::from_utf16_lossy(
            &b[2..]
                .chunks_exact(2)
                .map(|x| u16::from_le_bytes([x[0], x[1]]))
                .collect::<Vec<_>>(),
        ));
    }
    Some(
        String::from_utf8_lossy(&b)
            .trim_start_matches('\u{feff}')
            .to_owned(),
    )
}
fn shortcut_fields(path: &str) -> Option<(u32, Option<PathBuf>)> {
    if !path.to_ascii_lowercase().ends_with(".url") {
        return None;
    }
    let s = bounded_read(Path::new(path), 64 * 1024)?;
    let mut app = None;
    let mut icon = None;
    for line in s.lines() {
        if let Some((k, v)) = line.trim().split_once('=') {
            if k.eq_ignore_ascii_case("URL") {
                app = id(v.trim());
            }
            if k.eq_ignore_ascii_case("IconFile") {
                let p = PathBuf::from(v.trim().trim_matches('"'));
                if p.is_absolute() && p.is_file() {
                    icon = Some(p);
                }
            }
        }
    }
    Some((app?, icon))
}
pub fn shortcut_id(path: &str) -> Option<u32> {
    shortcut_fields(path).map(|x| x.0)
}
fn quoted_fields(line: &str) -> Vec<String> {
    // Steam's text KeyValues serialization writes each key/value pair on one line.
    let mut out = Vec::new();
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '/' && chars.peek() == Some(&'/') {
            break;
        }
        if c != '"' {
            continue;
        }
        let mut value = String::new();
        while let Some(c) = chars.next() {
            match c {
                '"' => break,
                '\\' => match chars.peek() {
                    Some('\\' | '"') => value.push(chars.next().unwrap()),
                    _ => value.push('\\'),
                },
                _ => value.push(c),
            }
        }
        out.push(value);
    }
    out
}
fn pairs(s: &str) -> impl Iterator<Item = (String, String)> + '_ {
    s.lines().filter_map(|line| {
        let mut f = quoted_fields(line).into_iter();
        Some((f.next()?, f.next()?))
    })
}
fn roots(steam: &Path) -> Vec<PathBuf> {
    let mut roots = vec![steam.to_owned()];
    if let Some(s) = bounded_read(&steam.join("steamapps/libraryfolders.vdf"), 4 * 1024 * 1024) {
        for (k, v) in pairs(&s) {
            if k.eq_ignore_ascii_case("path") || k.bytes().all(|b| b.is_ascii_digit()) {
                let p = PathBuf::from(v);
                if p.is_absolute()
                    && !roots.iter().any(|r| {
                        r.to_string_lossy()
                            .eq_ignore_ascii_case(&p.to_string_lossy())
                    })
                {
                    roots.push(p);
                }
            }
        }
    }
    roots.truncate(128);
    roots
}
fn steam_root() -> Option<PathBuf> {
    let raw = unsafe {
        crate::installed::value(
            HKEY_CURRENT_USER,
            &wide(r"Software\Valve\Steam"),
            "SteamPath",
        )
    };
    let p = PathBuf::from(raw);
    if p.is_absolute() && p.join("steam.exe").is_file() {
        return Some(p);
    }
    let p = PathBuf::from(std::env::var_os("ProgramFiles(x86)")?).join("Steam");
    p.join("steam.exe").is_file().then_some(p)
}
fn manifest(s: &str, expected: u32) -> Option<(String, String)> {
    if expected == 228980 {
        return None;
    } // Steamworks Common Redistributables is not a launchable title.
    let mut f = HashMap::new();
    for (k, v) in pairs(s) {
        f.entry(k.to_ascii_lowercase()).or_insert(v);
    }
    if f.get("appid")?.parse::<u32>().ok()? != expected {
        return None;
    }
    if f.get("stateflags")?.parse::<u32>().ok()? & 4 == 0 {
        return None;
    }
    let name = f.remove("name")?;
    let dir = f.remove("installdir")?;
    if name.trim().is_empty()
        || dir.is_empty()
        || dir.contains(['\\', '/', ':'])
        || dir == "."
        || dir == ".."
    {
        return None;
    }
    Some((name, dir))
}
fn registry_metadata(n: u32) -> (String, PathBuf) {
    let key = wide(&format!(
        r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Steam App {n}"
    ));
    for root in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
        let name = unsafe { crate::installed::value(root, &key, "DisplayName") };
        let icon = unsafe { crate::installed::value(root, &key, "DisplayIcon") };
        let icon = PathBuf::from(icon.trim_matches('"'));
        if !name.is_empty() || icon.is_file() {
            return (name, icon);
        }
    }
    (String::new(), PathBuf::new())
}
pub fn supplement(out: &mut Vec<Item>, seen: &mut HashSet<String>) {
    let Some(steam) = steam_root() else { return };
    let shortcuts: HashMap<_, _> = out
        .iter()
        .filter_map(|i| {
            let (n, icon) = shortcut_fields(&i.path)?;
            Some((n, (i.name.clone(), icon)))
        })
        .collect();
    let mut found = HashMap::<u32, Entry>::new();
    for root in roots(&steam) {
        let apps = root.join("steamapps");
        let Ok(rd) = fs::read_dir(&apps) else {
            continue;
        };
        for f in rd.flatten().take(20000) {
            let name = f.file_name();
            let name = name.to_string_lossy();
            let Some(n) = name
                .strip_prefix("appmanifest_")
                .and_then(|s| s.strip_suffix(".acf"))
                .and_then(|s| s.parse::<u32>().ok())
            else {
                continue;
            };
            if found.contains_key(&n) {
                continue;
            }
            let Some(raw) = bounded_read(&f.path(), 4 * 1024 * 1024) else {
                continue;
            };
            let Some((manifest_name, dir)) = manifest(&raw, n) else {
                continue;
            };
            let folder = apps.join("common").join(dir);
            if !folder.is_dir() {
                continue;
            }
            let (reg_name, reg_icon) = registry_metadata(n);
            let name = shortcuts
                .get(&n)
                .map(|x| x.0.clone())
                .filter(|s| !s.is_empty())
                .or_else(|| (!reg_name.is_empty()).then_some(reg_name))
                .unwrap_or(manifest_name);
            let icon = shortcuts
                .get(&n)
                .and_then(|x| x.1.clone())
                .or_else(|| (reg_icon.is_absolute() && reg_icon.is_file()).then_some(reg_icon))
                .unwrap_or_else(|| steam.join("steam.exe"));
            found.insert(n, Entry { folder, icon, name });
        }
    }
    // Replace installed Steam shortcuts with canonical app entries; leave unrelated URLs alone.
    out.retain(|i| !shortcut_id(&i.path).is_some_and(|n| found.contains_key(&n)));
    for (&n, e) in &found {
        let path = uri(n);
        if seen.insert(path.clone()) {
            out.push(Item {
                name: e.name.clone(),
                detail: format!("Steam · {}", e.folder.display()),
                path,
                kind: Kind::App,
                hwnd: 0,
                index: 0,
            });
        }
    }
    if let Ok(mut map) = entries().write() {
        *map = found;
    }
}
pub fn remove_duplicate_shortcuts(out: &[Item], hits: &mut Vec<Item>) {
    let ids: HashSet<_> = out
        .iter()
        .filter(|i| i.kind == Kind::App)
        .filter_map(|i| id(&i.path))
        .collect();
    if !ids.is_empty() {
        hits.retain(|i| !shortcut_id(&i.path).is_some_and(|n| ids.contains(&n)));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parsing() {
        assert_eq!(
            quoted_fields(r#""path" "H:\\SteamLibrary""#),
            vec!["path", r"H:\SteamLibrary"]
        );
        let s="\"appid\" \"431960\"\n\"name\" \"Wallpaper Engine\"\n\"installdir\" \"wallpaper_engine\"\n\"StateFlags\" \"4\"\n";
        assert_eq!(
            manifest(s, 431960),
            Some(("Wallpaper Engine".into(), "wallpaper_engine".into()))
        );
        assert!(manifest(s, 1).is_none());
        assert!(manifest(&s.replace("\"4\"", "\"2\""), 431960).is_none());
        assert!(manifest(&s.replace("wallpaper_engine", ".."), 431960).is_none());
        assert_eq!(id(&uri(431960)), Some(431960));
        assert_eq!(id("https://example.com/431960"), None);
        assert!(id("steam://rungameid/431960?x=1").is_none());
    }
}
