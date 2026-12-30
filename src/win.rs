use crate::model::{Item, Kind};
use std::{
    ffi::OsStr,
    os::windows::ffi::OsStrExt,
    path::Path,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Dwm::*,
    System::{LibraryLoader::*, Threading::*},
    UI::{Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
};
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
pub fn wide_os(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(Some(0)).collect()
}
pub fn from_wide(s: &[u16]) -> String {
    String::from_utf16_lossy(&s[..s.iter().position(|&c| c == 0).unwrap_or(s.len())])
}
pub fn module() -> HINSTANCE {
    unsafe { GetModuleHandleW(null()) }
}
pub fn class(h: HWND) -> String {
    let mut b = [0u16; 256];
    unsafe { GetClassNameW(h, b.as_mut_ptr(), b.len() as i32) };
    from_wide(&b)
}
pub fn title(h: HWND) -> String {
    let mut b = vec![0u16; unsafe { GetWindowTextLengthW(h) }.clamp(0, 4096) as usize + 1];
    unsafe { GetWindowTextW(h, b.as_mut_ptr(), b.len() as i32) };
    from_wide(&b)
}
pub fn process_path(h: HWND) -> String {
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(h, &mut pid);
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if p.is_null() {
            return String::new();
        }
        let mut buf = vec![0u16; 2048];
        let mut n = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(p, 0, buf.as_mut_ptr(), &mut n);
        CloseHandle(p);
        if ok != 0 {
            String::from_utf16_lossy(&buf[..n as usize])
        } else {
            String::new()
        }
    }
}
pub fn own(h: HWND) -> bool {
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(h, &mut pid);
        pid == GetCurrentProcessId()
    }
}
pub fn windows() -> Vec<Item> {
    unsafe extern "system" fn enum_cb(h: HWND, l: LPARAM) -> i32 {
        if own(h) || IsWindowVisible(h) == 0 {
            return 1;
        }
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
        if ex & WS_EX_TOOLWINDOW != 0 && ex & WS_EX_APPWINDOW == 0 {
            return 1;
        }
        if !GetWindow(h, GW_OWNER).is_null() && ex & WS_EX_APPWINDOW == 0 {
            return 1;
        }
        let mut cloak = 0u32;
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED as u32, &mut cloak as *mut _ as _, 4);
        if cloak != 0 {
            return 1;
        }
        let t = title(h);
        if t.trim().is_empty() {
            return 1;
        }
        let exe = process_path(h);
        let name = Path::new(&exe)
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let detail = if name.is_empty() { class(h) } else { name };
        let out = &mut *(l as *mut Vec<Item>);
        out.push(Item {
            name: t,
            detail,
            path: exe,
            kind: Kind::Window,
            hwnd: h as usize,
            index: 0,
        });
        1
    }
    let mut out = Vec::new();
    unsafe { EnumWindows(Some(enum_cb), &mut out as *mut _ as LPARAM) };
    out
}
pub fn activate(h: HWND) -> bool {
    unsafe {
        if IsWindow(h) == 0 {
            return false;
        }
        if IsIconic(h) != 0 {
            ShowWindowAsync(h, SW_RESTORE);
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        SetForegroundWindow(h) != 0 || GetForegroundWindow() == h
    }
}
pub fn shell_open(path: &str) -> bool {
    unsafe {
        let p = wide(path);
        let verb = wide("open");
        let cwd = Path::new(path)
            .parent()
            .filter(|p| p.is_dir())
            .map(|p| wide_os(p.as_os_str()));
        let ret = ShellExecuteW(
            null_mut(),
            verb.as_ptr(),
            p.as_ptr(),
            null(),
            cwd.as_ref().map_or(null(), |p| p.as_ptr()),
            SW_SHOWNORMAL,
        );
        ret as isize > 32
    }
}
pub fn arke_path() -> Option<String> {
    let p =
        std::env::var_os("LOCALAPPDATA").map(|s| Path::new(&s).join(r"Programs\Arke\arke.exe"))?;
    p.is_file().then(|| p.to_string_lossy().into_owned())
}
pub fn arke_command(req: &serde_json::Value) -> Result<serde_json::Value, String> {
    use std::{
        io::Write,
        os::windows::process::CommandExt,
        process::{Command, Stdio},
    };
    let exe = arke_path().ok_or("未找到 Arke")?;
    let mut child = Command::new(exe)
        .args(["--api", "-"])
        .creation_flags(0x08000000)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(req.to_string().as_bytes())
            .map_err(|e| e.to_string())?
    };
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    serde_json::from_slice(&out.stdout).map_err(|e| e.to_string())
}
pub fn search_files(backend: &str, q: &str) -> Result<Vec<Item>, String> {
    let hits = match backend {
        "arke" => arke_search(q),
        "everything" => crate::everything::search(q, 50),
        _ => Err("不支持的文件搜索后端，请在托盘中选择 Arke 或 Everything".into()),
    }?;
    Ok(crate::system_folders::prioritize(q, hits))
}
pub fn arke_search(q: &str) -> Result<Vec<Item>, String> {
    arke_search_kind(q, false)
}
pub fn arke_search_folders(q: &str) -> Result<Vec<Item>, String> {
    arke_search_kind(q, true)
}
fn arke_search_kind(q: &str, folder_only: bool) -> Result<Vec<Item>, String> {
    let req = if folder_only {
        serde_json::json!({"v":1,"cmd":"search","query":q,"limit":100,"kind":"folder"})
    } else {
        serde_json::json!({"v":1,"cmd":"search","query":q,"limit":50})
    };
    let v = arke_command(&req)?;
    if let Some(err) = v.get("error") {
        return Err(match err.get("code").and_then(|v| v.as_str()) {
            Some("unavailable") => "请启动 Arke 后台并检查「搜索此电脑」索引".into(),
            _ => err
                .get("message")
                .and_then(|v| v.as_str())
                .unwrap_or("Arke 查询未完成")
                .to_owned(),
        });
    }
    let Some(hits) = v
        .get("hits")
        .or_else(|| v.get("results"))
        .and_then(|x| x.as_array())
    else {
        return Err("Arke 未提供搜索结果".into());
    };
    Ok(hits
        .iter()
        .filter_map(|i| {
            let p = i.get("path")?.as_str()?.to_owned();
            let folder = i.get("kind").and_then(|s| s.as_str()) == Some("folder")
                || i.get("is_dir").and_then(|v| v.as_bool()) == Some(true);
            Some(Item::file(p, folder))
        })
        .collect())
}
pub fn arke_folders() -> Vec<String> {
    let Ok(v) = arke_command(&serde_json::json!({"v":1,"cmd":"state","selection":false})) else {
        return Vec::new();
    };
    let mut ranked = Vec::new();
    if let Some(ws) = v.get("windows").and_then(|x| x.as_array()) {
        for w in ws {
            if let Some(ts) = w.get("tabs").and_then(|x| x.as_array()) {
                for t in ts {
                    if let Some(ps) = t.get("panes").and_then(|x| x.as_array()) {
                        for p in ps {
                            let Some(loc) = p.get("location") else {
                                continue;
                            };
                            if loc.get("kind").and_then(|x| x.as_str()) != Some("folder") {
                                continue;
                            }
                            let Some(path) = loc.get("path").and_then(|x| x.as_str()) else {
                                continue;
                            };
                            let score = 8
                                * (w.get("active").and_then(|x| x.as_bool()) == Some(true)) as u8
                                + 4 * (t.get("active").and_then(|x| x.as_bool()) == Some(true))
                                    as u8
                                + 2 * (p.get("active").and_then(|x| x.as_bool()) == Some(true))
                                    as u8;
                            ranked.push((score, path.to_owned()));
                        }
                    }
                }
            }
        }
    }
    ranked.sort_by(|a, b| b.0.cmp(&a.0));
    let mut out = Vec::new();
    for (_, path) in ranked {
        if !out.contains(&path) {
            out.push(path)
        }
    }
    out
}
pub fn arke_open(path: &str) -> bool {
    arke_command(&serde_json::json!({"v":1,"cmd":"open","path":path,"new_tab":true}))
        .map(|v| v.get("error").is_none())
        .unwrap_or(false)
}
pub fn open_item(i: &Item) -> bool {
    match i.kind {
        Kind::Window => activate(i.hwnd as HWND),
        Kind::Folder => arke_open(&i.path) || shell_open(&i.path),
        Kind::App => {
            if crate::steam::id(&i.path).is_some() {
                return shell_open(&i.path);
            }
            let p = Path::new(&i.path);
            let stem = p
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let running = windows().into_iter().find(|w| {
                !w.path.is_empty()
                    && (w.path.eq_ignore_ascii_case(&i.path)
                        || (p.extension().and_then(|s| s.to_str()) == Some("lnk")
                            && w.detail.eq_ignore_ascii_case(&stem)))
            });
            if let Some(w) = running {
                if activate(w.hwnd as HWND) {
                    return true;
                }
            }
            shell_open(&i.path)
        }
        Kind::File => shell_open(&i.path),
        Kind::Control => crate::uia::invoke(i),
    }
}
pub fn rect(h: HWND) -> RECT {
    let mut r = RECT::default();
    unsafe { GetWindowRect(h, &mut r) };
    r
}
pub fn cursor() -> POINT {
    let mut p = POINT::default();
    unsafe { GetCursorPos(&mut p) };
    p
}
pub fn is_dialog(h: HWND) -> bool {
    if h.is_null() || own(h) || class(h) != "#32770" {
        return false;
    }
    unsafe {
        #[derive(Default)]
        struct Controls {
            shell: bool,
            filename: bool,
            view: bool,
            address: bool,
            save_name: bool,
        }
        let mut found = Controls::default();
        unsafe extern "system" fn cb(h: HWND, lp: LPARAM) -> i32 {
            let controls = &mut *(lp as *mut Controls);
            let c = class(h);
            let id = GetDlgCtrlID(h);
            controls.shell |= matches!(
                c.as_str(),
                "SHELLDLL_DefView" | "DUIViewWndClassName" | "DirectUIHWND" | "ComboBoxEx32"
            );
            controls.filename |= matches!(id, 0x47c | 0x480);
            controls.view |= c == "SHELLDLL_DefView";
            controls.address |= c == "Address Band Root";
            // Modern Save As hosts its filename Edit inside a floating ComboBox.
            if c == "Edit" && id == 1001 {
                let parent = GetParent(h);
                controls.save_name |=
                    class(parent) == "ComboBox" && class(GetParent(parent)) == "FloatNotifySink";
            }
            1
        }
        if GetDlgItem(h, 1).is_null() {
            return false;
        }
        EnumChildWindows(h, Some(cb), &mut found as *mut _ as LPARAM);
        (found.shell && found.filename)
            || (found.view && found.address && found.save_name && !GetDlgItem(h, 2).is_null())
    }
}
fn send_keys(keys: &[(u16, u32)]) {
    unsafe {
        let mut inputs: Vec<INPUT> = keys
            .iter()
            .map(|(vk, flags)| {
                let mut inp = INPUT::default();
                inp.r#type = INPUT_KEYBOARD;
                inp.Anonymous.ki = KEYBDINPUT {
                    wVk: *vk,
                    wScan: 0,
                    dwFlags: *flags,
                    time: 0,
                    dwExtraInfo: 0,
                };
                inp
            })
            .collect();
        SendInput(
            inputs.len() as u32,
            inputs.as_mut_ptr(),
            std::mem::size_of::<INPUT>() as i32,
        );
    }
}
unsafe fn address_focus(dialog: HWND) -> Option<HWND> {
    let tid = GetWindowThreadProcessId(dialog, null_mut());
    let mut info = GUITHREADINFO::default();
    info.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
    if tid == 0
        || GetGUIThreadInfo(tid, &mut info) == 0
        || GetForegroundWindow() != dialog
        || info.hwndFocus.is_null()
        || IsChild(dialog, info.hwndFocus) == 0
        || class(info.hwndFocus) != "Edit"
    {
        return None;
    }
    let mut parent = GetParent(info.hwndFocus);
    while !parent.is_null() && parent != dialog {
        let c = class(parent).to_lowercase();
        if c.contains("address") || c.contains("breadcrumb") {
            return Some(info.hwndFocus);
        }
        parent = GetParent(parent);
    }
    None
}
pub fn jump_dialog(h: HWND, path: &str) -> Result<(), String> {
    if !is_dialog(h) || !Path::new(path).is_dir() {
        return Err("未识别到原生文件对话框或有效目录".into());
    }
    if unsafe { GetForegroundWindow() } != h {
        return Err("对话框不处于前台".into());
    }
    for _ in 0..25 {
        if unsafe { GetAsyncKeyState(VK_CONTROL as i32) } >= 0
            && unsafe { GetAsyncKeyState(VK_SHIFT as i32) } >= 0
        {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(12));
    }
    if unsafe { GetAsyncKeyState(VK_CONTROL as i32) } < 0
        || unsafe { GetAsyncKeyState(VK_SHIFT as i32) } < 0
    {
        return Err("请松开 Ctrl / Shift 后重试".into());
    }
    if unsafe { GetForegroundWindow() } != h {
        return Err("对话框已失焦".into());
    }
    send_keys(&[
        (VK_MENU, 0),
        (b'D' as u16, 0),
        (b'D' as u16, KEYEVENTF_KEYUP),
        (VK_MENU, KEYEVENTF_KEYUP),
    ]);
    // The address band is created asynchronously. Wait for stable focus instead of guessing its startup delay.
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(950);
    let mut last = None;
    let edit = loop {
        std::thread::sleep(std::time::Duration::from_millis(35));
        if unsafe { GetForegroundWindow() } != h {
            return Err("对话框已失焦".into());
        }
        let focus = unsafe { address_focus(h) };
        if let Some(edit) = focus.filter(|_| focus == last) {
            break edit;
        }
        last = focus;
        if std::time::Instant::now() >= deadline {
            return Err("地址栏无法安全确认，未写入".into());
        }
    };
    unsafe {
        let p = wide(path);
        let mut ret = 0;
        if SendMessageTimeoutW(
            edit,
            WM_SETTEXT,
            0,
            p.as_ptr() as LPARAM,
            SMTO_ABORTIFHUNG,
            350,
            &mut ret,
        ) == 0
            || ret == 0
        {
            return Err("地址栏无响应".into());
        }
        if GetForegroundWindow() != h {
            return Err("前台窗口变化，取消".into());
        }
    }
    for _ in 0..25 {
        if unsafe { GetAsyncKeyState(VK_CONTROL as i32) } >= 0
            && unsafe { GetAsyncKeyState(VK_SHIFT as i32) } >= 0
        {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(12));
    }
    if unsafe { GetAsyncKeyState(VK_CONTROL as i32) } < 0
        || unsafe { GetAsyncKeyState(VK_SHIFT as i32) } < 0
    {
        return Err("请松开 Ctrl / Shift 后重试".into());
    }
    if unsafe { GetForegroundWindow() } != h {
        return Err("对话框已失焦".into());
    }
    if unsafe { address_focus(h) } != Some(edit) {
        return Err("地址栏已失焦，取消跳转".into());
    }
    send_keys(&[(VK_RETURN, 0), (VK_RETURN, KEYEVENTF_KEYUP)]);
    Ok(())
}

/// Enumerate packaged apps via the shell's AppsFolder virtual namespace.
/// No background process or package file enumeration is involved.
pub fn packaged_apps() -> Vec<Item> {
    use windows::Win32::{
        Foundation::HWND as WH,
        System::Com::*,
        UI::Shell::{Common::STRRET, *},
    };
    unsafe {
        if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
            return vec![];
        }
        let result = (|| {
            let root = SHGetKnownFolderIDList(&FOLDERID_AppsFolder, 0, None).ok()?;
            let folder: windows::core::Result<IShellFolder> =
                SHBindToObject(None::<&IShellFolder>, root, None::<&IBindCtx>);
            CoTaskMemFree(Some(root as _));
            let folder = folder.ok()?;
            let mut enumerator = None;
            folder
                .EnumObjects(
                    WH::default(),
                    (SHCONTF_FOLDERS.0 | SHCONTF_NONFOLDERS.0) as u32,
                    &mut enumerator,
                )
                .ok()
                .ok()?;
            let enumerator = enumerator?;
            let mut out = Vec::new();
            for _ in 0..2000 {
                let mut ptr = [std::ptr::null_mut()];
                let mut got = 0;
                let result = enumerator.Next(&mut ptr, Some(&mut got));
                if result.is_err() || got == 0 || ptr[0].is_null() {
                    break;
                }
                let child = ptr[0];
                let label = (|| {
                    let mut n = STRRET::default();
                    folder.GetDisplayNameOf(child, SHGDN_NORMAL, &mut n).ok()?;
                    let mut nb = [0u16; 1024];
                    StrRetToBufW(&mut n, Some(child), &mut nb).ok()?;
                    let name = from_wide(&nb);
                    let mut t = STRRET::default();
                    folder
                        .GetDisplayNameOf(
                            child,
                            SHGDNF(SHGDN_FORPARSING.0 | SHGDN_INFOLDER.0),
                            &mut t,
                        )
                        .ok()?;
                    let mut tb = [0u16; 2048];
                    StrRetToBufW(&mut t, Some(child), &mut tb).ok()?;
                    let target = from_wide(&tb);
                    if target.is_empty() || name.is_empty() || !target.contains('!') {
                        return None;
                    }
                    let path = if target.starts_with("shell:") || target.starts_with("::{") {
                        target
                    } else {
                        format!("shell:AppsFolder\\{}", target)
                    };
                    Some(Item {
                        name,
                        detail: "Windows 应用".into(),
                        path,
                        kind: Kind::App,
                        hwnd: 0,
                        index: 0,
                    })
                })();
                CoTaskMemFree(Some(child as _));
                if let Some(i) = label {
                    out.push(i)
                }
            }
            Some(out)
        })()
        .unwrap_or_default();
        CoUninitialize();
        result
    }
}
