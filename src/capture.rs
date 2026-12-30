use super::*;
use std::cell::Cell;
pub const START: u32 = WM_APP + 16;
pub const DONE: u32 = WM_APP + 17;
pub static FALLBACK: AtomicU8 = AtomicU8::new(0);
pub static ENABLED: AtomicU8 = AtomicU8::new(1);

// Record only the duration and target of isolated Ctrl taps. Never swallow a key.
#[derive(Default, Copy, Clone)]
struct Taps {
    down: Option<(u32, usize, u32)>,
    last: Option<(u32, usize, u32)>,
}
impl Taps {
    fn update(&mut self, key: u32, down: bool, t: u32, h: usize) -> bool {
        if !matches!(key, 0x11 | 0xa2 | 0xa3) {
            *self = Self::default();
            return false;
        }
        if down {
            if self.down.is_none() {
                self.down = Some((t, h, key));
            } else if self.down.is_some_and(|v| v.2 != key) {
                *self = Self::default();
            }
            return false;
        }
        let Some((start, source, k)) = self.down.take() else {
            self.last = None;
            return false;
        };
        if source != h || h == 0 || k != key || t.wrapping_sub(start) > 300 {
            self.last = None;
            return false;
        }
        if self
            .last
            .take()
            .is_some_and(|(prev, hwnd, vk)| hwnd == h && vk == key && t.wrapping_sub(prev) <= 420)
        {
            return true;
        }
        self.last = Some((t, h, key));
        false
    }
}
thread_local! {static TAPS:Cell<Taps>=Cell::new(Taps::default());}
pub fn cancel() {
    TAPS.with(|s| s.set(Taps::default()));
}
pub unsafe fn observe(key: u32, down: bool, t: u32) {
    if ENABLED.load(Ordering::Relaxed) == 0 {
        return;
    }
    if !matches!(key, 0x11 | 0xa2 | 0xa3) {
        cancel();
        return;
    }
    if [
        VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN, VK_LBUTTON, VK_RBUTTON, VK_MBUTTON,
    ]
    .into_iter()
    .any(|v| GetAsyncKeyState(v as i32) < 0)
    {
        cancel();
        return;
    }
    let hwnd = GetForegroundWindow() as usize;
    TAPS.with(|s| {
        let mut state = s.get();
        if state.update(key, down, t, hwnd) {
            post(START, hwnd, 0);
        }
        s.set(state);
    });
}
fn selected_arke(data: &serde_json::Value, h: usize) -> Option<Vec<String>> {
    let ws = data["windows"].as_array()?;
    let w = ws
        .iter()
        .find(|w| {
            let v = &w["hwnd"];
            v.as_u64().map(|n| n as usize).or_else(|| {
                v.as_str().and_then(|s| {
                    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
                        usize::from_str_radix(hex, 16).ok()
                    } else {
                        s.parse().ok()
                    }
                })
            }) == Some(h)
        })
        .or_else(|| {
            ws.iter()
                .find(|w| w["hwnd"].is_null() && w["active"] == true)
        })?;
    let tab = w["tabs"].as_array()?.iter().find(|t| t["active"] == true)?;
    let pane = tab["panes"]
        .as_array()?
        .iter()
        .find(|p| p["active"] == true)?;
    pane["selection"]
        .as_array()?
        .iter()
        .map(|v| v.as_str().map(str::to_owned))
        .collect()
}
unsafe fn shell_items(h: HWND, desktop: bool) -> windows::core::Result<Vec<String>> {
    use windows::{
        core::Interface,
        Win32::{
            System::{Com::*, Variant::VARIANT},
            UI::Shell::{
                IFolderView2, IShellBrowser, IShellWindows, SID_STopLevelBrowser, ShellWindows,
                SIGDN_FILESYSPATH, SWC_DESKTOP, SWFO_NEEDDISPATCH,
            },
        },
    };
    let shell: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)?;
    let count = if desktop { 1 } else { shell.Count()? };
    for i in 0..count {
        let dispatch = if desktop {
            let empty = VARIANT::default();
            let mut handle = 0;
            shell.FindWindowSW(&empty, &empty, SWC_DESKTOP, &mut handle, SWFO_NEEDDISPATCH)
        } else {
            shell.Item(&VARIANT::from(i))
        };
        let Ok(provider) = dispatch.and_then(|d| d.cast::<IServiceProvider>()) else {
            continue;
        };
        let Ok(browser) = provider.QueryService::<IShellBrowser>(&SID_STopLevelBrowser) else {
            continue;
        };
        let Ok(view) = browser.QueryActiveShellView() else {
            continue;
        };
        let Ok(v) = view.GetWindow() else {
            continue;
        };
        if !desktop && (GetAncestor(v.0, GA_ROOT) != h || IsWindowVisible(v.0) == 0) {
            continue;
        }
        let folder: IFolderView2 = view.cast()?;
        let array = folder.GetSelection(false)?;
        let mut paths = Vec::new();
        for n in 0..array.GetCount()? {
            let s = array.GetItemAt(n)?.GetDisplayName(SIGDN_FILESYSPATH)?;
            let path = s.to_string();
            CoTaskMemFree(Some(s.0 as _));
            paths.push(path?);
        }
        return Ok(paths);
    }
    Ok(vec![])
}
fn read(h: usize, class: &str) -> Result<Vec<String>, String> {
    let paths = if class == "ArkeWindow" {
        let v = win::arke_command(&serde_json::json!({"v":1,"cmd":"state","selection":true}))?;
        selected_arke(&v, h).unwrap_or_default()
    } else {
        unsafe {
            use windows::Win32::System::Com::*;
            let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let r = shell_items(h as HWND, matches!(class, "Progman" | "WorkerW"));
            if init.is_ok() {
                CoUninitialize();
            }
            r.unwrap_or_default()
        }
    };
    if paths.is_empty() {
        return Err("请先选中文件或文件夹，再双击 Ctrl".into());
    }
    if paths
        .iter()
        .any(|p| !Path::new(p).is_absolute() || !Path::new(p).exists())
    {
        return Err("所选内容包含无效路径或虚拟项目，请重新选择".into());
    }
    Ok(paths)
}
pub struct Reply {
    pub source: usize,
    pub result: Result<crate::file_actions::Board, String>,
}
pub unsafe fn start(source: usize) {
    let h = source as HWND;
    if ENABLED.load(Ordering::Relaxed) == 0 || h != GetForegroundWindow() || win::own(h) {
        return;
    }
    let class = win::class(h);
    if !matches!(
        class.as_str(),
        "ArkeWindow" | "CabinetWClass" | "ExploreWClass" | "Progman" | "WorkerW"
    ) {
        return;
    }
    thread::spawn(move || {
        let result = read(source, &class).map(crate::file_actions::Board::new);
        box_post(DONE, Reply { source, result });
    });
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn taps() {
        let mut t = Taps::default();
        for (vk, d, ms) in [
            (162, true, 1),
            (67, true, 10),
            (67, false, 19),
            (162, false, 22),
            (162, true, 40),
            (162, false, 50),
        ] {
            assert!(!t.update(vk, d, ms, 1));
        }
        t.update(162, true, 82, 1);
        assert!(t.update(162, false, 111, 1));
        t.update(162, true, 130, 1);
        assert!(!t.update(162, false, 140, 1));
        t.update(162, true, 150, 2);
        assert!(!t.update(162, false, 180, 2));
        t.update(162, true, 190, 2);
        assert!(!t.update(162, false, 580, 2));
    }
    #[test]
    fn exact_window_and_pane() {
        let v = serde_json::json!({"windows":[{"hwnd":"0xFF","active":true},{"hwnd":"0x11","tabs":[{"active":true,"panes":[{"active":false,"selection":["bad"]},{"active":true,"selection":["a","b"]}]}]}]});
        assert_eq!(selected_arke(&v, 17).unwrap(), ["a", "b"]);
        assert_eq!(selected_arke(&v, 22), None);
    }
}
