#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod config;
mod logbook;
mod probe;
mod update;

use std::path::PathBuf;
use std::time::SystemTime;

use config::ServerCfg;
use logbook::Logbook;
use probe::ProcInfo;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, SIZE, SYSTEMTIME, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreatePen,
    CreateRoundRectRgn, CreateSolidBrush, DeleteDC, DeleteObject, DrawFocusRect, DrawTextW,
    Ellipse, EndPaint, FillRect, FillRgn, GetDC, GetDeviceCaps, GetStockObject,
    GetTextExtentPoint32W, InvalidateRect, ReleaseDC, RoundRect, SelectObject, SetBkMode,
    SetTextColor, UpdateWindow, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET,
    DEFAULT_PITCH, DT_CALCRECT, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_RIGHT,
    DT_SINGLELINE, DT_VCENTER, DT_WORDBREAK, FF_DONTCARE, FW_NORMAL, FW_SEMIBOLD, HDC, HFONT,
    HGDIOBJ, HOLLOW_BRUSH, NULL_BRUSH, NULL_PEN, OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID,
    SRCCOPY, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::UI::Controls::{
    DRAWITEMSTRUCT, ODS_DISABLED, ODS_FOCUS, ODS_NOFOCUSRECT, ODS_SELECTED,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, HICON, ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_DEFAULTCOLOR, LoadImageW, SendMessageW, SM_CXICON, SM_CXSMICON, SM_CYICON, SM_CYSMICON, WM_SETICON, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    GetClientRect, GetMessageW, GetSystemMetrics, GetWindowRect, KillTimer, MessageBoxW,
    MoveWindow, PostQuitMessage, RegisterClassExW, SetTimer, SetWindowTextW, ShowWindow,
    TranslateMessage, CS_HREDRAW, CS_VREDRAW, MB_ICONINFORMATION, MB_OK, SM_CYSCREEN, SW_HIDE,
    SW_SHOW, WM_COMMAND, WM_DESTROY, WM_DRAWITEM, WM_ERASEBKGND, WM_MOUSEWHEEL, WM_PAINT, WM_SIZE,
    WM_TIMER, WNDCLASSEXW, WS_CAPTION, WS_CLIPCHILDREN, WS_CHILD, WS_MINIMIZEBOX, WS_OVERLAPPED, WS_SYSMENU,
    WS_VISIBLE,
};

const APP_NAME: &str = "Falkoro Unreal MCP";
const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

const fn rgb(r: u32, g: u32, b: u32) -> u32 {
    r | (g << 8) | (b << 16)
}

const COLOR_PAPER: u32 = rgb(246, 245, 242);
const COLOR_CHIP: u32 = rgb(236, 234, 228);
const COLOR_INK: u32 = rgb(20, 24, 29);
const COLOR_INK2: u32 = rgb(40, 47, 56);
const COLOR_INK3: u32 = rgb(58, 66, 76);
const COLOR_LINE: u32 = rgb(225, 222, 214);
const COLOR_GREEN: u32 = rgb(27, 107, 71);
const COLOR_DOT_OFF: u32 = rgb(138, 145, 153);
const COLOR_BRICK: u32 = rgb(154, 58, 48);
const COLOR_BRICK_DARK: u32 = rgb(128, 46, 38);
const COLOR_OUTLINE: u32 = rgb(198, 195, 187);
const COLOR_PRESSED: u32 = rgb(232, 230, 224);

const ID_RELOAD: usize = 1;
const ID_ABOUT: usize = 2;
const ID_UPDATE: usize = 3;
const UPDATE_EVERY_SECS: u64 = 6 * 3600;
const ID_ROW_BASE: usize = 1000;
const ROW_BUTTONS: usize = 8;

const WIN_W: f32 = 800.0;
const PAD_X: f32 = 32.0;
const LIST_TOP: f32 = 136.0;
const ROW_H: f32 = 96.0;
const ROW_PANEL_H: f32 = 216.0;
const FOOTER_H: f32 = 74.0;
const ACTION_COL: f32 = 200.0;

#[derive(Clone, Copy, PartialEq)]
enum Pending {
    None,
    Manual(usize),
    ConfirmStop(usize),
    ConfirmStart(usize),
}

#[derive(Clone, Copy, PartialEq)]
enum BtnKind {
    Stop,
    EndEditor,
    ConfirmStop,
    CopyCmd,
    Close,
    Cancel,
    Start,
    ConfirmStart,
    Reload,
    About,
    Update,
}

const ROW_KINDS: [BtnKind; ROW_BUTTONS] = [
    BtnKind::Stop,
    BtnKind::EndEditor,
    BtnKind::ConfirmStop,
    BtnKind::CopyCmd,
    BtnKind::Close,
    BtnKind::Cancel,
    BtnKind::Start,
    BtnKind::ConfirmStart,
];

#[derive(Clone, Copy, PartialEq)]
enum BtnStyle {
    Link,
    Outline,
    SolidInk,
    BrickSolid,
}

struct Btn {
    hwnd: HWND,
    kind: BtnKind,
    row: usize,
}

struct Fonts {
    title: HFONT,
    subtitle: HFONT,
    subtitle_strong: HFONT,
    name: HFONT,
    body: HFONT,
    small: HFONT,
    state: HFONT,
    mono: HFONT,
    mono_small: HFONT,
    mono_code: HFONT,
    button: HFONT,
    link: HFONT,
}

impl Fonts {
    fn new(scale: f32) -> Fonts {
        let mk = |px: f32, weight: u32, face_name: &str| -> HFONT {
            let face = probe::w(face_name);
            unsafe {
                CreateFontW(
                    -(px * scale) as i32,
                    0,
                    0,
                    0,
                    weight as i32,
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET as u32,
                    OUT_DEFAULT_PRECIS as u32,
                    CLIP_DEFAULT_PRECIS as u32,
                    CLEARTYPE_QUALITY as u32,
                    (DEFAULT_PITCH | FF_DONTCARE) as u32,
                    face.as_ptr(),
                )
            }
        };
        Fonts {
            title: mk(27.0, FW_SEMIBOLD, "Segoe UI"),
            subtitle: mk(13.5, FW_NORMAL, "Segoe UI"),
            subtitle_strong: mk(13.5, FW_SEMIBOLD, "Segoe UI"),
            name: mk(17.0, FW_SEMIBOLD, "Segoe UI"),
            body: mk(13.0, FW_NORMAL, "Segoe UI"),
            small: mk(12.5, FW_NORMAL, "Segoe UI"),
            state: mk(10.5, FW_SEMIBOLD, "Segoe UI"),
            mono: mk(12.5, FW_NORMAL, "Cascadia Mono"),
            mono_small: mk(12.0, FW_NORMAL, "Cascadia Mono"),
            mono_code: mk(13.5, FW_NORMAL, "Cascadia Mono"),
            button: mk(13.0, FW_SEMIBOLD, "Segoe UI"),
            link: mk(13.0, FW_SEMIBOLD, "Segoe UI"),
        }
    }

    fn all(&self) -> [HFONT; 11] {
        [
            self.title,
            self.subtitle,
            self.name,
            self.body,
            self.small,
            self.state,
            self.mono,
            self.mono_small,
            self.mono_code,
            self.button,
            self.link,
        ]
    }
}

struct ServerState {
    cfg: ServerCfg,
    running: bool,
    pid: u32,
    info: ProcInfo,
}

struct App {
    hwnd: HWND,
    inst: windows_sys::Win32::Foundation::HINSTANCE,
    config_path: PathBuf,
    config_mtime: Option<SystemTime>,
    log: Logbook,
    servers: Vec<ServerState>,
    config_error: Option<String>,
    poll_ms: u32,
    pending: Pending,
    scroll: i32,
    scale: f32,
    fonts: Fonts,
    buttons: Vec<Btn>,
    self_mem_ws: usize,
    self_mem_priv: usize,
    work_area_h: i32,
    applied_layout: Vec<(isize, bool, String, i32, i32, i32, i32)>,
    last_upd_tag: String,
    last_check: Option<std::time::Instant>,
    upd_version: String,
}

#[allow(static_mut_refs)]
static mut APP: Option<App> = None;

#[allow(static_mut_refs)]
fn app() -> &'static mut App {
    unsafe { APP.as_mut().unwrap() }
}

fn now_stamp() -> String {
    unsafe {
        let mut st: SYSTEMTIME = std::mem::zeroed();
        GetLocalTime(&mut st);
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}",
            st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute
        )
    }
}

fn now_hm() -> String {
    unsafe {
        let mut st: SYSTEMTIME = std::mem::zeroed();
        GetLocalTime(&mut st);
        format!("{:02}:{:02}", st.wHour, st.wMinute)
    }
}

type Visual = (BtnKind, String, BtnStyle);

impl App {
    fn px(&self, v: f32) -> i32 {
        (v * self.scale) as i32
    }
    fn is_expanded(&self, i: usize) -> bool {
        matches!(
            self.pending,
            Pending::Manual(r) | Pending::ConfirmStop(r) | Pending::ConfirmStart(r) if r == i
        )
    }
    fn row_height_at(&self, i: usize) -> i32 {
        if self.is_expanded(i) {
            self.px(ROW_PANEL_H)
        } else {
            self.px(ROW_H)
        }
    }
    fn row_top(&self, i: usize) -> i32 {
        let mut y = self.px(LIST_TOP);
        for k in 0..i {
            y += self.row_height_at(k);
        }
        y
    }
    fn list_height(&self) -> i32 {
        if self.servers.is_empty() {
            return self.px(ROW_H);
        }
        let mut h = 0;
        for i in 0..self.servers.len() {
            h += self.row_height_at(i);
        }
        h
    }
    fn content_height(&self) -> i32 {
        self.px(LIST_TOP) + self.list_height() + self.px(FOOTER_H)
    }

    fn probe_all(&mut self) -> bool {
        let mut changed = false;
        let old_ws = (self.self_mem_ws as f64 / 1048576.0 * 10.0).round() as i64;
        let old_priv = (self.self_mem_priv as f64 / 1048576.0 * 10.0).round() as i64;
        for s in &mut self.servers {
            if s.cfg.port == 0 {
                continue;
            }
            match probe::find_listener(s.cfg.port, s.cfg.ipv6) {
                Some(pid) => {
                    if !s.running || s.pid != pid || s.info.pid != pid {
                        s.info = probe::process_info(pid);
                        changed = true;
                    }
                    s.running = true;
                    s.pid = pid;
                }
                None => {
                    if s.running || s.pid != 0 || s.info.pid != 0 {
                        changed = true;
                    }
                    s.running = false;
                    s.pid = 0;
                    if s.info.pid != 0 {
                        s.info = ProcInfo::default();
                    }
                }
            }
        }
        let (ws, priv_ws) = probe::self_memory();
        self.self_mem_ws = ws;
        self.self_mem_priv = priv_ws;
        let new_ws = (ws as f64 / 1048576.0 * 10.0).round() as i64;
        let new_priv = (priv_ws as f64 / 1048576.0 * 10.0).round() as i64;
        changed || new_ws != old_ws || new_priv != old_priv
    }

    fn matches_stop_rule(&self, row: usize, info: &ProcInfo) -> Result<(), String> {
        let cfg = &self.servers[row].cfg;
        let want_exe = cfg.stop_process.as_deref().unwrap_or("");
        if want_exe.is_empty() {
            return Err("no stop_process configured".to_string());
        }
        if !info.exe.eq_ignore_ascii_case(want_exe) {
            return Err(format!(
                "process is {} not {}",
                if info.exe.is_empty() { "unknown" } else { &info.exe },
                want_exe
            ));
        }
        if let Some(m) = cfg.stop_match.as_deref() {
            if !info.cmdline.to_ascii_lowercase().contains(&m.to_ascii_lowercase()) {
                return Err(format!("command line does not contain '{}'", m));
            }
        }
        Ok(())
    }

    fn reload_config(&mut self, note: &str) {
        let cfg = config::load(&self.config_path);
        self.config_mtime = std::fs::metadata(&self.config_path)
            .and_then(|m| m.modified())
            .ok();
        self.config_error = cfg.error.clone();
        self.poll_ms = (cfg.poll_seconds * 1000) as u32;
        self.pending = Pending::None;
        self.scroll = 0;
        self.buttons.retain(|b| {
            if matches!(b.kind, BtnKind::Reload | BtnKind::About | BtnKind::Update) {
                true
            } else {
                unsafe {
                    DestroyWindow(b.hwnd);
                }
                false
            }
        });
        self.servers = cfg
            .servers
            .into_iter()
            .map(|c| ServerState {
                cfg: c,
                running: false,
                pid: 0,
                info: ProcInfo::default(),
            })
            .collect();
        self.create_row_buttons();
        self.probe_all();
        self.resize_to_content();
        self.layout();
        unsafe {
            SetTimer(self.hwnd, 1, self.poll_ms, None);
            InvalidateRect(self.hwnd, std::ptr::null(), 0);
        }
        if !note.is_empty() {
            self.log.append(&format!("{} {}", now_stamp(), note));
        }
    }

    fn make_button(&mut self, id: usize, kind: BtnKind, row: usize, text: &str) -> HWND {
        let class = probe::w("BUTTON");
        let h = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                probe::w(text).as_ptr(),
                WS_CHILD | WS_VISIBLE | 0x000B | 0x0001_0000,
                0,
                0,
                10,
                10,
                self.hwnd,
                id as *mut std::ffi::c_void,
                self.inst,
                std::ptr::null(),
            )
        };
        self.buttons.push(Btn { hwnd: h, kind, row });
        h
    }

    fn create_row_buttons(&mut self) {
        for row in 0..self.servers.len() {
            for (k, kind) in ROW_KINDS.iter().enumerate() {
                self.make_button(ID_ROW_BASE + row * ROW_BUTTONS + k, *kind, row, "");
            }
        }
    }

    fn resize_to_content(&mut self) {
        let want_h = self
            .content_height()
            .min(self.work_area_h - self.px(24.0));
        let want_w = self.px(WIN_W);
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
        let mut rc = RECT {
            left: 0,
            top: 0,
            right: want_w,
            bottom: want_h,
        };
        unsafe {
            AdjustWindowRectEx(&mut rc, style, 0, 0);
            let w = rc.right - rc.left;
            let h = rc.bottom - rc.top;
            let mut cur: RECT = std::mem::zeroed();
            GetWindowRect(self.hwnd, &mut cur);
            let (x, y) = if cur.right > cur.left && cur.bottom > cur.top {
                (cur.left, cur.top)
            } else {
                (80, 60)
            };
            if cur.right - cur.left != w || cur.bottom - cur.top != h {
                MoveWindow(self.hwnd, x, y, w, h, 1);
            }
        }
    }

    fn row_visuals(&self, row: usize) -> (Option<Visual>, Option<Visual>) {
        if row >= self.servers.len() {
            return (None, None);
        }
        let sv = &self.servers[row];
        if sv.cfg.error.is_some() {
            return (None, None);
        }
        match self.pending {
            Pending::Manual(r) if r == row => (
                Some((BtnKind::Close, "Close".to_string(), BtnStyle::Outline)),
                Some((BtnKind::CopyCmd, "Copy command".to_string(), BtnStyle::SolidInk)),
            ),
            Pending::ConfirmStop(r) if r == row => {
                let label = format!("Confirm {}", sv.cfg.stop_button.to_lowercase());
                (
                    Some((BtnKind::ConfirmStop, label, BtnStyle::BrickSolid)),
                    Some((BtnKind::Cancel, "Cancel".to_string(), BtnStyle::Outline)),
                )
            }
            Pending::ConfirmStart(r) if r == row => (
                Some((BtnKind::ConfirmStart, "Confirm start".to_string(), BtnStyle::SolidInk)),
                Some((BtnKind::Cancel, "Cancel".to_string(), BtnStyle::Outline)),
            ),
            _ => {
                if sv.running {
                    let manual = sv.cfg.mcp_stop_command.is_some();
                    let can_end = sv.cfg.allow_terminate && sv.cfg.stop_process.is_some();
                    if manual {
                        let secondary = if can_end {
                            Some((BtnKind::EndEditor, format!("{}…", sv.cfg.stop_button), BtnStyle::Outline))
                        } else {
                            None
                        };
                        (Some((BtnKind::Stop, "Stop MCP only".to_string(), BtnStyle::SolidInk)), secondary)
                    } else if can_end {
                        (Some((BtnKind::Stop, sv.cfg.stop_button.clone(), BtnStyle::Outline)), None)
                    } else {
                        (None, None)
                    }
                } else if sv.cfg.start.is_some() {
                    (Some((BtnKind::Start, "Start".to_string(), BtnStyle::Outline)), None)
                } else {
                    (None, None)
                }
            }
        }
    }

    fn header_visual(&self, kind: BtnKind) -> Option<Visual> {
        match kind {
            BtnKind::Reload => Some((BtnKind::Reload, "Reload".to_string(), BtnStyle::Link)),
            BtnKind::About => Some((BtnKind::About, "About".to_string(), BtnStyle::Link)),
            BtnKind::Update => Some((BtnKind::Update, update_button_label().to_string(), BtnStyle::Outline)),
            _ => None,
        }
    }

    fn button_visual(&self, kind: BtnKind, row: usize) -> Option<Visual> {
        if let Some(h) = self.header_visual(kind) {
            return Some(h);
        }
        let (p, s) = self.row_visuals(row);
        if let Some(v) = p {
            if v.0 == kind {
                return Some(v);
            }
        }
        if let Some(v) = s {
            if v.0 == kind {
                return Some(v);
            }
        }
        None
    }

    fn layout(&mut self) {
        let mut rc: RECT = unsafe { std::mem::zeroed() };
        unsafe {
            GetClientRect(self.hwnd, &mut rc);
        }
        let cw = rc.right;
        let ch = rc.bottom;
        let max_scroll = (self.content_height() - ch).max(0);
        self.scroll = self.scroll.clamp(0, max_scroll);
        let pad = self.px(PAD_X);
        let scroll = self.scroll;
        let screen_dc = unsafe { GetDC(self.hwnd) };
        let btn_w = |text: &str, extra: i32| -> i32 {
            text_width(screen_dc, self.fonts.button, text) + (extra as f32 * self.scale) as i32
        };
        let mut specs: Vec<(HWND, bool, String, i32, i32, i32, i32)> = Vec::new();
        let mut hidden: Vec<HWND> = Vec::new();
        for b in &self.buttons {
            if b.kind == BtnKind::Update {
                let label = update_button_label();
                let w = btn_w(label, 30);
                specs.push((b.hwnd, true, label.to_string(), cw - pad - w, self.px(94.0), w, self.px(30.0)));
                continue;
            }
            if let Some(hv) = self.header_visual(b.kind) {
                let w = if b.kind == BtnKind::Reload { self.px(64.0) } else { self.px(54.0) };
                let gap = self.px(8.0);
                let x = if b.kind == BtnKind::Reload {
                    cw - pad - self.px(54.0) - gap - w
                } else {
                    cw - pad - w
                };
                specs.push((b.hwnd, true, hv.1, x, self.px(22.0), w, self.px(32.0)));
                continue;
            }
            let Some(v) = self.button_visual(b.kind, b.row) else {
                hidden.push(b.hwnd);
                continue;
            };
            let (p, _s) = self.row_visuals(b.row);
            let primary = p.unwrap();
            let top = self.row_top(b.row) - scroll;
            if self.is_expanded(b.row) {
                let panel_top = top + self.px(84.0);
                let is_confirm = matches!(v.0, BtnKind::ConfirmStop | BtnKind::ConfirmStart | BtnKind::Cancel);
                if v.0 == BtnKind::CopyCmd || v.0 == BtnKind::Close {
                    let cmd = self.servers[b.row].cfg.mcp_stop_command.clone().unwrap_or_default();
                    let chip_w = text_width(screen_dc, self.fonts.mono_code, &cmd) + self.px(28.0);
                    let bh = self.px(34.0);
                    let y = panel_top + self.px(49.0);
                    let copy_w = btn_w("Copy command", 34);
                    let close_w = btn_w("Close", 34);
                    let gap = self.px(10.0);
                    if v.0 == BtnKind::CopyCmd {
                        let x = pad + self.px(44.0) + chip_w + self.px(14.0);
                        specs.push((b.hwnd, true, v.1, x, y, copy_w, bh));
                    } else {
                        let x = pad + self.px(44.0) + chip_w + self.px(14.0) + copy_w + gap;
                        specs.push((b.hwnd, true, v.1, x, y, close_w, bh));
                    }
                } else if is_confirm {
                    let bh = self.px(34.0);
                    let y = panel_top + self.px(20.0);
                    let gap = self.px(10.0);
                    let confirm_w = btn_w(&primary.1, 34);
                    let cancel_w = btn_w("Cancel", 34);
                    let right = cw - pad;
                    let (x, w) = if v.0 == primary.0 {
                        (right - confirm_w, confirm_w)
                    } else {
                        (right - confirm_w - gap - cancel_w, cancel_w)
                    };
                    specs.push((b.hwnd, true, v.1, x, y, w, bh));
                } else {
                    hidden.push(b.hwnd);
                }
                continue;
            }
            let bh = self.px(36.0);
            let y = top + self.px(16.0);
            let right = cw - pad;
            let w = btn_w(&v.1, 36).max(self.px(64.0));
            let x = right - w;
            specs.push((b.hwnd, true, v.1, x, y, w, bh));
        }
        unsafe {
            ReleaseDC(self.hwnd, screen_dc);
        }
        let mut next: Vec<(isize, bool, String, i32, i32, i32, i32)> = Vec::new();
        for hwnd in hidden {
            next.push((hwnd as isize, false, String::new(), 0, 0, 0, 0));
        }
        for (hwnd, _visible, text, x, y, w, h) in specs {
            next.push((hwnd as isize, true, text, x, y, w, h));
        }
        let prev = std::mem::take(&mut self.applied_layout);
        for (key, visible, text, x, y, w, h) in &next {
            let hwnd = *key as HWND;
            let old = prev.iter().find(|p| p.0 == *key);
            let same_rect = old.map_or(false, |p| p.1 && p.3 == *x && p.4 == *y && p.5 == *w && p.6 == *h);
            let same_text = old.map_or(false, |p| p.1 && p.2 == *text);
            let was_visible = old.map_or(false, |p| p.1);
            unsafe {
                if !*visible {
                    if was_visible {
                        ShowWindow(hwnd, SW_HIDE);
                    }
                    continue;
                }
                if !same_rect {
                    MoveWindow(hwnd, *x, *y, *w, *h, 1);
                }
                if !same_text {
                    SetWindowTextW(hwnd, probe::w(text).as_ptr());
                }
                if !was_visible {
                    EnableWindow(hwnd, 1);
                    ShowWindow(hwnd, SW_SHOW);
                }
            }
        }
        self.applied_layout = next;
    }
}

fn draw_text(hdc: HDC, font: HFONT, color: u32, text: &str, rc: &mut RECT, fmt: u32) {
    unsafe {
        let old = SelectObject(hdc, font as HGDIOBJ);
        SetBkMode(hdc, TRANSPARENT as i32);
        SetTextColor(hdc, color);
        let wt = probe::w(text);
        DrawTextW(hdc, wt.as_ptr(), -1, rc, fmt);
        SelectObject(hdc, old);
    }
}

fn text_width(hdc: HDC, font: HFONT, text: &str) -> i32 {
    unsafe {
        let old = SelectObject(hdc, font as HGDIOBJ);
        let wt = probe::w(text);
        let mut rc = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        DrawTextW(
            hdc,
            wt.as_ptr(),
            -1,
            &mut rc,
            DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX,
        );
        SelectObject(hdc, old);
        rc.right - rc.left
    }
}

fn char_width(hdc: HDC, ch: u16) -> i32 {
    unsafe {
        let mut sz: SIZE = std::mem::zeroed();
        GetTextExtentPoint32W(hdc, &ch, 1, &mut sz);
        sz.cx
    }
}

fn tracked_width(hdc: HDC, font: HFONT, text: &str, track: i32) -> i32 {
    unsafe {
        let old = SelectObject(hdc, font as HGDIOBJ);
        let mut total = 0;
        let chars: Vec<u16> = text.encode_utf16().collect();
        for (i, c) in chars.iter().enumerate() {
            total += char_width(hdc, *c);
            if i + 1 < chars.len() {
                total += track;
            }
        }
        SelectObject(hdc, old);
        total
    }
}

fn draw_tracked(hdc: HDC, font: HFONT, color: u32, text: &str, x: i32, y: i32, track: i32) {
    unsafe {
        let old = SelectObject(hdc, font as HGDIOBJ);
        SetBkMode(hdc, TRANSPARENT as i32);
        SetTextColor(hdc, color);
        let mut cx = x;
        for c in text.encode_utf16() {
            let mut rc = RECT {
                left: cx,
                top: y,
                right: cx + 60,
                bottom: y + 40,
            };
            let ch = [c, 0];
            DrawTextW(hdc, ch.as_ptr(), 1, &mut rc, DT_LEFT | DT_SINGLELINE | DT_NOPREFIX);
            cx += char_width(hdc, c) + track;
        }
        SelectObject(hdc, old);
    }
}

fn draw_tracked_right(hdc: HDC, font: HFONT, color: u32, text: &str, right: i32, y: i32, track: i32) {
    let w = tracked_width(hdc, font, text, track);
    draw_tracked(hdc, font, color, text, right - w, y, track);
}

fn fill(hdc: HDC, rc: &RECT, color: u32) {
    unsafe {
        let br = CreateSolidBrush(color);
        FillRect(hdc, rc, br);
        DeleteObject(br as HGDIOBJ);
    }
}

fn round_fill(hdc: HDC, rc: &RECT, radius: i32, color: u32) {
    unsafe {
        let rgn = CreateRoundRectRgn(rc.left, rc.top, rc.right + 1, rc.bottom + 1, radius * 2, radius * 2);
        let br = CreateSolidBrush(color);
        FillRgn(hdc, rgn, br);
        DeleteObject(br as HGDIOBJ);
        DeleteObject(rgn as HGDIOBJ);
    }
}

fn round_border(hdc: HDC, rc: &RECT, radius: i32, color: u32, width: i32) {
    unsafe {
        let pen = CreatePen(PS_SOLID, width, color);
        let oldpen = SelectObject(hdc, pen as HGDIOBJ);
        let oldbrush = SelectObject(hdc, GetStockObject(HOLLOW_BRUSH));
        RoundRect(hdc, rc.left, rc.top, rc.right, rc.bottom, radius * 2, radius * 2);
        SelectObject(hdc, oldbrush);
        SelectObject(hdc, oldpen);
        DeleteObject(pen as HGDIOBJ);
    }
}

fn paint(hwnd: HWND) {
    let a = app();
    unsafe {
        let mut ps: PAINTSTRUCT = std::mem::zeroed();
        let hdc = BeginPaint(hwnd, &mut ps);
        let mut rc: RECT = std::mem::zeroed();
        GetClientRect(hwnd, &mut rc);
        let cw = rc.right;
        let ch = rc.bottom;
        let s = a.scale;
        let px = |v: f32| (v * s) as i32;

        let memdc = CreateCompatibleDC(hdc);
        let bmp = CreateCompatibleBitmap(hdc, cw.max(1), ch.max(1));
        let oldbmp = SelectObject(memdc, bmp as HGDIOBJ);
        fill(memdc, &rc, COLOR_PAPER);

        let pad = px(PAD_X);
        let list_top = px(LIST_TOP);
        let scroll = a.scroll;
        let track = px(1.4);

        let mut tr = RECT {
            left: pad,
            top: px(22.0) - scroll,
            right: cw - pad - px(150.0),
            bottom: px(60.0) - scroll,
        };
        draw_text(memdc, a.fonts.title, COLOR_INK, APP_NAME, &mut tr, DT_LEFT | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS);
        tr.top = px(64.0) - scroll;
        tr.bottom = px(84.0) - scroll;
        tr.right = cw - pad;
        let mut sx = pad;
        for (seg, font, color) in [
            ("Local Unreal Engine MCP servers", &a.fonts.subtitle, COLOR_INK2),
            ("  ·  ", &a.fonts.subtitle, COLOR_INK3),
            ("loopback only", &a.fonts.subtitle_strong, COLOR_INK),
            ("  ·  ", &a.fonts.subtitle, COLOR_INK3),
            ("starts nothing by itself", &a.fonts.subtitle_strong, COLOR_INK),
        ] {
            let mut sr = RECT { left: sx, top: tr.top, right: cw - pad, bottom: tr.bottom };
            let w = text_width(memdc, *font, seg);
            if sx + w > cw - pad {
                break;
            }
            draw_text(memdc, *font, color, seg, &mut sr, DT_LEFT | DT_SINGLELINE | DT_NOPREFIX);
            sx += w;
        }

        let (uline, ucolor) = update_line();
        let mut ur = RECT {
            left: pad,
            top: px(96.0),
            right: cw - pad - px(190.0),
            bottom: px(120.0),
        };
        draw_text(memdc, a.fonts.body, ucolor, &uline, &mut ur, DT_LEFT | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS);

        let top_line = RECT {
            left: pad,
            top: list_top - scroll,
            right: cw - pad,
            bottom: list_top - scroll + 1,
        };
        fill(memdc, &top_line, COLOR_LINE);

        if let Some(err) = &a.config_error {
            let mut er = RECT {
                left: pad,
                top: list_top - scroll + px(22.0),
                right: cw - pad,
                bottom: list_top - scroll + px(46.0),
            };
            draw_text(memdc, a.fonts.name, COLOR_INK, "Config problem", &mut er, DT_LEFT | DT_SINGLELINE | DT_NOPREFIX);
            er.top = list_top - scroll + px(54.0);
            er.bottom = list_top - scroll + px(74.0);
            draw_text(memdc, a.fonts.body, COLOR_BRICK, err, &mut er, DT_LEFT | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS);
            er.top = list_top - scroll + px(80.0);
            er.bottom = list_top - scroll + px(100.0);
            draw_text(memdc, a.fonts.small, COLOR_INK3, "Fix config.toml, then press Reload.", &mut er, DT_LEFT | DT_SINGLELINE | DT_NOPREFIX);
        } else if a.servers.is_empty() {
            let mut er = RECT {
                left: pad,
                top: list_top - scroll + px(22.0),
                right: cw - pad,
                bottom: list_top - scroll + px(46.0),
            };
            draw_text(memdc, a.fonts.name, COLOR_INK, "No servers configured", &mut er, DT_LEFT | DT_SINGLELINE | DT_NOPREFIX);
            er.top = list_top - scroll + px(54.0);
            er.bottom = list_top - scroll + px(74.0);
            draw_text(memdc, a.fonts.body, COLOR_INK2, "Add a [[server]] entry to config.toml, then press Reload.", &mut er, DT_LEFT | DT_SINGLELINE | DT_NOPREFIX);
        }

        for (i, sv) in a.servers.iter().enumerate() {
            let top = a.row_top(i) - scroll;
            let row_h = a.row_height_at(i);
            if top + row_h < 0 || top > ch {
                continue;
            }
            let manual = matches!(a.pending, Pending::Manual(r) if r == i);
            let confirm_stop = matches!(a.pending, Pending::ConfirmStop(r) if r == i);
            let confirm_start = matches!(a.pending, Pending::ConfirmStart(r) if r == i);

            let dot_x = pad + px(3.0);
            let dot_y = top + px(23.0);
            if sv.cfg.error.is_some() {
                let br = CreateSolidBrush(COLOR_BRICK);
                let oldpen = SelectObject(memdc, GetStockObject(NULL_PEN));
                let oldbr = SelectObject(memdc, br as HGDIOBJ);
                Ellipse(memdc, dot_x, dot_y, dot_x + px(9.0), dot_y + px(9.0));
                SelectObject(memdc, oldbr);
                SelectObject(memdc, oldpen);
                DeleteObject(br as HGDIOBJ);
            } else if sv.running {
                let br = CreateSolidBrush(COLOR_GREEN);
                let oldpen = SelectObject(memdc, GetStockObject(NULL_PEN));
                let oldbr = SelectObject(memdc, br as HGDIOBJ);
                Ellipse(memdc, dot_x, dot_y, dot_x + px(10.0), dot_y + px(10.0));
                SelectObject(memdc, oldbr);
                SelectObject(memdc, oldpen);
                DeleteObject(br as HGDIOBJ);
            } else {
                let pen = CreatePen(PS_SOLID, (1.5 * s).round().max(1.0) as i32, COLOR_DOT_OFF);
                let oldpen = SelectObject(memdc, pen as HGDIOBJ);
                let oldbr = SelectObject(memdc, GetStockObject(NULL_BRUSH));
                Ellipse(memdc, dot_x + px(1.0), dot_y + px(1.0), dot_x + px(9.0), dot_y + px(9.0));
                SelectObject(memdc, oldbr);
                SelectObject(memdc, oldpen);
                DeleteObject(pen as HGDIOBJ);
            }

            let content_x = pad + px(26.0);
            let action_right = cw - pad;
            let content_right = action_right - px(ACTION_COL);

            let mut nr = RECT {
                left: content_x,
                top: top + px(14.0),
                right: content_right,
                bottom: top + px(38.0),
            };
            draw_text(memdc, a.fonts.name, COLOR_INK, &sv.cfg.name, &mut nr, DT_LEFT | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS);

            if sv.cfg.error.is_some() {
                draw_tracked_right(memdc, a.fonts.state, COLOR_BRICK, "CONFIG PROBLEM", action_right, top + px(19.0), track);
            } else if !sv.running {
                draw_tracked_right(memdc, a.fonts.state, COLOR_INK3, "STOPPED", action_right, top + px(19.0), track);
            }

            let meta_top = top + px(44.0);
            let meta_bot = top + px(64.0);
            let endpoint = format!("{}:{}", sv.cfg.host, sv.cfg.port);

            if let Some(e) = &sv.cfg.error {
                let mut er = RECT {
                    left: content_x,
                    top: meta_top,
                    right: action_right,
                    bottom: meta_bot,
                };
                draw_text(memdc, a.fonts.body, COLOR_BRICK, e, &mut er, DT_LEFT | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS);
                er.top = top + px(66.0);
                er.bottom = top + px(84.0);
                draw_text(memdc, a.fonts.small, COLOR_INK3, &format!("Entry '{}' is not watched until config.toml is fixed.", sv.cfg.name), &mut er, DT_LEFT | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS);
            } else if sv.running {
                let mut x = content_x;
                let mut seg = |text: &str, font: HFONT, color: u32| {
                    let w = text_width(memdc, font, text);
                    let mut rr = RECT {
                        left: x,
                        top: meta_top,
                        right: x + w + px(4.0),
                        bottom: meta_bot,
                    };
                    draw_text(memdc, font, color, text, &mut rr, DT_LEFT | DT_SINGLELINE | DT_NOPREFIX);
                    x += w;
                };
                if let Some(proj) = &sv.info.project {
                    seg("Project ", a.fonts.small, COLOR_INK3);
                    seg(proj, a.fonts.body, COLOR_INK);
                    seg("   ·   ", a.fonts.small, COLOR_INK3);
                }
                seg(&endpoint, a.fonts.mono_small, COLOR_INK3);
            } else {
                let mut r = RECT {
                    left: content_x,
                    top: meta_top,
                    right: action_right,
                    bottom: meta_bot,
                };
                let w1 = text_width(memdc, a.fonts.mono_small, &endpoint);
                let mut r1 = r;
                r1.right = content_x + w1 + px(4.0);
                draw_text(memdc, a.fonts.mono_small, COLOR_INK2, &endpoint, &mut r1, DT_LEFT | DT_SINGLELINE | DT_NOPREFIX);
                r.left = content_x + w1;
                draw_text(memdc, a.fonts.mono_small, COLOR_INK3, "  ·  nothing is listening", &mut r, DT_LEFT | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS);
            }

            if manual {
                let panel_top = top + px(84.0);
                let rule = RECT {
                    left: content_x,
                    top: panel_top,
                    right: content_x + px(2.0),
                    bottom: panel_top + px(128.0),
                };
                fill(memdc, &rule, COLOR_INK);
                let tx = content_x + px(18.0);
                draw_tracked(memdc, a.fonts.state, COLOR_INK3, "STOP ONLY THE MCP SERVER", tx, panel_top + px(6.0), track);
                let mut lr = RECT {
                    left: tx,
                    top: panel_top + px(26.0),
                    right: action_right,
                    bottom: panel_top + px(44.0),
                };
                draw_text(memdc, a.fonts.body, COLOR_INK, "Run this in the Unreal Editor console (~). The editor stays open.", &mut lr, DT_LEFT | DT_SINGLELINE | DT_NOPREFIX);
                if let Some(cmd) = &sv.cfg.mcp_stop_command {
                    let chip_w = text_width(memdc, a.fonts.mono_code, cmd) + px(28.0);
                    let chip = RECT {
                        left: tx,
                        top: panel_top + px(48.0),
                        right: tx + chip_w,
                        bottom: panel_top + px(84.0),
                    };
                    round_fill(memdc, &chip, px(6.0), COLOR_CHIP);
                    let mut cr = RECT {
                        left: chip.left + px(14.0),
                        top: chip.top,
                        right: chip.right,
                        bottom: chip.bottom,
                    };
                    draw_text(memdc, a.fonts.mono_code, COLOR_INK, cmd, &mut cr, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
                    let mut hr = RECT {
                        left: tx,
                        top: panel_top + px(96.0),
                        right: action_right,
                        bottom: panel_top + px(114.0),
                    };
                    let lead = "Unsaved work is untouched. Start the server again with ";
                    draw_text(memdc, a.fonts.small, COLOR_INK3, lead, &mut hr, DT_LEFT | DT_SINGLELINE | DT_NOPREFIX);
                    let lw = text_width(memdc, a.fonts.small, lead);
                    hr.left = tx + lw;
                    if let Some(restart) = &sv.cfg.mcp_restart_command {
                        draw_text(memdc, a.fonts.mono_small, COLOR_INK2, restart, &mut hr, DT_LEFT | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS);
                    }
                }
            } else if confirm_stop {
                let panel_top = top + px(84.0);
                let rule = RECT {
                    left: content_x,
                    top: panel_top,
                    right: content_x + px(2.0),
                    bottom: panel_top + px(128.0),
                };
                fill(memdc, &rule, COLOR_BRICK);
                let tx = content_x + px(18.0);
                draw_tracked(memdc, a.fonts.state, COLOR_BRICK, "END PROCESS", tx, panel_top + px(6.0), track);
                let confirm_label = format!("Confirm {}", sv.cfg.stop_button.to_lowercase());
                let confirm_w = text_width(memdc, a.fonts.button, &confirm_label) + px(34.0);
                let cancel_w = text_width(memdc, a.fonts.button, "Cancel") + px(34.0);
                let text_right = action_right - confirm_w - px(10.0) - cancel_w - px(24.0);
                let note = format!("End {} pid {}? {}", sv.info.exe, sv.pid, sv.cfg.stop_warning);
                let mut rr = RECT {
                    left: tx,
                    top: panel_top + px(26.0),
                    right: text_right,
                    bottom: panel_top + px(120.0),
                };
                draw_text(memdc, a.fonts.body, COLOR_BRICK, &note, &mut rr, DT_LEFT | DT_WORDBREAK | DT_NOPREFIX | DT_END_ELLIPSIS);
            } else if confirm_start {
                let panel_top = top + px(84.0);
                let rule = RECT {
                    left: content_x,
                    top: panel_top,
                    right: content_x + px(2.0),
                    bottom: panel_top + px(128.0),
                };
                fill(memdc, &rule, COLOR_INK);
                let tx = content_x + px(18.0);
                draw_tracked(memdc, a.fonts.state, COLOR_INK3, "START SERVER", tx, panel_top + px(6.0), track);
                let confirm_w = text_width(memdc, a.fonts.button, "Confirm start") + px(34.0);
                let cancel_w = text_width(memdc, a.fonts.button, "Cancel") + px(34.0);
                let text_right = action_right - confirm_w - px(10.0) - cancel_w - px(24.0);
                let mut rr = RECT {
                    left: tx,
                    top: panel_top + px(26.0),
                    right: text_right,
                    bottom: panel_top + px(120.0),
                };
                draw_text(memdc, a.fonts.body, COLOR_INK2, "Start the configured editor now? Press Confirm start to launch it.", &mut rr, DT_LEFT | DT_WORDBREAK | DT_NOPREFIX | DT_END_ELLIPSIS);
            } else if sv.running && !sv.cfg.stop_side_effect.is_empty() {
                let caption = if sv.cfg.mcp_stop_command.is_some() && !(sv.cfg.allow_terminate && sv.cfg.stop_process.is_some()) {
                    "Stops only the MCP server. Editor stays open.".to_string()
                } else {
                    sv.cfg.stop_side_effect.clone()
                };
                let mut cr = RECT {
                    left: action_right - px(320.0),
                    top: top + px(58.0),
                    right: action_right,
                    bottom: top + px(76.0),
                };
                draw_text(memdc, a.fonts.small, COLOR_INK2, &caption, &mut cr, DT_RIGHT | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS);
            } else if sv.running && sv.cfg.mcp_stop_command.is_some() && !(sv.cfg.allow_terminate && sv.cfg.stop_process.is_some()) {
                let mut cr = RECT {
                    left: action_right - px(320.0),
                    top: top + px(58.0),
                    right: action_right,
                    bottom: top + px(76.0),
                };
                draw_text(memdc, a.fonts.small, COLOR_INK2, "Stops only the MCP server. Editor stays open.", &mut cr, DT_RIGHT | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS);
            }

            let bottom_line = RECT {
                left: pad,
                top: top + row_h - 1,
                right: cw - pad,
                bottom: top + row_h,
            };
            fill(memdc, &bottom_line, COLOR_LINE);
        }

        let footer_y = list_top + a.list_height() - scroll;
        draw_tracked(memdc, a.fonts.state, COLOR_INK3, "LAST ACTION", pad, footer_y + px(18.0), track);

        let mem = format!(
            "Own memory {:.1} MB working set  ·  {:.1} MB private",
            a.self_mem_ws as f64 / (1024.0 * 1024.0),
            a.self_mem_priv as f64 / (1024.0 * 1024.0)
        );
        let mut fr = RECT {
            left: pad,
            top: footer_y + px(16.0),
            right: cw - pad,
            bottom: footer_y + px(34.0),
        };
        draw_text(memdc, a.fonts.small, COLOR_INK3, &mem, &mut fr, DT_RIGHT | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS);

        let last = if a.log.last_line.is_empty() {
            "Nothing stopped or started by this app yet.".to_string()
        } else {
            a.log.last_line.clone()
        };
        let mut fa = RECT {
            left: pad,
            top: footer_y + px(36.0),
            right: cw - pad,
            bottom: footer_y + px(56.0),
        };
        let color = if a.log.last_line.is_empty() { COLOR_INK2 } else { COLOR_INK };
        draw_text(memdc, a.fonts.body, color, &last, &mut fa, DT_LEFT | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS);

        BitBlt(hdc, 0, 0, cw, ch, memdc, 0, 0, SRCCOPY);
        SelectObject(memdc, oldbmp);
        DeleteObject(bmp as HGDIOBJ);
        DeleteDC(memdc);
        EndPaint(hwnd, &mut ps);
    }
}

fn draw_button_item(dis: &DRAWITEMSTRUCT) {
    let a = app();
    let Some(b) = a.buttons.iter().find(|b| b.hwnd == dis.hwndItem) else {
        return;
    };
    let Some((_kind, text, style)) = a.button_visual(b.kind, b.row) else {
        return;
    };
    let hdc = dis.hDC;
    let rc = dis.rcItem;
    let pressed = dis.itemState & ODS_SELECTED != 0;
    let radius = a.px(7.0);
    match style {
        BtnStyle::Link => {
            fill(hdc, &rc, COLOR_PAPER);
            if pressed {
                round_fill(hdc, &rc, a.px(6.0), COLOR_CHIP);
            }
            let mut tr = rc;
            draw_text(hdc, a.fonts.link, COLOR_INK2, &text, &mut tr, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
        }
        BtnStyle::Outline => {
            let fill_color = if pressed { COLOR_PRESSED } else { COLOR_PAPER };
            round_fill(hdc, &rc, radius, fill_color);
            round_border(hdc, &rc, radius, COLOR_OUTLINE, 1);
            let mut tr = rc;
            draw_text(hdc, a.fonts.button, COLOR_INK, &text, &mut tr, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
        }
        BtnStyle::SolidInk => {
            let fill_color = if pressed { rgb(52, 60, 70) } else { COLOR_INK };
            round_fill(hdc, &rc, radius, fill_color);
            let mut tr = rc;
            draw_text(hdc, a.fonts.button, rgb(255, 255, 255), &text, &mut tr, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
        }
        BtnStyle::BrickSolid => {
            let fill_color = if pressed { COLOR_BRICK_DARK } else { COLOR_BRICK };
            round_fill(hdc, &rc, radius, fill_color);
            let mut tr = rc;
            draw_text(hdc, a.fonts.button, rgb(255, 255, 255), &text, &mut tr, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
        }
    }
    if dis.itemState & ODS_FOCUS != 0 && dis.itemState & ODS_NOFOCUSRECT == 0 {
        let mut fr = rc;
        fr.left += a.px(4.0);
        fr.right -= a.px(4.0);
        fr.top += a.px(4.0);
        fr.bottom -= a.px(4.0);
        unsafe {
            DrawFocusRect(hdc, &fr);
        }
    }
    let _ = ODS_DISABLED;
}

fn update_button_label() -> &'static str {
    match update::state() {
        update::Upd::Available(_) => "Install update",
        update::Upd::Downloading => "Downloading…",
        update::Upd::Ready(_) => "Restart to update",
        update::Upd::Checking => "Checking…",
        _ => "Check for updates",
    }
}

fn update_line() -> (String, u32) {
    match update::state() {
        update::Upd::Idle | update::Upd::Checking => ("Checking for updates…".to_string(), COLOR_INK2),
        update::Upd::Latest => (format!("Version {}  ·  up to date", APP_VERSION), COLOR_INK2),
        update::Upd::Available(r) => (format!("Update available: v{}  ·  you have {}", r.version, APP_VERSION), COLOR_INK),
        update::Upd::Downloading => ("Downloading update…".to_string(), COLOR_INK2),
        update::Upd::Ready(v) => (format!("Update v{} downloaded and verified. Restart to apply.", v), COLOR_INK),
        update::Upd::Failed(e) => (format!("Update check: {}", e), COLOR_INK2),
    }
}

fn apply_update() {
    let a = app();
    let cur = match std::env::current_exe() {
        Ok(p) => p,
        Err(e) => {
            a.log.append(&format!("{} update failed: {}", now_stamp(), e));
            refresh();
            return;
        }
    };
    let dir = cur.parent().map(|p| p.to_path_buf()).unwrap_or_default();
    let newp = dir.join("falkoro-unreal-mcp.update.exe");
    let oldp = dir.join("falkoro-unreal-mcp.old.exe");
    if !newp.exists() {
        a.log.append(&format!("{} update file missing", now_stamp()));
        refresh();
        return;
    }
    let _ = std::fs::remove_file(&oldp);
    if let Err(e) = std::fs::rename(&cur, &oldp) {
        a.log.append(&format!("{} update failed: {}", now_stamp(), e));
        refresh();
        return;
    }
    if let Err(e) = std::fs::rename(&newp, &cur) {
        let _ = std::fs::rename(&oldp, &cur);
        a.log.append(&format!("{} update failed: {}", now_stamp(), e));
        refresh();
        return;
    }
    let ver = a.upd_version.clone();
    match probe::start_process(&[cur.to_string_lossy().into_owned(), "--after-update".to_string()]) {
        Ok(_) => {
            a.log.append(&format!("{} updated to v{} at {}", now_stamp(), ver, now_hm()));
            unsafe {
                PostQuitMessage(0);
            }
        }
        Err(e) => {
            let _ = std::fs::remove_file(&cur);
            let _ = std::fs::rename(&oldp, &cur);
            a.log.append(&format!("{} update restart failed: {}", now_stamp(), e));
            refresh();
        }
    }
}

fn on_command(id: usize) {
    let a = app();
    match id {
        ID_RELOAD => {
            a.reload_config(&format!("config reloaded at {}", now_hm()));
        }
        ID_UPDATE => {
            match update::state() {
                update::Upd::Available(rel) => {
                    let dest = std::env::current_exe()
                        .ok()
                        .and_then(|p| p.parent().map(|d| d.join("falkoro-unreal-mcp.update.exe")));
                    if let Some(dest) = dest {
                        a.upd_version = rel.version.clone();
                        update::spawn_download(rel, dest);
                    }
                }
                update::Upd::Ready(_) => apply_update(),
                update::Upd::Checking | update::Upd::Downloading => {}
                _ => {
                    a.last_check = Some(std::time::Instant::now());
                    update::spawn_check(APP_VERSION.to_string());
                }
            }
            refresh();
        }
        ID_ABOUT => unsafe {
            let body = format!(
                "{}\r\nVersion {}\r\n\r\nShows whether each local Unreal Engine MCP server listed in config.toml is running and how to stop it.\r\n\r\nStop MCP only never touches the editor: it copies the editor console command ModelContextProtocol.StopServer so you can run it in the editor yourself. The Unreal Editor entry has allow_terminate = false, so this app never ends the editor. Other entries that allow it keep their own confirmed stop, which ends that process and its unsaved work.\r\n\r\nLoopback only (127.0.0.1 / ::1). Never reads tokens or credentials. Never starts anything by itself.\r\n\r\nUpdates: checked over HTTPS from the public GitHub releases of github.com/falkoro/falkoro-unreal-mcp. An update replaces only this app's own exe and restarts the app, never an editor.\r\n\r\nMemory: polls every {} s with Win32 calls only, no helper processes; the log file is capped at 256 KB.\r\n\r\nConfig: {}\r\nLog: {}",
                APP_NAME,
                APP_VERSION,
                a.poll_ms / 1000,
                a.config_path.display(),
                a.log.path.display()
            );
            MessageBoxW(
                a.hwnd,
                probe::w(&body).as_ptr(),
                probe::w(APP_NAME).as_ptr(),
                MB_OK | MB_ICONINFORMATION,
            );
        },
        _ if id >= ID_ROW_BASE => {
            let rel = id - ID_ROW_BASE;
            let row = rel / ROW_BUTTONS;
            let kind = ROW_KINDS[rel % ROW_BUTTONS];
            if row >= a.servers.len() {
                return;
            }
            on_row_command(row, kind);
        }
        _ => {}
    }
}

fn on_row_command(row: usize, kind: BtnKind) {
    let a = app();
    match kind {
        BtnKind::Stop => ask_stop(row),
        BtnKind::EndEditor => ask_end_editor(row),
        BtnKind::ConfirmStop => confirm_stop(row),
        BtnKind::CopyCmd => copy_command(row),
        BtnKind::Close | BtnKind::Cancel => {
            a.pending = Pending::None;
            refresh();
        }
        BtnKind::Start => ask_start(row),
        BtnKind::ConfirmStart => confirm_start(row),
        _ => {}
    }
}

fn refresh() {
    let a = app();
    a.resize_to_content();
    a.layout();
    unsafe {
        InvalidateRect(a.hwnd, std::ptr::null(), 0);
    }
}

fn ask_stop(row: usize) {
    let a = app();
    a.probe_all();
    let sv = &a.servers[row];
    if !sv.running {
        a.pending = Pending::None;
        refresh();
        return;
    }
    if sv.cfg.mcp_stop_command.is_some() {
        a.pending = Pending::Manual(row);
        refresh();
        return;
    }
    let info = sv.info.clone();
    let pid = sv.pid;
    let name = sv.cfg.name.clone();
    let host = sv.cfg.host.clone();
    let port = sv.cfg.port;
    match a.matches_stop_rule(row, &info) {
        Ok(()) => a.pending = Pending::ConfirmStop(row),
        Err(e) => {
            a.pending = Pending::None;
            a.log.append(&format!(
                "{} not stopped: {} pid {} on {}:{} ({})",
                now_stamp(),
                name,
                pid,
                host,
                port,
                e
            ));
        }
    }
    refresh();
}

fn ask_end_editor(row: usize) {
    let a = app();
    a.probe_all();
    let sv = &a.servers[row];
    if !sv.running || !sv.cfg.allow_terminate || sv.cfg.stop_process.is_none() {
        a.pending = Pending::None;
        refresh();
        return;
    }
    let info = sv.info.clone();
    let pid = sv.pid;
    let name = sv.cfg.name.clone();
    let host = sv.cfg.host.clone();
    let port = sv.cfg.port;
    match a.matches_stop_rule(row, &info) {
        Ok(()) => a.pending = Pending::ConfirmStop(row),
        Err(e) => {
            a.pending = Pending::None;
            a.log.append(&format!(
                "{} not stopped: {} pid {} on {}:{} ({})",
                now_stamp(),
                name,
                pid,
                host,
                port,
                e
            ));
        }
    }
    refresh();
}

fn copy_command(row: usize) {
    let a = app();
    let sv = &a.servers[row];
    let cmd = sv.cfg.mcp_stop_command.clone().unwrap_or_default();
    if cmd.is_empty() {
        return;
    }
    let ok = probe::copy_to_clipboard(&cmd);
    let hm = now_hm();
    if ok {
        a.log.append(&format!(
            "{} copied at {}. Run it in the editor console (~) to stop only the MCP server.",
            cmd, hm
        ));
    } else {
        a.log.append(&format!("{} could not copy '{}' to the clipboard", now_stamp(), cmd));
    }
    refresh();
}

fn confirm_stop(row: usize) {
    let a = app();
    a.probe_all();
    let sv = &a.servers[row];
    let pid = sv.pid;
    let name = sv.cfg.name.clone();
    let host = sv.cfg.host.clone();
    let port = sv.cfg.port;
    let ipv6 = sv.cfg.ipv6;
    let info = sv.info.clone();
    let allowed = sv.cfg.allow_terminate && sv.cfg.stop_process.is_some();
    a.pending = Pending::None;
    if !sv.running || pid == 0 || !allowed {
        refresh();
        return;
    }
    if let Err(e) = a.matches_stop_rule(row, &info) {
        a.log.append(&format!(
            "{} not stopped: {} pid {} on {}:{} ({})",
            now_stamp(),
            name,
            pid,
            host,
            port,
            e
        ));
        refresh();
        return;
    }
    let hm = now_hm();
    match probe::stop_process(pid) {
        Ok(()) => {
            let closed = probe::wait_port_closed(port, ipv6, 4000);
            let who = match &info.project {
                Some(p) => format!("{} project {}", info.exe, p),
                None => info.exe.clone(),
            };
            let line = if closed {
                format!(
                    "{} stopped by {} at {}: {}  pid {}  {}  port {}:{} now closed",
                    now_stamp(),
                    APP_NAME,
                    hm,
                    name,
                    pid,
                    who,
                    host,
                    port
                )
            } else {
                format!(
                    "{} stop sent by {} at {}: {} pid {} but port {}:{} is still listening",
                    now_stamp(),
                    APP_NAME,
                    hm,
                    name,
                    pid,
                    host,
                    port
                )
            };
            a.log.append(&line);
        }
        Err(e) => {
            a.log.append(&format!(
                "{} stop failed for {} pid {} on {}:{}: {}",
                now_stamp(),
                name,
                pid,
                host,
                port,
                e
            ));
        }
    }
    a.probe_all();
    refresh();
}

fn ask_start(row: usize) {
    let a = app();
    a.probe_all();
    let sv = &a.servers[row];
    if sv.running || sv.cfg.start.is_none() || sv.cfg.error.is_some() {
        return;
    }
    a.pending = Pending::ConfirmStart(row);
    refresh();
}

fn confirm_start(row: usize) {
    let a = app();
    a.pending = Pending::None;
    let sv = &a.servers[row];
    let name = sv.cfg.name.clone();
    let args = sv.cfg.start.clone().unwrap_or_default();
    let hm = now_hm();
    match probe::start_process(&args) {
        Ok(pid) => {
            a.log.append(&format!(
                "{} started by {} at {}: {} pid {} (configured command)",
                now_stamp(),
                APP_NAME,
                hm,
                name,
                pid
            ));
        }
        Err(e) => {
            a.log.append(&format!("{} start failed for {}: {}", now_stamp(), name, e));
        }
    }
    refresh();
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            paint(hwnd);
            0
        }
        WM_ERASEBKGND => 1,
        WM_DRAWITEM => {
            let dis = &*(lparam as *const DRAWITEMSTRUCT);
            draw_button_item(dis);
            1
        }
        WM_SIZE => {
            app().layout();
            InvalidateRect(hwnd, std::ptr::null(), 0);
            0
        }
        WM_TIMER => {
            let a = app();
            let mtime = std::fs::metadata(&a.config_path)
                .and_then(|m| m.modified())
                .ok();
            if mtime != a.config_mtime {
                a.reload_config(&format!("config reloaded at {}", now_hm()));
            } else {
                let mut changed = a.probe_all();
                let st = update::state();
                let tag = match &st {
                    update::Upd::Idle => "idle".to_string(),
                    update::Upd::Checking => "checking".to_string(),
                    update::Upd::Latest => "latest".to_string(),
                    update::Upd::Available(r) => format!("avail:{}", r.version),
                    update::Upd::Downloading => "downloading".to_string(),
                    update::Upd::Ready(v) => format!("ready:{}", v),
                    update::Upd::Failed(e) => format!("failed:{}", e),
                };
                if tag != a.last_upd_tag {
                    match &st {
                        update::Upd::Available(r) => a.log.append(&format!("{} update available: v{}", now_stamp(), r.version)),
                        update::Upd::Ready(v) => a.log.append(&format!("{} update v{} downloaded and verified", now_stamp(), v)),
                        update::Upd::Failed(e) => a.log.append(&format!("{} update check: {}", now_stamp(), e)),
                        _ => {}
                    }
                    a.last_upd_tag = tag;
                    changed = true;
                }
                if a.last_check.map_or(true, |t| t.elapsed().as_secs() >= UPDATE_EVERY_SECS) {
                    a.last_check = Some(std::time::Instant::now());
                    update::spawn_check(APP_VERSION.to_string());
                    changed = true;
                }
                if changed {
                    a.resize_to_content();
                    a.layout();
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                }
            }
            0
        }
        WM_MOUSEWHEEL => {
            let a = app();
            let delta = (((wparam >> 16) & 0xFFFF) as i16) as i32;
            a.scroll -= delta / 120 * (40.0 * a.scale) as i32;
            a.layout();
            InvalidateRect(hwnd, std::ptr::null(), 0);
            0
        }
        WM_COMMAND => {
            let id = (wparam & 0xFFFF) as usize;
            let code = ((wparam >> 16) & 0xFFFF) as usize;
            if code == 0 {
                on_command(id);
            }
            0
        }
        WM_DESTROY => {
            let a = app();
            KillTimer(hwnd, 1);
            for f in a.fonts.all() {
                DeleteObject(f as HGDIOBJ);
            }
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn main() {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."));
    let config_path = exe_dir.join("config.toml");
    if !config_path.exists() {
        let _ = std::fs::write(&config_path, config::DEFAULT_CONFIG);
    }
    let log = Logbook::new(exe_dir.join("falkoro-unreal-mcp.log"));

    unsafe {
        let user32 = GetModuleHandleW(probe::w("user32.dll").as_ptr());
        if !user32.is_null() {
            if let Some(p) = GetProcAddress(user32, b"SetProcessDpiAwarenessContext\0".as_ptr()) {
                let f: unsafe extern "system" fn(isize) -> i32 = std::mem::transmute(p);
                f(-4);
            }
        }
        let screen_dc = GetDC(std::ptr::null_mut());
        let dpi = GetDeviceCaps(screen_dc, 88);
        ReleaseDC(std::ptr::null_mut(), screen_dc);
        let scale = if dpi >= 96 { dpi as f32 / 96.0 } else { 1.0 };

        let inst = GetModuleHandleW(std::ptr::null());
        let class_name = probe::w("FalkoroUnrealMcpWindow");
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wndproc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: inst,
            hIcon: LoadImageW(inst, 1 as *const u16, IMAGE_ICON, GetSystemMetrics(SM_CXICON), GetSystemMetrics(SM_CYICON), LR_DEFAULTCOLOR) as HICON,
            hCursor: windows_sys::Win32::UI::WindowsAndMessaging::LoadCursorW(
                std::ptr::null_mut(),
                windows_sys::Win32::UI::WindowsAndMessaging::IDC_ARROW,
            ),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: class_name.as_ptr(),
            hIconSm: LoadImageW(inst, 1 as *const u16, IMAGE_ICON, GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON), LR_DEFAULTCOLOR) as HICON,
        };
        RegisterClassExW(&wc);

        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
        let hwnd = CreateWindowExW(
            0,
            class_name.as_ptr(),
            probe::w(APP_NAME).as_ptr(),
            style,
            80,
            60,
            (WIN_W * scale) as i32,
            (360.0 * scale) as i32,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            inst,
            std::ptr::null(),
        );
        if hwnd.is_null() {
            return;
        }
        let big_icon = LoadImageW(inst, 1 as *const u16, IMAGE_ICON, GetSystemMetrics(SM_CXICON), GetSystemMetrics(SM_CYICON), LR_DEFAULTCOLOR);
        let small_icon = LoadImageW(inst, 1 as *const u16, IMAGE_ICON, GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON), LR_DEFAULTCOLOR);
        if !big_icon.is_null() {
            SendMessageW(hwnd, WM_SETICON, ICON_BIG as usize, big_icon as isize);
        }
        if !small_icon.is_null() {
            SendMessageW(hwnd, WM_SETICON, ICON_SMALL as usize, small_icon as isize);
        }

        APP = Some(App {
            hwnd,
            inst,
            config_path,
            config_mtime: None,
            log,
            servers: Vec::new(),
            config_error: None,
            poll_ms: 2000,
            pending: Pending::None,
            scroll: 0,
            scale,
            fonts: Fonts::new(scale),
            buttons: Vec::new(),
            self_mem_ws: 0,
            self_mem_priv: 0,
            work_area_h: GetSystemMetrics(SM_CYSCREEN),
            applied_layout: Vec::new(),
            last_upd_tag: String::new(),
            last_check: None,
            upd_version: String::new(),
        });

        let a = app();
        a.make_button(ID_RELOAD, BtnKind::Reload, 0, "Reload");
        a.make_button(ID_ABOUT, BtnKind::About, 0, "About");
        a.make_button(ID_UPDATE, BtnKind::Update, 0, update_button_label());

        a.reload_config("");
        ShowWindow(hwnd, SW_SHOW);
        {
            let a = app();
            if std::env::args().any(|x| x == "--after-update") {
                a.log.append(&format!("{} updated to v{} at {}", now_stamp(), APP_VERSION, now_hm()));
            }
            if let Ok(cur) = std::env::current_exe() {
                if let Some(d) = cur.parent() {
                    let _ = std::fs::remove_file(d.join("falkoro-unreal-mcp.old.exe"));
                }
            }
            a.last_check = Some(std::time::Instant::now());
            update::spawn_check(APP_VERSION.to_string());
        }
        UpdateWindow(hwnd);

        let mut msg: windows_sys::Win32::UI::WindowsAndMessaging::MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
