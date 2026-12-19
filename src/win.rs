//! Thin safe wrappers over the Win32 calls the tool needs.
//!
//! Everything here is best effort: a failing call returns `None` / `false` instead of panicking,
//! because the hook must never break Claude Code.

use std::collections::HashMap;
use std::ffi::c_void;
use std::path::PathBuf;

use windows_sys::core::{BOOL, PWSTR};
use windows_sys::Win32::Foundation::{CloseHandle, LocalFree, HANDLE, HWND, INVALID_HANDLE_VALUE, LPARAM};
use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::System::Console::{AttachConsole, FreeConsole, GetConsoleWindow, SetConsoleCtrlHandler};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Threading::{
    GetExitCodeProcess, GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::HiDpi::{GetDpiForSystem, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows_sys::Win32::UI::Shell::{CommandLineToArgvW, SHGetKnownFolderPath, FOLDERID_Documents};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetWindow, GetWindowPlacement, GetWindowTextW, GetWindowThreadProcessId, IsWindow,
    IsWindowVisible, PostMessageW, SetWindowPlacement, GW_OWNER, WINDOWPLACEMENT, WM_CLOSE,
};

use crate::entry::Placement;

pub const WT_CLASS: &str = "CASCADIA_HOSTING_WINDOW_CLASS";
const STILL_ACTIVE: u32 = 259;
const PROCESS_COMMAND_LINE_INFORMATION: u32 = 60;

#[link(name = "ntdll")]
extern "system" {
    fn NtQueryInformationProcess(h: HANDLE, class: u32, buf: *mut c_void, len: u32, ret: *mut u32) -> i32;
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn from_wide(buf: &[u16]) -> String {
    let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..n])
}

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}

fn open_process(pid: u32) -> Option<Handle> {
    if pid == 0 {
        return None;
    }
    let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if h.is_null() {
        None
    } else {
        Some(Handle(h))
    }
}

/// Make window coordinates physical pixels on every monitor (otherwise Get/SetWindowPlacement are
/// DPI-virtualized and a restored window lands in the wrong place on a scaled or second monitor).
pub fn set_dpi_aware() -> bool {
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) != 0 }
}

/// System DPI (96 = 100 %). Call after `set_dpi_aware`, otherwise Windows reports 96.
pub fn system_dpi() -> u32 {
    unsafe { GetDpiForSystem() }
}

#[derive(Clone, Debug)]
pub struct ProcInfo {
    pub ppid: u32,
    pub exe: String, // lower-case file name, e.g. "claude.exe"
}

/// pid -> (parent pid, exe name)
pub fn process_table() -> HashMap<u32, ProcInfo> {
    let mut map = HashMap::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap.is_null() || snap == INVALID_HANDLE_VALUE {
            return map;
        }
        let snap = Handle(snap);
        let mut pe: PROCESSENTRY32W = std::mem::zeroed();
        pe.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snap.0, &mut pe);
        while ok != 0 {
            map.insert(
                pe.th32ProcessID,
                ProcInfo { ppid: pe.th32ParentProcessID, exe: from_wide(&pe.szExeFile).to_lowercase() },
            );
            ok = Process32NextW(snap.0, &mut pe);
        }
    }
    map
}

/// Creation time of a process as a FILETIME value (100 ns since 1601), used to tell a live process
/// from a new one that re-used the same pid.
pub fn proc_ctime(pid: u32) -> Option<u64> {
    let h = open_process(pid)?;
    unsafe {
        let mut c = std::mem::zeroed();
        let mut e = std::mem::zeroed();
        let mut k = std::mem::zeroed();
        let mut u = std::mem::zeroed();
        if GetProcessTimes(h.0, &mut c, &mut e, &mut k, &mut u) == 0 {
            return None;
        }
        Some(((c.dwHighDateTime as u64) << 32) | c.dwLowDateTime as u64)
    }
}

/// True only if a process with this pid AND this creation time is running.
pub fn proc_alive(pid: u32, ctime: Option<u64>) -> bool {
    let Some(h) = open_process(pid) else { return false };
    let mut code = 0u32;
    let running = unsafe { GetExitCodeProcess(h.0, &mut code) != 0 && code == STILL_ACTIVE };
    drop(h);
    running && (ctime.is_none() || proc_ctime(pid) == ctime)
}

/// Full command line of another process (same user, no elevation needed).
pub fn proc_cmdline(pid: u32) -> Option<String> {
    let h = open_process(pid)?;
    unsafe {
        let mut need = 0u32;
        NtQueryInformationProcess(h.0, PROCESS_COMMAND_LINE_INFORMATION, std::ptr::null_mut(), 0, &mut need);
        if need == 0 || need > 1 << 20 {
            return None;
        }
        // u64 storage keeps the UNICODE_STRING header aligned
        let mut buf = vec![0u64; (need as usize).div_ceil(8)];
        let st = NtQueryInformationProcess(h.0, PROCESS_COMMAND_LINE_INFORMATION, buf.as_mut_ptr() as *mut c_void, need, &mut need);
        if st != 0 {
            return None;
        }
        // UNICODE_STRING { u16 Length; u16 MaximumLength; [pad]; PWSTR Buffer }
        let base = buf.as_ptr() as *const u8;
        let len = *(base as *const u16) as usize / 2;
        let ptr = *(base.add(std::mem::size_of::<usize>()) as *const *const u16);
        // the string must lie inside our buffer (the kernel places it right after the header)
        let start = base as usize;
        let end = start + buf.len() * 8;
        if ptr.is_null() || (ptr as usize) < start || (ptr as usize) + len * 2 > end {
            return None;
        }
        Some(String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len)))
    }
}

/// Full path of a process image.
pub fn proc_image(pid: u32) -> Option<String> {
    let h = open_process(pid)?;
    let mut buf = vec![0u16; 32768];
    let mut size = buf.len() as u32;
    unsafe {
        if QueryFullProcessImageNameW(h.0, 0, buf.as_mut_ptr(), &mut size) == 0 {
            return None;
        }
    }
    Some(String::from_utf16_lossy(&buf[..size as usize]))
}

/// Split a command line exactly like the C runtime / CommandLineToArgvW does.
pub fn split_cmdline(cmd: &str) -> Vec<String> {
    if cmd.trim().is_empty() {
        return Vec::new();
    }
    let w = wide(cmd);
    let mut n = 0i32;
    unsafe {
        let arr = CommandLineToArgvW(w.as_ptr(), &mut n);
        if arr.is_null() {
            return Vec::new();
        }
        let mut out = Vec::with_capacity(n as usize);
        for i in 0..n as usize {
            let p: PWSTR = *arr.add(i);
            let mut len = 0;
            while *p.add(len) != 0 {
                len += 1;
            }
            out.push(String::from_utf16_lossy(std::slice::from_raw_parts(p, len)));
        }
        LocalFree(arr as *mut c_void);
        out
    }
}

pub fn window_class(hwnd: i64) -> String {
    let mut b = [0u16; 256];
    let n = unsafe { GetClassNameW(hwnd as HWND, b.as_mut_ptr(), 256) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}

pub fn window_title(hwnd: i64) -> String {
    let mut b = [0u16; 512];
    let n = unsafe { GetWindowTextW(hwnd as HWND, b.as_mut_ptr(), 512) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}

pub fn is_window(hwnd: i64) -> bool {
    hwnd != 0 && unsafe { IsWindow(hwnd as HWND) != 0 }
}

pub fn window_pid(hwnd: i64) -> u32 {
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(hwnd as HWND, &mut pid);
    }
    pid
}

pub fn close_window(hwnd: i64) -> bool {
    unsafe { PostMessageW(hwnd as HWND, WM_CLOSE, 0, 0) != 0 }
}

/// HWND of the Windows Terminal window that hosts the console of process `pid`.
///
/// Windows Terminal runs every pane on a pseudo console; its (invisible) console window is owned by the
/// top-level terminal window. Attaching to the console of `pid` and asking for the owner of the console
/// window therefore gives the terminal window of that very pane, even with many terminal windows open.
/// The calling process loses its own console for this - only call it where no console output follows.
pub fn wt_window_of(pid: u32) -> Option<i64> {
    unsafe {
        FreeConsole();
        if AttachConsole(pid) == 0 {
            return None;
        }
        let con = GetConsoleWindow();
        let owner = if con.is_null() { std::ptr::null_mut() } else { GetWindow(con, GW_OWNER) };
        FreeConsole();
        if owner.is_null() {
            return None;
        }
        let h = owner as i64;
        if window_class(h) == WT_CLASS {
            Some(h)
        } else {
            None
        }
    }
}

/// The Windows Terminal window that hosts this process's own console.
pub fn own_wt_window() -> Option<i64> {
    unsafe {
        let con = GetConsoleWindow();
        if con.is_null() {
            return None;
        }
        let owner = GetWindow(con, GW_OWNER);
        let h = owner as i64;
        if !owner.is_null() && window_class(h) == WT_CLASS {
            Some(h)
        } else {
            None
        }
    }
}

pub fn get_placement(hwnd: i64) -> Option<Placement> {
    unsafe {
        let mut wp: WINDOWPLACEMENT = std::mem::zeroed();
        wp.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
        if GetWindowPlacement(hwnd as HWND, &mut wp) == 0 {
            return None;
        }
        let r = wp.rcNormalPosition;
        Some(Placement { show: wp.showCmd, rect: [r.left, r.top, r.right, r.bottom] })
    }
}

/// Apply a saved placement. Maximized stays maximized; minimized comes back as a normal window.
pub fn set_placement(hwnd: i64, pl: &Placement) -> bool {
    unsafe {
        let mut wp: WINDOWPLACEMENT = std::mem::zeroed();
        wp.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
        GetWindowPlacement(hwnd as HWND, &mut wp);
        wp.rcNormalPosition.left = pl.rect[0];
        wp.rcNormalPosition.top = pl.rect[1];
        wp.rcNormalPosition.right = pl.rect[2];
        wp.rcNormalPosition.bottom = pl.rect[3];
        wp.showCmd = if pl.show == 3 { 3 } else { 1 };
        wp.flags = 0;
        SetWindowPlacement(hwnd as HWND, &wp) != 0
    }
}

unsafe extern "system" fn enum_cb(h: HWND, lp: LPARAM) -> BOOL {
    let v = &mut *(lp as *mut Vec<i64>);
    if IsWindowVisible(h) != 0 && window_class(h as i64) == WT_CLASS {
        v.push(h as i64);
    }
    1
}

/// All visible Windows Terminal top-level windows.
pub fn wt_windows() -> Vec<i64> {
    let mut v: Vec<i64> = Vec::new();
    unsafe {
        EnumWindows(Some(enum_cb), &mut v as *mut Vec<i64> as LPARAM);
    }
    v
}

/// Documents folder (follows OneDrive / folder redirection).
pub fn documents_dir() -> Option<PathBuf> {
    unsafe {
        let mut p: PWSTR = std::ptr::null_mut();
        let hr = SHGetKnownFolderPath(&FOLDERID_Documents, 0, std::ptr::null_mut(), &mut p);
        if hr != 0 || p.is_null() {
            return None;
        }
        let mut len = 0;
        while *p.add(len) != 0 {
            len += 1;
        }
        let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, len));
        CoTaskMemFree(p as *const c_void);
        Some(PathBuf::from(s))
    }
}

/// Primary language of the Windows display language (0x19 = Russian).
pub fn ui_primary_lang() -> u16 {
    unsafe { GetUserDefaultUILanguage() & 0x3ff }
}

unsafe extern "system" fn ignore_ctrl(ctrl: u32) -> BOOL {
    // CTRL_C_EVENT = 0, CTRL_BREAK_EVENT = 1: the child (claude / the shell) handles them itself.
    // Close / logoff / shutdown fall through to the default handler.
    if ctrl <= 1 {
        1
    } else {
        0
    }
}

/// Keep this process alive on Ctrl+C / Ctrl+Break while a child owns the console.
/// A handler routine (unlike `SetConsoleCtrlHandler(NULL, TRUE)`) is NOT inherited by children.
pub fn ignore_ctrl_c() {
    unsafe {
        SetConsoleCtrlHandler(Some(ignore_ctrl), 1);
    }
}

// provided by the C runtime that Rust links anyway (static or dynamic)
extern "C" {
    fn _kbhit() -> i32;
    fn _getwch() -> u16;
}

/// Non-blocking key read from the console (None when no key is waiting).
pub fn read_key() -> Option<char> {
    unsafe {
        if _kbhit() != 0 {
            char::from_u32(_getwch() as u32)
        } else {
            None
        }
    }
}

// ------------------------------------------------------------------ registry (HKCU Run key)
pub mod reg {
    use super::wide;
    use windows_sys::Win32::System::Registry::{
        RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ,
    };

    pub const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

    pub fn get(subkey: &str, name: &str) -> Option<String> {
        let (k, n) = (wide(subkey), wide(name));
        let mut size = 0u32;
        unsafe {
            if RegGetValueW(HKEY_CURRENT_USER, k.as_ptr(), n.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), std::ptr::null_mut(), &mut size) != 0 {
                return None;
            }
            let mut buf = vec![0u16; (size as usize / 2) + 1];
            if RegGetValueW(HKEY_CURRENT_USER, k.as_ptr(), n.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr() as *mut _, &mut size) != 0 {
                return None;
            }
            Some(super::from_wide(&buf))
        }
    }

    pub fn set(subkey: &str, name: &str, value: &str) -> bool {
        let (k, n, v) = (wide(subkey), wide(name), wide(value));
        unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, k.as_ptr(), n.as_ptr(), REG_SZ, v.as_ptr() as *const _, (v.len() * 2) as u32) == 0 }
    }

    pub fn delete(subkey: &str, name: &str) -> bool {
        let (k, n) = (wide(subkey), wide(name));
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, k.as_ptr(), n.as_ptr()) == 0 }
    }
}
