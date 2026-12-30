use crate::{
    model::Item,
    win::{class, module, wide},
};
use std::{
    cell::{Cell, RefCell},
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*, System::DataExchange::COPYDATASTRUCT, UI::WindowsAndMessaging::*,
};
const TOKEN: usize = 0x51754332;
thread_local! {static REPLY:RefCell<Option<Vec<Item>>>=const{RefCell::new(None)};static EXPECT:Cell<usize>=const{Cell::new(0)};}
fn u32_at(b: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        b.get(off..off.checked_add(4)?)?.try_into().ok()?,
    ))
}
fn parse(buf: &[u8]) -> Option<Vec<Item>> {
    let n = u32_at(buf, 4)? as usize;
    let flags = u32_at(buf, 12)?;
    if flags != 4 || n > 1000 || 20usize.checked_add(n.checked_mul(8)?)? > buf.len() {
        return None;
    }
    let mut out = Vec::new();
    for i in 0..n {
        let flags = u32_at(buf, 20 + i * 8)?;
        let off = u32_at(buf, 24 + i * 8)? as usize;
        let len = u32_at(buf, off)? as usize;
        let start = off.checked_add(4)?;
        let end = start.checked_add(len.checked_mul(2)?)?;
        if end.checked_add(2)? > buf.len() {
            return None;
        }
        let w: Vec<u16> = buf[start..end]
            .chunks_exact(2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
            .collect();
        let path = String::from_utf16_lossy(&w);
        out.push(Item::file(path, flags & 1 != 0));
    }
    Some(out)
}
unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == WM_COPYDATA && l != 0 && EXPECT.with(|e| e.get()) == w {
        let cd = &*(l as *const COPYDATASTRUCT);
        if cd.dwData == TOKEN && cd.cbData <= 4 * 1024 * 1024 && !cd.lpData.is_null() {
            let buf = std::slice::from_raw_parts(cd.lpData as *const u8, cd.cbData as usize);
            REPLY.with(|r| *r.borrow_mut() = parse(buf));
            return 1;
        }
    }
    DefWindowProcW(h, msg, w, l)
}
fn find() -> HWND {
    unsafe {
        let h = FindWindowW(wide("EVERYTHING_TASKBAR_NOTIFICATION").as_ptr(), null());
        if !h.is_null() {
            return h;
        }
        unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> i32 {
            if class(h)
                .to_ascii_uppercase()
                .starts_with("EVERYTHING_TASKBAR_NOTIFICATION")
            {
                *(l as *mut HWND) = h;
                0
            } else {
                1
            }
        }
        let mut out: HWND = null_mut();
        EnumWindows(Some(cb), &mut out as *mut _ as LPARAM);
        out
    }
}
pub fn search(q: &str, limit: u32) -> Result<Vec<Item>, String> {
    unsafe {
        let server = find();
        if server.is_null() {
            return Err("Everything 未运行或当前实例不可访问".into());
        }
        let cn = wide("LiteLauncher.Ipc");
        let mut wc = WNDCLASSW::default();
        wc.lpfnWndProc = Some(proc);
        wc.hInstance = module();
        wc.lpszClassName = cn.as_ptr();
        RegisterClassW(&wc);
        let h = CreateWindowExW(
            0,
            cn.as_ptr(),
            null(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            null_mut(),
            module(),
            null(),
        );
        if h.is_null() {
            return Err("无法创建 Everything IPC 窗口".into());
        }
        EXPECT.with(|c| c.set(server as usize));
        REPLY.with(|r| *r.borrow_mut() = None);
        let mut payload = Vec::new();
        for x in [h as usize as u32, TOKEN as u32, 0, 0, limit.min(100), 4, 1] {
            payload.extend_from_slice(&x.to_le_bytes())
        }
        for x in q.encode_utf16().chain(Some(0)) {
            payload.extend_from_slice(&x.to_le_bytes())
        }
        let copy = COPYDATASTRUCT {
            dwData: 18,
            cbData: payload.len() as u32,
            lpData: payload.as_mut_ptr() as _,
        };
        let mut ret = 0;
        let success = SendMessageTimeoutW(
            server,
            WM_COPYDATA,
            h as WPARAM,
            &copy as *const _ as LPARAM,
            SMTO_ABORTIFHUNG,
            500,
            &mut ret,
        ) != 0
            && ret != 0;
        let result = if success {
            let dl = Instant::now() + Duration::from_millis(1200);
            loop {
                if let Some(v) = REPLY.with(|r| r.borrow_mut().take()) {
                    break Ok(v);
                }
                if Instant::now() >= dl {
                    break Err("Everything 查询超时".into());
                }
                let mut m = MSG::default();
                while PeekMessageW(&mut m, h, 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
                if REPLY.with(|r| r.borrow().is_none()) {
                    MsgWaitForMultipleObjectsEx(0, null(), 30, QS_SENDMESSAGE, MWMO_INPUTAVAILABLE);
                }
            }
        } else {
            Err("Everything IPC 拒绝查询（可能权限不一致）".into())
        };
        DestroyWindow(h);
        EXPECT.with(|c| c.set(0));
        result
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_utf16() {
        let mut b = Vec::new();
        for n in [1u32, 1, 0, 4, 1, 0, 28, 3] {
            b.extend(n.to_le_bytes())
        }
        for n in "a中文".encode_utf16().chain(Some(0)) {
            b.extend(n.to_le_bytes())
        }
        let a = parse(&b).unwrap();
        assert_eq!(a[0].path, "a中文");
        assert!(parse(&b[..23]).is_none());
    }
}
