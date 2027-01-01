use std::ffi::c_void;
use std::path::Path;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_INSUFFICIENT_BUFFER, HANDLE,
};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    GetExtendedTcpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCP6TABLE_OWNER_PID, MIB_TCPROW_OWNER_PID,
    MIB_TCPTABLE_OWNER_PID, TCP_TABLE_OWNER_PID_LISTENER,
};
use windows_sys::Win32::Networking::WinSock::{AF_INET, AF_INET6};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows_sys::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows_sys::Win32::System::Threading::{
    CreateProcessW, GetCurrentProcess, OpenProcess, TerminateProcess, WaitForSingleObject,
    PROCESS_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
    PROCESS_TERMINATE, STARTUPINFOW,
};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ProcInfo {
    pub pid: u32,
    pub exe: String,
    pub exe_path: String,
    pub cmdline: String,
    pub project: Option<String>,
    pub project_path: Option<String>,
}

fn is_v6_loopback(a: &[u8; 16]) -> bool {
    a[..15].iter().all(|b| *b == 0) && a[15] == 1
}

pub fn find_listener(port: u16, ipv6: bool) -> Option<u32> {
    unsafe {
        let family: u32 = if ipv6 { AF_INET6 as u32 } else { AF_INET as u32 };
        let mut size: u32 = 0;
        let first = GetExtendedTcpTable(
            std::ptr::null_mut(),
            &mut size,
            0,
            family,
            TCP_TABLE_OWNER_PID_LISTENER,
            0,
        );
        if first != ERROR_INSUFFICIENT_BUFFER as u32 || size == 0 || size > 8 * 1024 * 1024 {
            return None;
        }
        let words = (size as usize).div_ceil(8);
        let mut buf: Vec<u64> = vec![0u64; words];
        let ret = GetExtendedTcpTable(
            buf.as_mut_ptr() as *mut c_void,
            &mut size,
            0,
            family,
            TCP_TABLE_OWNER_PID_LISTENER,
            0,
        );
        if ret != 0 {
            return None;
        }
        if ipv6 {
            let table = &*(buf.as_ptr() as *const MIB_TCP6TABLE_OWNER_PID);
            let rows = table.table.as_ptr();
            for i in 0..table.dwNumEntries as usize {
                let row: &MIB_TCP6ROW_OWNER_PID = &*rows.add(i);
                let p = u16::from_be((row.dwLocalPort & 0xFFFF) as u16);
                if p == port && is_v6_loopback(&row.ucLocalAddr) {
                    return Some(row.dwOwningPid);
                }
            }
        } else {
            let table = &*(buf.as_ptr() as *const MIB_TCPTABLE_OWNER_PID);
            let rows = table.table.as_ptr();
            for i in 0..table.dwNumEntries as usize {
                let row: &MIB_TCPROW_OWNER_PID = &*rows.add(i);
                let p = u16::from_be((row.dwLocalPort & 0xFFFF) as u16);
                if p == port && (row.dwLocalAddr & 0xFF) == 127 {
                    return Some(row.dwOwningPid);
                }
            }
        }
        None
    }
}

fn nt_query_cmdline(handle: HANDLE) -> Option<String> {
    type NtQuery = unsafe extern "system" fn(HANDLE, u32, *mut c_void, u32, *mut u32) -> i32;
    unsafe {
        let ntdll = GetModuleHandleW(w("ntdll.dll").as_ptr());
        if ntdll.is_null() {
            return None;
        }
        let proc = GetProcAddress(ntdll, b"NtQueryInformationProcess\0".as_ptr())?;
        let query: NtQuery = std::mem::transmute(proc);
        let mut len: u32 = 0;
        let status = query(handle, 60, std::ptr::null_mut(), 0, &mut len);
        if status != 0xC000_0004u32 as i32 || len == 0 || len > 256 * 1024 {
            return None;
        }
        let words = (len as usize).div_ceil(8);
        let mut buf: Vec<u64> = vec![0u64; words];
        let status = query(handle, 60, buf.as_mut_ptr() as *mut c_void, len, &mut len);
        if status < 0 {
            return None;
        }
        let us_len = *(buf.as_ptr() as *const u16);
        let us_buf = *((buf.as_ptr() as *const u8).add(8) as *const *const u16);
        if us_buf.is_null() || us_len == 0 {
            return None;
        }
        let chars = (us_len as usize / 2).min(len as usize / 2);
        let slice = std::slice::from_raw_parts(us_buf, chars);
        Some(String::from_utf16_lossy(slice))
    }
}

pub fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn query_exe(handle: HANDLE) -> Option<String> {
    use windows_sys::Win32::System::Threading::QueryFullProcessImageNameW;
    unsafe {
        let mut buf = vec![0u16; 1024];
        let mut len = buf.len() as u32;
        if QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut len) == 0 {
            return None;
        }
        buf.truncate(len as usize);
        Some(String::from_utf16_lossy(&buf))
    }
}

fn extract_project(cmdline: &str) -> (Option<String>, Option<String>) {
    let mut in_quotes = false;
    let mut token = String::new();
    let mut tokens: Vec<String> = Vec::new();
    for ch in cmdline.chars() {
        match ch {
            '"' => in_quotes = !in_quotes,
            c if c.is_whitespace() && !in_quotes => {
                if !token.is_empty() {
                    tokens.push(std::mem::take(&mut token));
                }
            }
            c => token.push(c),
        }
    }
    if !token.is_empty() {
        tokens.push(token);
    }
    for t in &tokens {
        if t.to_ascii_lowercase().ends_with(".uproject") {
            let p = Path::new(t);
            let name = p
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            return (Some(name), Some(t.clone()));
        }
    }
    (None, None)
}

pub fn process_info(pid: u32) -> ProcInfo {
    let mut info = ProcInfo {
        pid,
        ..Default::default()
    };
    if pid == 0 {
        return info;
    }
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return info;
        }
        if let Some(full) = query_exe(handle) {
            info.exe_path = full.clone();
            info.exe = Path::new(&full)
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
        }
        if let Some(cmd) = nt_query_cmdline(handle) {
            let (project, project_path) = extract_project(&cmd);
            info.project = project;
            info.project_path = project_path;
            info.cmdline = cmd;
        }
        CloseHandle(handle);
    }
    info
}

pub fn stop_process(pid: u32) -> Result<(), String> {
    unsafe {
        let handle = OpenProcess(
            PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
            0,
            pid,
        );
        if handle.is_null() {
            return Err(format!("OpenProcess failed (error {})", GetLastError()));
        }
        let ok = TerminateProcess(handle, 1);
        let err = if ok == 0 { Some(GetLastError()) } else { None };
        if ok != 0 {
            WaitForSingleObject(handle, 5000);
        }
        CloseHandle(handle);
        match err {
            Some(e) => Err(format!("TerminateProcess failed (error {})", e)),
            None => Ok(()),
        }
    }
}

pub fn wait_port_closed(port: u16, ipv6: bool, ms: u64) -> bool {
    let start = Instant::now();
    loop {
        if find_listener(port, ipv6).is_none() {
            return true;
        }
        if start.elapsed() >= Duration::from_millis(ms) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(120));
    }
}

fn quote_arg(a: &str) -> String {
    if a.is_empty() {
        return "\"\"".to_string();
    }
    if a.chars().any(|c| c.is_whitespace() || c == '"') {
        format!("\"{}\"", a.replace('"', "\\\""))
    } else {
        a.to_string()
    }
}

pub fn start_process(args: &[String]) -> Result<u32, String> {
    if args.is_empty() {
        return Err("empty start command".to_string());
    }
    let exe_path = Path::new(&args[0]);
    if !exe_path.is_file() {
        return Err(format!("start program not found: {}", args[0]));
    }
    let cmdline: String = args.iter().map(|a| quote_arg(a)).collect::<Vec<_>>().join(" ");
    let mut cmd_w = w(&cmdline);
    let cwd: Option<Vec<u16>> = args
        .iter()
        .find(|a| a.to_ascii_lowercase().ends_with(".uproject"))
        .and_then(|a| Path::new(a).parent().map(|p| w(&p.to_string_lossy())))
        .filter(|c| !c.is_empty());
    unsafe {
        let mut si: STARTUPINFOW = std::mem::zeroed();
        si.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
        let mut pi: PROCESS_INFORMATION = std::mem::zeroed();
        let ok = CreateProcessW(
            std::ptr::null(),
            cmd_w.as_mut_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            0,
            0,
            std::ptr::null(),
            cwd.as_ref().map(|c| c.as_ptr()).unwrap_or(std::ptr::null()),
            &si,
            &mut pi,
        );
        if ok == 0 {
            return Err(format!("CreateProcess failed (error {})", GetLastError()));
        }
        let pid = pi.dwProcessId;
        CloseHandle(pi.hThread);
        CloseHandle(pi.hProcess);
        Ok(pid)
    }
}


pub fn copy_to_clipboard(text: &str) -> bool {
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
    };
    use windows_sys::Win32::Foundation::GlobalFree;
    use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    const CF_UNICODETEXT: u32 = 13;
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return false;
        }
        EmptyClipboard();
        let wide = w(text);
        let bytes = wide.len() * 2;
        let h = GlobalAlloc(GMEM_MOVEABLE, bytes);
        if h.is_null() {
            CloseClipboard();
            return false;
        }
        let p = GlobalLock(h) as *mut u16;
        if p.is_null() {
            GlobalFree(h);
            CloseClipboard();
            return false;
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), p, wide.len());
        GlobalUnlock(h);
        let ok = SetClipboardData(CF_UNICODETEXT, h);
        if ok.is_null() {
            GlobalFree(h);
        }
        CloseClipboard();
        !ok.is_null()
    }
}

pub fn self_memory() -> (usize, usize) {
    unsafe {
        let mut pmc: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
        pmc.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        if GetProcessMemoryInfo(GetCurrentProcess(), &mut pmc, pmc.cb) == 0 {
            return (0, 0);
        }
        (pmc.WorkingSetSize, pmc.PagefileUsage)
    }
}
