use crate::model::{Item, Kind};
use std::time::{Duration, Instant};
use windows::Win32::{Foundation::HWND, System::Com::*, UI::Accessibility::*};
struct Com;
impl Com {
    fn new() -> Option<Self> {
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok().ok()? };
        Some(Self)
    }
}
impl Drop for Com {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}
unsafe fn elements(hwnd: usize) -> Option<Vec<(String, IUIAutomationElement, String)>> {
    let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
    let root = uia.ElementFromHandle(HWND(hwnd as _)).ok()?;
    let walker = uia.ControlViewWalker().ok()?;
    let mut stack = Vec::new();
    if let Ok(child) = walker.GetFirstChildElement(&root) {
        stack.push(child)
    }
    let until = Instant::now() + Duration::from_millis(700);
    let mut out = Vec::new();
    let mut visited = 0;
    while let Some(e) = stack.pop() {
        if Instant::now() > until || visited > 400 {
            break;
        }
        visited += 1;
        if let Ok(s) = walker.GetNextSiblingElement(&e) {
            stack.push(s)
        }
        if let Ok(c) = walker.GetFirstChildElement(&e) {
            stack.push(c)
        }
        if !e.CurrentIsEnabled().map(|b| b.as_bool()).unwrap_or(false)
            || e.CurrentIsOffscreen().map(|b| b.as_bool()).unwrap_or(true)
        {
            continue;
        }
        let name = e
            .CurrentName()
            .ok()
            .map(|x| x.to_string())
            .unwrap_or_default();
        let typ = e
            .CurrentLocalizedControlType()
            .ok()
            .map(|s| s.to_string())
            .unwrap_or_default();
        if !name.trim().is_empty() && name.len() < 300 {
            let action = e
                .GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
                .is_ok()
                || e.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(
                    UIA_SelectionItemPatternId,
                )
                .is_ok()
                || e.CurrentIsKeyboardFocusable()
                    .map(|b| b.as_bool())
                    .unwrap_or(false);
            if action {
                out.push((name, e, typ))
            }
        }
    }
    Some(out)
}
pub fn scan(hwnd: usize) -> Vec<Item> {
    if hwnd == 0 {
        return Vec::new();
    }
    let Some(_com) = Com::new() else {
        return Vec::new();
    };
    unsafe {
        elements(hwnd)
            .unwrap_or_default()
            .into_iter()
            .enumerate()
            .map(|(index, (name, _, detail))| Item {
                name,
                detail,
                path: String::new(),
                kind: Kind::Control,
                hwnd,
                index: index as i32,
            })
            .collect()
    }
}
pub fn invoke(i: &Item) -> bool {
    let Some(_com) = Com::new() else { return false };
    unsafe {
        let Some(elems) = elements(i.hwnd) else {
            return false;
        };
        let Some((name, e, _)) = elems.get(i.index as usize) else {
            return false;
        };
        if name != &i.name {
            return false;
        }
        if let Ok(p) = e.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId) {
            return p.Invoke().is_ok();
        }
        if let Ok(p) =
            e.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId)
        {
            return p.Select().is_ok();
        }
        e.SetFocus().is_ok()
    }
}
