//! A small list of real OS-managed folder paths, not another index.
use crate::model::{Item, Kind};
use std::{collections::HashSet, path::PathBuf, sync::OnceLock};
struct Folder {
    item: Item,
    key: String,
    aliases: &'static [&'static str],
}
fn path_key(s: &str) -> String {
    s.replace('/', "\\")
        .trim_start_matches(r"\\?\")
        .trim_end_matches('\\')
        .to_lowercase()
}
fn known() -> &'static [Folder] {
    static FOLDERS: OnceLock<Vec<Folder>> = OnceLock::new();
    FOLDERS.get_or_init(|| {
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        let mut add = |p: PathBuf, aliases: &'static [&'static str]| {
            let path = p.to_string_lossy().into_owned();
            let key = path_key(&path);
            if p.is_absolute() && p.is_dir() && seen.insert(key.clone()) {
                out.push(Folder {
                    item: Item::file(path, true),
                    key,
                    aliases,
                });
            }
        };
        if let Some(root) = std::env::var_os("SystemRoot").map(PathBuf::from) {
            add(root.clone(), &["windows", "系统", "系统目录"]);
            for (rel, aliases) in [
                ("Fonts", &["字体", "系统字体"][..]),
                ("System32", &["系统32", "系统文件"][..]),
                ("SysWOW64", &["系统64"][..]),
                ("WinSxS", &["组件存储"][..]),
                ("Temp", &["系统临时文件"][..]),
                ("Resources", &["系统资源"][..]),
                ("Media", &["系统声音"][..]),
                ("Web", &["系统壁纸"][..]),
                ("Logs", &["系统日志"][..]),
                ("SoftwareDistribution", &["系统更新"][..]),
                ("System32\\drivers", &["系统驱动"][..]),
                ("System32\\drivers\\etc", &["hosts"][..]),
                ("System32\\spool", &["打印后台"][..]),
                ("System32\\config", &["注册表配置"][..]),
                ("System32\\Tasks", &["计划任务"][..]),
            ] {
                add(root.join(rel), aliases);
            }
        }
        for (var, aliases) in [
            ("ProgramFiles", &["程序文件"][..]),
            ("ProgramFiles(x86)", &["32位程序文件"][..]),
            ("ProgramData", &["公共应用数据"][..]),
            ("APPDATA", &["应用数据", "appdata roaming"][..]),
            ("LOCALAPPDATA", &["本地应用数据", "localappdata"][..]),
            ("PUBLIC", &["公共用户"][..]),
        ] {
            if let Some(p) = std::env::var_os(var).map(PathBuf::from) {
                add(p, aliases);
            }
        }
        if let Some(p) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
            add(p.join("AppData"), &["应用数据"]);
        }
        out
    })
}
pub fn is_system(item: &Item) -> bool {
    if item.kind != Kind::Folder {
        return false;
    }
    let key = path_key(&item.path);
    known().iter().any(|f| f.key == key)
}
fn name_rank(name: &str, q: &str) -> u8 {
    let name = name.to_lowercase();
    if name == q {
        2
    } else if q.chars().count() >= (if q.is_ascii() { 3 } else { 2 }) && name.starts_with(q) {
        1
    } else {
        0
    }
}
pub fn matching(q: &str) -> Vec<Item> {
    let q = q.trim().to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let key = path_key(&q);
    let mut hits: Vec<_> = known()
        .iter()
        .filter_map(|f| {
            let rank = if key == f.key {
                3
            } else {
                f.aliases
                    .iter()
                    .fold(name_rank(&f.item.name, &q), |r, a| r.max(name_rank(a, &q)))
            };
            (rank > 0).then_some((rank, f))
        })
        .collect();
    hits.sort_by_key(|(rank, f)| (std::cmp::Reverse(*rank), f.item.name.to_lowercase()));
    hits.into_iter().map(|(_, f)| f.item.clone()).collect()
}
pub fn prioritize(q: &str, hits: Vec<Item>) -> Vec<Item> {
    let mut result = matching(q);
    let (system, normal): (Vec<_>, Vec<_>) = hits.into_iter().partition(is_system);
    append_unique(&mut result, system);
    append_unique(&mut result, normal);
    result
}
pub fn append_unique(out: &mut Vec<Item>, items: Vec<Item>) {
    let mut seen: HashSet<String> = out
        .iter()
        .filter(|i| i.kind == Kind::Folder)
        .map(|i| path_key(&i.path))
        .collect();
    out.extend(
        items
            .into_iter()
            .filter(|i| i.kind != Kind::Folder || seen.insert(path_key(&i.path))),
    );
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn system_font_first_and_deduplicated() {
        let font = matching("fonts")
            .into_iter()
            .find(|i| i.name.eq_ignore_ascii_case("fonts"))
            .unwrap();
        let ordinary = Item::file(r"H:\SomeApp\fonts".into(), true);
        let spoof = Item::file(r"H:\Windows\Fonts".into(), true);
        let hits = prioritize(
            "fonts",
            vec![ordinary.clone(), spoof.clone(), font.clone(), font.clone()],
        );
        assert_eq!(hits.len(), 3);
        assert_eq!(hits[0].path, font.path);
        assert!(is_system(&hits[0]));
        assert!(!is_system(&ordinary));
        assert!(!is_system(&spoof));
        assert_eq!(hits[1].path, ordinary.path);
        assert_eq!(matching("字体")[0].path, font.path);
        assert_eq!(matching("FoNt")[0].path, font.path);
        assert!(matching("fo").is_empty());
        assert!(matching("zzzzz").is_empty());
    }
    #[test]
    fn path_identity_never_matches_files_or_similar_paths() {
        let font = matching("fonts").remove(0);
        let mut differently_cased = font.clone();
        differently_cased.path = font.path.to_uppercase().replace('\\', "/") + "/";
        assert!(is_system(&differently_cased));
        differently_cased.kind = Kind::File;
        assert!(!is_system(&differently_cased));
        let mut out = vec![font.clone()];
        append_unique(&mut out, vec![font]);
        assert_eq!(out.len(), 1);
    }
}
