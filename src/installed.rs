//! Supplement missing Start Menu shortcuts using local installed-app metadata.
use crate::{
    model::Item,
    win::{from_wide, wide},
};
use std::{collections::HashSet, path::Path, ptr::null_mut};
use windows_sys::Win32::System::Registry::*;

pub(crate) unsafe fn value(key: HKEY, sub: &[u16], name: &str) -> String {
    let mut buf = [0u16; 2048];
    let mut len = std::mem::size_of_val(&buf) as u32;
    if RegGetValueW(
        key,
        sub.as_ptr(),
        wide(name).as_ptr(),
        RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ,
        null_mut(),
        buf.as_mut_ptr() as _,
        &mut len,
    ) != 0
    {
        return String::new();
    }
    from_wide(&buf)
}
fn executable(icon: &str) -> Option<&Path> {
    let raw = icon.trim();
    let raw = raw
        .rsplit_once(',')
        .filter(|(_, v)| v.trim().parse::<i32>().is_ok())
        .map_or(raw, |(s, _)| s);
    let p = Path::new(raw.trim().trim_matches('"'));
    let stem = p.file_stem()?.to_str()?.to_lowercase();
    if !matches!(p.components().next()?,std::path::Component::Prefix(prefix) if matches!(prefix.kind(),std::path::Prefix::Disk(_)))
        || !p.is_absolute()
        || !p.extension()?.eq_ignore_ascii_case("exe")
        || crate::model::is_helper(&stem)
        || [
            "unwise", "msiexec", "rundll32", "remove", "update", "unins", "uninst",
        ]
        .iter()
        .any(|n| stem.starts_with(n))
    {
        return None;
    }
    Some(p)
}
pub fn supplement(out: &mut Vec<Item>, seen: &mut HashSet<String>) {
    let mut names: HashSet<_> = out.iter().map(|i| i.name.to_lowercase()).collect();
    unsafe {
        for (root, view) in [
            (HKEY_CURRENT_USER, 0),
            (HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY),
            (HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY),
        ] {
            let mut key = null_mut();
            if RegOpenKeyExW(
                root,
                wide(r"Software\Microsoft\Windows\CurrentVersion\Uninstall").as_ptr(),
                0,
                KEY_READ | view,
                &mut key,
            ) != 0
            {
                continue;
            }
            for n in 0..5000 {
                let mut sub = [0u16; 512];
                let mut len = 511;
                if RegEnumKeyExW(
                    key,
                    n,
                    sub.as_mut_ptr(),
                    &mut len,
                    null_mut(),
                    null_mut(),
                    null_mut(),
                    null_mut(),
                ) != 0
                {
                    break;
                }
                let name = value(key, &sub, "DisplayName");
                if name.is_empty()
                    || names.contains(&name.to_lowercase())
                    || crate::model::is_helper(&name)
                {
                    continue;
                }
                let icon = value(key, &sub, "DisplayIcon");
                let Some(p) = executable(&icon) else {
                    continue;
                };
                if !p.is_file() || !seen.insert(p.to_string_lossy().to_lowercase()) {
                    continue;
                }
                names.insert(name.to_lowercase());
                let mut app = Item::app(p);
                app.name = name;
                out.push(app);
            }
            RegCloseKey(key);
        }
    }
}
#[test]
fn filters() {
    assert_eq!(
        executable(r#""C:\Baidu\BaiduNetdisk.exe",0"#),
        Some(Path::new(r"C:\Baidu\BaiduNetdisk.exe"))
    );
    for p in [
        r"C:\unins000.exe",
        r"C:\setup.exe",
        r"C:\app.dll,0",
        r"C:\test.exe /s",
        r"\\remote\app.exe",
    ] {
        assert!(executable(p).is_none());
    }
}

pub fn registered(name: &str) -> Option<String> {
    let key = wide(&format!(
        r"Software\Microsoft\Windows\CurrentVersion\App Paths\{name}"
    ));
    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        let raw = unsafe { value(root, &key, "") };
        if let Some(p) = executable(&raw) {
            if p.file_name().is_some_and(|n| n.eq_ignore_ascii_case(name)) && p.is_file() {
                return Some(p.display().to_string());
            }
        }
    }
    None
}
