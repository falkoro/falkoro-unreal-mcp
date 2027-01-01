use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use windows_sys::Win32::Networking::WinHttp::{
    WinHttpAddRequestHeaders, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    INTERNET_DEFAULT_HTTPS_PORT, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
};
use windows_sys::Win32::Security::Cryptography::{
    BCryptCloseAlgorithmProvider, BCryptCreateHash, BCryptDestroyHash, BCryptFinishHash,
    BCryptHashData, BCryptOpenAlgorithmProvider,
};

pub const REPO: &str = "falkoro/falkoro-unreal-mcp";
pub const ASSET_EXE: &str = "falkoro-unreal-mcp.exe";
pub const ASSET_SHA: &str = "falkoro-unreal-mcp.exe.sha256";

#[derive(Clone)]
pub struct Release {
    pub version: String,
    pub exe_url: String,
    pub sha_url: Option<String>,
}

#[derive(Clone)]
pub enum Upd {
    Idle,
    Checking,
    Latest,
    Available(Release),
    Downloading,
    Ready(String),
    Failed(String),
}

static SHARED: OnceLock<Arc<Mutex<Upd>>> = OnceLock::new();

fn shared() -> &'static Arc<Mutex<Upd>> {
    SHARED.get_or_init(|| Arc::new(Mutex::new(Upd::Idle)))
}

pub fn state() -> Upd {
    shared().lock().map(|g| g.clone()).unwrap_or(Upd::Idle)
}

fn set(s: Upd) {
    if let Ok(mut g) = shared().lock() {
        *g = s;
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn cmp_ver(a: &str, b: &str) -> std::cmp::Ordering {
    let pa: Vec<u64> = a.split('.').map(|p| p.trim_start_matches('v').trim_start_matches('V').chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse().unwrap_or(0)).collect();
    let pb: Vec<u64> = b.split('.').map(|p| p.trim_start_matches('v').trim_start_matches('V').chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse().unwrap_or(0)).collect();
    for i in 0..pa.len().max(pb.len()) {
        let x = pa.get(i).copied().unwrap_or(0);
        let y = pb.get(i).copied().unwrap_or(0);
        if x != y {
            return x.cmp(&y);
        }
    }
    std::cmp::Ordering::Equal
}

fn http_get(url: &str, accept: &str, limit: usize) -> Result<Vec<u8>, String> {
    let rest = url.strip_prefix("https://").ok_or("only https is allowed")?;
    let (host, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    if host.is_empty() || host.contains('@') {
        return Err("bad update address".to_string());
    }
    let agent = wide("falkoro-unreal-mcp");
    let whost = wide(host);
    let wpath = wide(path);
    let get = wide("GET");
    let headers = wide(&format!("User-Agent: falkoro-unreal-mcp\r\nAccept: {}\r\n", accept));
    unsafe {
        let session = WinHttpOpen(agent.as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, std::ptr::null(), std::ptr::null(), 0);
        if session.is_null() {
            return Err("winhttp open failed".to_string());
        }
        let conn = WinHttpConnect(session, whost.as_ptr(), INTERNET_DEFAULT_HTTPS_PORT, 0);
        if conn.is_null() {
            WinHttpCloseHandle(session);
            return Err("connect failed".to_string());
        }
        let req = WinHttpOpenRequest(conn, get.as_ptr(), wpath.as_ptr(), std::ptr::null(), std::ptr::null(), std::ptr::null(), WINHTTP_FLAG_SECURE);
        if req.is_null() {
            WinHttpCloseHandle(conn);
            WinHttpCloseHandle(session);
            return Err("request failed".to_string());
        }
        let mut out: Result<Vec<u8>, String> = Err("send failed".to_string());
        if WinHttpAddRequestHeaders(req, headers.as_ptr(), u32::MAX, 0x80000000 | 0x20000000) != 0
            && WinHttpSendRequest(req, std::ptr::null(), 0, std::ptr::null(), 0, 0, 0) != 0
            && WinHttpReceiveResponse(req, std::ptr::null_mut()) != 0
        {
            let mut status: u32 = 0;
            let mut slen: u32 = 4;
            WinHttpQueryHeaders(req, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, std::ptr::null(), &mut status as *mut u32 as *mut c_void, &mut slen, std::ptr::null_mut());
            if status == 200 {
                let mut body: Vec<u8> = Vec::new();
                let mut buf = vec![0u8; 65536];
                loop {
                    let mut got: u32 = 0;
                    if WinHttpReadData(req, buf.as_mut_ptr() as *mut c_void, buf.len() as u32, &mut got) == 0 {
                        out = Err("read failed".to_string());
                        break;
                    }
                    if got == 0 {
                        out = Ok(body);
                        break;
                    }
                    if body.len() + got as usize > limit {
                        out = Err("update file too large".to_string());
                        break;
                    }
                    body.extend_from_slice(&buf[..got as usize]);
                }
            } else {
                out = Err(format!("update server answered {}", status));
            }
        }
        WinHttpCloseHandle(req);
        WinHttpCloseHandle(conn);
        WinHttpCloseHandle(session);
        out
    }
}

fn json_string_after(json: &str, key: &str) -> Option<String> {
    let i = json.find(key)?;
    let rest = &json[i + key.len()..];
    let q1 = rest.find('"')?;
    let rest = &rest[q1 + 1..];
    let q2 = rest.find('"')?;
    Some(rest[..q2].to_string())
}

fn parse_release(json: &str) -> Result<Release, String> {
    let tag = json_string_after(json, "\"tag_name\"").ok_or("no tag in update answer")?;
    let version = tag.trim_start_matches('v').trim_start_matches('V').to_string();
    let mut exe_url = None;
    let mut sha_url = None;
    let mut from = 0;
    while let Some(i) = json[from..].find("\"browser_download_url\"") {
        let abs = from + i;
        if let Some(url) = json_string_after(&json[abs..], "\"browser_download_url\"") {
            let name = url.rsplit('/').next().unwrap_or("");
            if name == ASSET_EXE {
                exe_url = Some(url);
            } else if name == ASSET_SHA {
                sha_url = Some(url);
            }
        }
        from = abs + 22;
    }
    let exe_url = exe_url.ok_or("release has no app file")?;
    Ok(Release { version, exe_url, sha_url })
}

pub fn sha256_hex(data: &[u8]) -> Result<String, String> {
    unsafe {
        let mut alg = std::ptr::null_mut();
        let name = wide("SHA256");
        if BCryptOpenAlgorithmProvider(&mut alg, name.as_ptr(), std::ptr::null(), 0) != 0 {
            return Err("sha256 open failed".to_string());
        }
        let mut hash = std::ptr::null_mut();
        let mut out = [0u8; 32];
        let ok = BCryptCreateHash(alg, &mut hash, std::ptr::null_mut(), 0, std::ptr::null(), 0, 0) == 0
            && BCryptHashData(hash, data.as_ptr(), data.len() as u32, 0) == 0
            && BCryptFinishHash(hash, out.as_mut_ptr(), 32, 0) == 0;
        if !hash.is_null() {
            BCryptDestroyHash(hash);
        }
        BCryptCloseAlgorithmProvider(alg, 0);
        if !ok {
            return Err("sha256 failed".to_string());
        }
        Ok(out.iter().map(|b| format!("{:02x}", b)).collect())
    }
}

pub fn spawn_check(current: String) {
    {
        let Ok(mut g) = shared().lock() else { return };
        if matches!(*g, Upd::Checking | Upd::Downloading | Upd::Ready(_)) {
            return;
        }
        *g = Upd::Checking;
    }
    std::thread::spawn(move || {
        let url = format!("https://api.github.com/repos/{}/releases/latest", REPO);
        let res = http_get(&url, "application/vnd.github+json", 1024 * 1024)
            .and_then(|b| parse_release(&String::from_utf8_lossy(&b)));
        match res {
            Ok(rel) => {
                if cmp_ver(&rel.version, &current) == std::cmp::Ordering::Greater {
                    set(Upd::Available(rel));
                } else {
                    set(Upd::Latest);
                }
            }
            Err(e) => set(Upd::Failed(e)),
        }
    });
}

pub fn spawn_download(rel: Release, dest: PathBuf) {
    {
        let Ok(mut g) = shared().lock() else { return };
        if matches!(*g, Upd::Downloading | Upd::Ready(_)) {
            return;
        }
        *g = Upd::Downloading;
    }
    std::thread::spawn(move || {
        let run = || -> Result<(), String> {
            let exe = http_get(&rel.exe_url, "application/octet-stream", 32 * 1024 * 1024)?;
            if exe.len() < 50_000 || &exe[..2] != b"MZ" {
                return Err("download is not a Windows app".to_string());
            }
            let sha_url = rel.sha_url.as_deref().ok_or("release has no checksum file")?;
            let sha_txt = http_get(sha_url, "application/octet-stream", 4096)?;
            let want = String::from_utf8_lossy(&sha_txt).split_whitespace().next().unwrap_or("").to_ascii_lowercase();
            if want.len() != 64 {
                return Err("checksum file unreadable".to_string());
            }
            let got = sha256_hex(&exe)?;
            if got != want {
                return Err("checksum mismatch".to_string());
            }
            let tmp = dest.with_extension("exe.tmp");
            std::fs::write(&tmp, &exe).map_err(|e| format!("cannot save update: {}", e))?;
            std::fs::rename(&tmp, &dest).map_err(|e| format!("cannot place update: {}", e))?;
            Ok(())
        };
        match run() {
            Ok(()) => set(Upd::Ready(rel.version.clone())),
            Err(e) => set(Upd::Failed(e)),
        }
    });
}
