use super::*;
use std::{
    collections::BTreeMap, fs, os::windows::process::CommandExt, path::PathBuf, process::Command,
};

#[derive(Default, serde::Deserialize)]
#[serde(default)]
struct Rules {
    paths: BTreeMap<String, String>,
    hidden: Vec<String>,
    order: Vec<String>,
    actions: Vec<Custom>,
}
#[derive(serde::Deserialize)]
struct Custom {
    id: String,
    title: String,
    exe: String,
    #[serde(default)]
    tags: String,
    #[serde(default)]
    types: Vec<String>,
}
fn program(s: &str) -> bool {
    let p = Path::new(s);
    p.is_absolute() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) && p.is_file()
}
fn find_app(id: &str, s: &str, r: &Rules) -> Option<String> {
    if s.is_empty() {
        return Some(String::new());
    }
    if let Some(p) = r.paths.get(id) {
        return program(p).then(|| p.clone());
    }
    if program(s) {
        return Some(s.to_owned());
    }
    let name = Path::new(s).file_name()?.to_str()?;
    if let Some(p) = installed::registered(name) {
        return Some(p);
    }
    let scoop = std::env::var_os("SCOOP")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("scoop")));
    if let Some(root) = scoop {
        let app = match id {
            "send" => "localsend",
            "mpv" => "mpv.net",
            "zip" | "extract" => "7zip",
            "note" => "notepad4",
            "code" => "vscode",
            "vlc" => "vlc",
            "xn" => "xnviewmp",
            _ => "",
        };
        if !app.is_empty() {
            let p = root.join("apps").join(app).join("current").join(name);
            if p.is_file() {
                return Some(p.display().to_string());
            }
        }
    }
    if id == "ps" {
        let mut dirs = fs::read_dir(PathBuf::from(std::env::var_os("ProgramFiles")?).join("Adobe"))
            .ok()?
            .flatten()
            .filter(|d| {
                d.file_name()
                    .to_string_lossy()
                    .starts_with("Adobe Photoshop")
            })
            .map(|d| d.path().join(name))
            .filter(|p| p.is_file())
            .collect::<Vec<_>>();
        dirs.sort();
        return dirs.pop().map(|p| p.display().to_string());
    }
    None
}
#[derive(serde::Deserialize, serde::Serialize)]
#[serde(untagged)]
enum Stat {
    Old(u64),
    Timed { count: u64, day: u64 },
}
fn day() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        / 86400
}
impl Stat {
    fn count(&self) -> u64 {
        match self {
            Self::Old(c) | Self::Timed { count: c, .. } => *c,
        }
    }
    fn weight(&self, now: u64) -> u64 {
        let age = match self {
            Self::Old(_) => 30,
            Self::Timed { day, .. } => now.saturating_sub(*day),
        };
        self.count().min(200) * 10 / (1 + age / 7) + 28u64.saturating_sub(age)
    }
}
type Counts = BTreeMap<String, Stat>;
fn usage() -> PathBuf {
    model::config_path().with_file_name("action-usage.json")
}
fn counts() -> Counts {
    fs::read(usage())
        .ok()
        .and_then(|s| serde_json::from_slice(&s).ok())
        .unwrap_or_default()
}
fn remember(key: String) {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = LOCK.lock().unwrap();
    let mut c = counts();
    let count = c.get(&key).map(Stat::count).unwrap_or(0).saturating_add(1);
    c.insert(key, Stat::Timed { count, day: day() });
    let temp = usage().with_extension("tmp");
    if fs::write(&temp, serde_json::to_vec_pretty(&c).unwrap()).is_ok() {
        let _ = fs::rename(temp, usage());
    }
}
#[derive(Clone)]
struct Action {
    id: String,
    title: String,
    detail: &'static str,
    tags: String,
    exe: String,
    hits: u64,
}
#[derive(Default)]
pub struct Board {
    pub files: Vec<Item>,
    pub review: bool,
    pub summary: String,
    group: &'static str,
    choices: Vec<Action>,
}
fn accepts(types: &[String], files: &[Item]) -> bool {
    types.is_empty()
        || files.iter().all(|i| {
            types.iter().any(|t| {
                t == category(&i.path, i.kind == Kind::Folder)
                    || (i.kind != Kind::Folder
                        && Path::new(&i.path)
                            .extension()
                            .is_some_and(|e| e.eq_ignore_ascii_case(t.trim_start_matches('.'))))
            })
        })
}
fn category(path: &str, dir: bool) -> &'static str {
    if dir {
        return "folder";
    }
    match Path::new(path)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_lowercase()
        .as_str()
    {
        "zip" | "7z" | "rar" | "tar" | "gz" | "xz" | "bz2" | "tgz" | "iso" | "cab" => "archive",
        "jpg" | "jpeg" | "tiff" | "tif" | "png" | "webp" | "gif" | "bmp" | "psd" | "cr2"
        | "cr3" | "arw" | "nef" | "dng" | "heic" | "raf" | "avif" => "photo",
        "mp4" | "avi" | "mov" | "mkv" | "wav" | "mp3" | "flac" | "m4a" | "webm" | "wmv" | "aac"
        | "m4v" => "media",
        "txt" | "csv" | "md" | "log" | "html" | "js" | "ts" | "py" | "rs" | "json" | "css"
        | "toml" | "xml" | "yaml" | "yml" | "ini" | "srt" | "ass" => "text",
        _ => "file",
    }
}
impl Board {
    pub fn new(paths: Vec<String>) -> Self {
        let files: Vec<_> = paths
            .into_iter()
            .map(|p| {
                let dir = Path::new(&p).is_dir();
                Item::file(p, dir)
            })
            .collect();
        let mut types = files
            .iter()
            .map(|i| category(&i.path, i.kind == Kind::Folder));
        let first = types.next().unwrap_or("file");
        let group = if types.all(|v| v == first) {
            first
        } else {
            "mixed"
        };
        let summary = files
            .iter()
            .take(6)
            .map(|i| i.name.as_str())
            .collect::<Vec<_>>()
            .join("   ·   ");
        let history = counts();
        let mut choices = Vec::new();
        let rules: Rules = fs::read(model::config_path().with_file_name("actions.json"))
            .ok()
            .and_then(|v| serde_json::from_slice(&v).ok())
            .unwrap_or_default();
        let mut add = |id: &str, title: &str, detail: &'static str, tags: &str, exe: &str| {
            if rules.hidden.iter().any(|v| v == id) {
                return;
            }
            let Some(exe) = find_app(id, exe, &rules) else {
                return;
            };
            let hits = history
                .get(&format!("{group}/{id}"))
                .map(|v| v.weight(day()))
                .unwrap_or(0);
            choices.push(Action {
                id: id.into(),
                title: title.into(),
                detail,
                tags: tags.into(),
                exe,
                hits,
            });
        };
        let pf = std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".into());
        let local = std::env::var("LOCALAPPDATA").unwrap_or_default();
        let seven = format!(r"{pf}\7-Zip\7z.exe");
        let band = &format!(r"{pf}\Bandizip\Bandizip.exe");
        if group == "archive" {
            add(
                "extract",
                "解压到同名文件夹",
                "7-Zip   ·   每个压缩包新建独立目录",
                "jy unzip extract 7z",
                &seven,
            );
            add(
                "bx",
                "用 Bandizip 解压",
                "选择解压位置与选项",
                "jy bz unzip extract",
                band,
            );
        }
        add(
            "send",
            "通过 LocalSend 发送",
            "加入发送列表，再手动选择接收设备",
            "fs ls 分享 局域网 send",
            &format!(r"{pf}\LocalSend\localsend_app.exe"),
        );
        match group {
            "photo" => {
                add(
                    "ps",
                    "用 Photoshop 打开",
                    "编辑所选图片",
                    "ps 修图 编辑",
                    &format!(r"{pf}\Adobe\Adobe Photoshop 2026\Photoshop.exe"),
                );
                add(
                    "irfan",
                    "用 IrfanView 打开",
                    "查看图片",
                    "看图",
                    &format!(r"{pf}\IrfanView\i_view64.exe"),
                );
                add(
                    "xn",
                    "用 XnView MP 打开",
                    "浏览图片",
                    "看图",
                    &format!(r"{pf}\XnViewMP\xnviewmp.exe"),
                );
            }
            "media" => {
                add(
                    "vlc",
                    "用 VLC 播放",
                    "视频与音频",
                    "bf",
                    &format!(r"{pf}\VideoLAN\VLC\vlc.exe"),
                );
                add(
                    "pot",
                    "用 PotPlayer 播放",
                    "视频与音频",
                    "bf",
                    &format!(r"{pf}\DAUM\PotPlayer\PotPlayerMini64.exe"),
                );
                add(
                    "mpv",
                    "用 mpv.net 播放",
                    "视频与音频",
                    "bf",
                    &format!(r"{pf}\mpv.net\mpvnet.exe"),
                );
            }
            "text" | "folder" => {
                if group == "text" {
                    add(
                        "note",
                        "用 Notepad4 打开",
                        "编辑文本",
                        "记事本 bj",
                        &format!(r"{pf}\Notepad4\Notepad4.exe"),
                    );
                }
                add(
                    "code",
                    "用 VS Code 打开",
                    "编辑文件或工作区",
                    "vscode 编辑",
                    &format!(r"{local}\Programs\Microsoft VS Code\Code.exe"),
                );
                add(
                    "cursor",
                    "用 Cursor 打开",
                    "编辑文件或工作区",
                    "编辑",
                    &format!(r"{local}\Programs\cursor\Cursor.exe"),
                );
            }
            _ => {}
        }
        if files.len() == 1 && group != "folder" {
            add(
                "open",
                "打开方式…",
                "从系统关联的应用中选择",
                "选择软件打开 dkfs open with",
                "",
            );
        }
        add(
            "pick",
            "选择程序打开…",
            "浏览 .exe，将所选项目一起交给该程序",
            "打开方式 选择软件 dkfs open with",
            "",
        );
        if !files.is_empty() && files.iter().all(|i| Path::new(&i.path).parent().is_some()) {
            if files
                .iter()
                .all(|i| Path::new(&i.path).parent() == Path::new(&files[0].path).parent())
            {
                add(
                    "zip",
                    "压缩为 ZIP",
                    "7-Zip   ·   保存到原目录，重名自动编号",
                    "ys zip 打包 7z",
                    &seven,
                );
            }
            add(
                "cd",
                "用 Bandizip 压缩…",
                "设置压缩格式、文件名和密码",
                "ys bz zip 打包",
                band,
            );
        }
        add(
            "paths",
            "复制完整路径",
            "每行一个路径",
            "fzlj copy path",
            "",
        );
        add(
            "names",
            "复制文件名",
            "保留扩展名，每行一个名称",
            "fz copy name",
            "",
        );
        if files.len() == 1 {
            add(
                "reveal",
                "打开所在文件夹",
                "在资源管理器中定位",
                "定位 folder",
                "",
            );
            add("props", "查看属性", "Windows 文件属性", "sx properties", "");
        }
        for custom in &rules.actions {
            if custom.id.is_empty()
                || !custom
                    .id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
                || custom.title.trim().is_empty()
                || !program(&custom.exe)
            {
                continue;
            }
            if accepts(&custom.types, &files) {
                add(
                    &format!("custom-{}", custom.id),
                    &custom.title,
                    "自定义动作",
                    &custom.tags,
                    &custom.exe,
                );
            }
        }
        choices.sort_by_key(|a| {
            rules
                .order
                .iter()
                .position(|id| id == &a.id)
                .unwrap_or(usize::MAX)
        });
        for a in &mut choices {
            if let Some(n) = rules.order.iter().position(|id| id == &a.id) {
                a.hits = u64::MAX - n as u64;
            }
        }
        Self {
            files,
            summary,
            review: false,
            group,
            choices,
        }
    }
    pub fn filter(&self, q: &str) -> Vec<Item> {
        if self.review {
            return self.files.clone();
        }
        let mut out: Vec<_> = self
            .choices
            .iter()
            .enumerate()
            .filter_map(|(i, a)| {
                let rank = if q.is_empty() {
                    0
                } else {
                    let exact = a.title.eq_ignore_ascii_case(q);
                    let tag = a.tags.split_whitespace().any(|t| t.eq_ignore_ascii_case(q));
                    if exact {
                        20_000
                    } else if tag {
                        10_000
                    } else {
                        model::score(&a.title, q).max(
                            a.tags
                                .split_whitespace()
                                .filter_map(|t| model::score(t, q))
                                .max(),
                        )?
                    }
                };
                Some((
                    std::cmp::Reverse((rank, a.hits)),
                    Item {
                        index: i as i32,
                        name: a.title.clone(),
                        detail: a.detail.into(),
                        path: a.exe.clone(),
                        kind: Kind::App,
                        hwnd: 0,
                    },
                ))
            })
            .collect();
        out.sort_by_key(|r| r.0);
        out.into_iter().map(|r| r.1).collect()
    }
}
fn unique(base: &Path, ext: &str, n: u32) -> PathBuf {
    let mut name = base.as_os_str().to_owned();
    if n > 1 {
        name.push(format!(" ({n})"))
    }
    name.push(ext);
    PathBuf::from(name)
}
fn fresh(base: &Path) -> std::io::Result<PathBuf> {
    for n in 1..=10000 {
        let dest = unique(base, "", n);
        match fs::create_dir(&dest) {
            Ok(()) => return Ok(dest),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
}
fn archive(exe: &str, paths: &[String], zip: bool) -> std::io::Result<()> {
    if paths.is_empty() {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    let run = |cmd: &mut Command| {
        if cmd
            .creation_flags(0x08000000)
            .stdin(std::process::Stdio::null())
            .status()?
            .success()
        {
            Ok(())
        } else {
            Err(std::io::Error::other("7-Zip"))
        }
    };
    if zip {
        let base = Path::new(&paths[0]);
        let parent = base.parent().ok_or(std::io::ErrorKind::InvalidInput)?;
        let tmp = fresh(&parent.join(".LiteLauncher-zip"))?;
        let file = tmp.join("new.zip");
        let result = run(Command::new(exe)
            .current_dir(parent)
            .args(["a", "-tzip", "-spd"])
            .arg(&file)
            .arg("--")
            .args(paths))
        .and_then(|_| {
            for n in 1..=10000 {
                let dest = unique(base, ".zip", n);
                if unsafe {
                    MoveFileW(
                        wide(&file.to_string_lossy()).as_ptr(),
                        wide(&dest.to_string_lossy()).as_ptr(),
                    )
                } != 0
                {
                    return Ok(());
                }
                let e = std::io::Error::last_os_error();
                if e.kind() != std::io::ErrorKind::AlreadyExists {
                    return Err(e);
                }
            }
            Err(std::io::ErrorKind::AlreadyExists.into())
        });
        let _ = fs::remove_dir(&tmp);
        result
    } else {
        for p in paths {
            let path = Path::new(p);
            let dest = fresh(&path.with_extension(""))?;
            run(Command::new(exe)
                .args(["x", "-aos", "-spd"])
                .arg(format!("-o{}", dest.display()))
                .arg("--")
                .arg(path))?;
        }
        Ok(())
    }
}
use windows_sys::Win32::Storage::FileSystem::MoveFileW;
unsafe fn dispatch(a: &Action, items: &[Item]) -> Result<bool, String> {
    let paths = items.iter().map(|i| i.path.clone()).collect::<Vec<_>>();
    if paths.is_empty() {
        return Err("没有已选文件".into());
    }
    if paths.iter().any(|s| !Path::new(s).exists()) {
        return Err("选中文件已移动或不可用".into());
    }
    let mut cmd = Command::new(&a.exe);
    match a.id.as_str() {
        "zip" | "extract" => {
            return archive(&a.exe, &paths, a.id == "zip")
                .map(|_| true)
                .map_err(|_| "7-Zip 未全部完成，请检查权限、密码和输出目录".into())
        }
        "pick" => {
            let exe = match dial::choose(null_mut(), true) {
                Ok(s) => s,
                Err(e) if e.code().0 as u32 == 0x800704c7 => return Ok(false),
                Err(_) => return Err("无法选择程序".into()),
            };
            if !exe.to_ascii_lowercase().ends_with(".exe") {
                return Err("请选择 .exe 程序".into());
            }
            cmd = Command::new(exe);
        }
        "open" | "props" | "reveal" => return actions::file_shell(&a.id, &items[0]),
        "cd" => {
            cmd.arg("cd").arg(format!("{}.zip", paths[0]));
        }
        "bx" => {
            cmd.args(["bx", "-target:dlg"]);
        }
        _ => {}
    }
    cmd.args(paths)
        .spawn()
        .map(|_| true)
        .map_err(|e| format!("无法启动程序：{e}"))
}
impl App {
    pub unsafe fn review(&mut self) {
        self.selection.review = !self.selection.review;
        SendMessageW(self.edit, 0xcf, self.selection.review as usize, 0);
        self.refresh();
        SetFocus(self.edit);
        self.redraw();
    }
    pub unsafe fn run_action(&mut self) {
        if self.selection.review {
            self.review();
            return;
        }
        let Some(i) = self.selected() else { return };
        let Some(a) = self.selection.choices.get(i.index as usize).cloned() else {
            return;
        };
        let board = std::mem::take(&mut self.selection);
        let key = format!("{}/{}", board.group, a.id);
        self.hide();
        if matches!(a.id.as_str(), "paths" | "names") {
            let s = board
                .files
                .iter()
                .map(|f| {
                    if a.id == "paths" {
                        f.path.as_str()
                    } else {
                        f.name.as_str()
                    }
                })
                .collect::<Vec<_>>()
                .join("\r\n");
            if actions::clipboard(self.h, &s) {
                self.notice(if a.id == "paths" {
                    "已复制路径"
                } else {
                    "已复制文件名"
                });
                thread::spawn(move || remember(key));
            } else {
                self.notice("剪贴板写入失败");
            }
            return;
        }
        thread::spawn(move || {
            use windows::Win32::System::Com::*;
            let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            match dispatch(&a, &board.files) {
                Ok(true) => {
                    remember(key);
                    if matches!(a.id.as_str(), "zip" | "extract") {
                        box_post(NOTICE, "7-Zip 已完成，文件保存在原目录".to_string());
                    }
                }
                Ok(false) => {}
                Err(e) => box_post(NOTICE, e),
            }
            if init.is_ok() {
                CoUninitialize();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn action(id: &'static str, title: &'static str, tags: &'static str, hits: u64) -> Action {
        Action {
            id: id.into(),
            title: title.into(),
            tags: tags.into(),
            detail: "",
            exe: String::new(),
            hits,
        }
    }
    #[test]
    fn exact_action_alias_beats_fuzzy_history() {
        let b = Board {
            choices: vec![
                action("send", "通过 LocalSend 发送", "fs ls 分享 局域网 send", 999),
                action("extract", "解压到同名文件夹", "jy unzip extract 7z", 0),
                action("bx", "用 Bandizip 解压", "jy bz unzip extract", 0),
            ],
            ..Default::default()
        };
        assert_eq!(b.filter("jy")[0].index, 1);
        assert_eq!(b.filter("解压到同名文件夹")[0].index, 1);
        assert_eq!(b.filter("")[0].index, 0);
    }
    #[test]
    fn empty_selection_does_not_panic() {
        let _ = Board::new(vec![]);
        assert!(archive("", &[], true).is_err());
    }
}

#[test]
fn recent_usage() {
    assert!(
        Stat::Timed { count: 3, day: 100 }.weight(100)
            > Stat::Timed { count: 3, day: 20 }.weight(100)
    );
}

#[test]
fn filters_custom_types() {
    let files = [
        Item::file("a.JPG".into(), false),
        Item::file("b.png".into(), false),
    ];
    assert!(accepts(&["photo".into()], &files));
    assert!(accepts(&["jpg".into(), ".png".into()], &files));
    assert!(!accepts(&["jpg".into()], &files));
    assert!(!accepts(
        &["jpg".into()],
        &[Item::file("dir.jpg".into(), true)]
    ));
    assert!(!program("relative.exe"));
}
