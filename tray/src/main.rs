#![windows_subsystem = "windows"]

use serde::Deserialize;
use std::{
    ffi::OsStr,
    mem::{size_of, zeroed},
    os::windows::{ffi::OsStrExt, process::CommandExt},
    process::Command,
    ptr::{null, null_mut},
    sync::mpsc::{self, Receiver},
    thread,
};
use winapi::{
    shared::{
        minwindef::{LPARAM, LRESULT, UINT, WPARAM},
        windef::{HBRUSH, HICON, HWND, POINT, RECT},
        winerror::ERROR_ALREADY_EXISTS,
    },
    um::{
        errhandlingapi::GetLastError,
        handleapi::CloseHandle,
        libloaderapi::GetModuleHandleW,
        shellapi::{
            NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
        },
        synchapi::CreateMutexW,
        wingdi::{
            CreateFontW, CreateSolidBrush, DEFAULT_CHARSET, DEFAULT_PITCH, DeleteObject,
            FF_DONTCARE, FW_NORMAL, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
        },
        winuser::*,
    },
};

const TRAY: UINT = WM_APP + 1;
const RESHOW: UINT = WM_APP + 2;
const TIMER: usize = 1;
const POWER: usize = 101;
const REFRESH: usize = 102;
const SHOW: usize = 103;
const EXIT: usize = 104;

#[derive(Deserialize, Debug)]
struct Reply {
    ok: bool,
    connected: bool,
    mode: String,
    ip: String,
    message: String,
}

struct App {
    connected: Option<bool>,
    busy: bool,
    rx: Option<Receiver<Result<Reply, String>>>,
    status: String,
    ip: String,
    detail: String,
    button: HWND,
    refresh: HWND,
    font: winapi::shared::windef::HFONT,
    icon: HICON,
    tray: NOTIFYICONDATAW,
}

fn wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}
fn parse_reply(stdout: &[u8], success: bool) -> Result<Reply, String> {
    let reply: Reply =
        serde_json::from_slice(stdout).map_err(|_| "상태 응답을 읽을 수 없습니다.".to_string())?;
    if !reply.ok || !success {
        return Err(if reply.message.is_empty() {
            "명령을 완료하지 못했습니다.".into()
        } else {
            reply.message
        });
    }
    match (reply.connected, reply.mode.as_str()) {
        (true, "seattle") | (false, "off") => Ok(reply),
        _ => Err(if reply.message.is_empty() {
            "연결 상태를 확인하지 못했습니다.".into()
        } else {
            reply.message
        }),
    }
}
fn run(action: &'static str) -> Result<Reply, String> {
    let exe = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .with_file_name("joons-vpn.exe");
    let output = Command::new(exe)
        .arg(action)
        .creation_flags(0x08000000)
        .output()
        .map_err(|e| format!("실행 실패: {e}"))?;
    parse_reply(&output.stdout, output.status.success())
}
unsafe fn start(hwnd: HWND, app: &mut App, action: &'static str) {
    unsafe {
        if app.busy {
            return;
        }
        app.busy = true;
        app.status = if action == "status" {
            "상태 확인 중".into()
        } else {
            "연결 상태 변경 중".into()
        };
        app.detail = "잠시만 기다려 주세요.".into();
        app.ip.clear();
        EnableWindow(app.button, 0);
        EnableWindow(app.refresh, 0);
        InvalidateRect(hwnd, null(), 1);
        let (tx, rx) = mpsc::channel();
        app.rx = Some(rx);
        thread::spawn(move || {
            let result = run(action).and_then(|reply| {
                if action == "status" || reply.connected == (action == "on") {
                    Ok(reply)
                } else {
                    Err("요청한 연결 상태를 확인하지 못했습니다.".into())
                }
            });
            let _ = tx.send(result);
        });
    }
}
unsafe fn complete(hwnd: HWND, app: &mut App) {
    unsafe {
        let result = match app.rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            Some(v) => v,
            None => return,
        };
        app.rx = None;
        app.busy = false;
        match result {
            Ok(r) => {
                app.connected = Some(r.connected);
                app.status = if r.connected {
                    "안전하게 연결됨"
                } else {
                    "연결 꺼짐"
                }
                .into();
                app.ip = if r.connected && r.ip.parse::<std::net::IpAddr>().is_ok() {
                    format!("확인된 IP  {}", r.ip)
                } else {
                    "확인된 IP  —".into()
                };
                app.detail = if r.connected {
                    format!("시애틀  ·  {}", r.mode)
                } else {
                    "시애틀 서버에 연결할 준비가 되었습니다.".into()
                };
            }
            Err(e) => {
                app.connected = None;
                app.status = "상태 확인 실패".into();
                app.ip = "확인된 IP  —".into();
                app.detail = e;
            }
        }
        SetWindowTextW(
            app.button,
            wide(if app.connected == Some(false) {
                "⏻  연결 켜기"
            } else {
                "⏻  연결 끄기"
            })
            .as_ptr(),
        );
        EnableWindow(app.button, 1);
        EnableWindow(app.refresh, 1);
        InvalidateRect(hwnd, null(), 1);
    }
}
unsafe fn text(dc: winapi::shared::windef::HDC, s: &str, rect: &mut RECT, color: u32, flags: u32) {
    unsafe {
        SetTextColor(dc, color);
        DrawTextW(dc, wide(s).as_ptr(), -1, rect, flags);
    }
}
unsafe fn icon() -> HICON {
    unsafe {
        let mut pixels = [0u8; 32 * 32 * 4];
        for y in 0..32i32 {
            for x in 0..32i32 {
                let dx = x - 16;
                let dy = y - 16;
                let d = dx * dx + dy * dy;
                let i = ((y * 32 + x) * 4) as usize;
                if d < 225 {
                    pixels[i] = 0x70;
                    pixels[i + 1] = 0x55;
                    pixels[i + 2] = 0x28;
                    pixels[i + 3] = 255;
                }
                if (d > 55 && d < 100 && (y > 11 || dx.abs() > 4))
                    || (dx.abs() <= 1 && (7..=16).contains(&y))
                {
                    pixels[i] = 255;
                    pixels[i + 1] = 255;
                    pixels[i + 2] = 255;
                    pixels[i + 3] = 255;
                }
            }
        }
        let mask = [0u8; 128];
        CreateIcon(
            GetModuleHandleW(null()),
            32,
            32,
            1,
            32,
            mask.as_ptr(),
            pixels.as_ptr(),
        )
    }
}
unsafe extern "system" fn wndproc(hwnd: HWND, msg: UINT, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut App;
        if msg == WM_NCCREATE {
            let cs = &*(lp as *const CREATESTRUCTW);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        if ptr.is_null() {
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        let app = &mut *ptr;
        match msg {
            WM_COMMAND => match wp & 0xffff {
                POWER => start(
                    hwnd,
                    app,
                    if app.connected == Some(false) {
                        "on"
                    } else {
                        "off"
                    },
                ),
                REFRESH => start(hwnd, app, "status"),
                SHOW => {
                    ShowWindow(hwnd, SW_SHOW);
                    SetForegroundWindow(hwnd);
                }
                EXIT => {
                    DestroyWindow(hwnd);
                }
                _ => {}
            },
            WM_TIMER => complete(hwnd, app),
            RESHOW => {
                ShowWindow(hwnd, SW_RESTORE);
                SetForegroundWindow(hwnd);
            }
            WM_CLOSE => {
                ShowWindow(hwnd, SW_HIDE);
            }
            TRAY => match lp as u32 {
                WM_LBUTTONUP | WM_LBUTTONDBLCLK => {
                    ShowWindow(hwnd, SW_SHOW);
                    SetForegroundWindow(hwnd);
                }
                WM_RBUTTONUP => {
                    let menu = CreatePopupMenu();
                    AppendMenuW(menu, MF_STRING, SHOW, wide("열기").as_ptr());
                    AppendMenuW(menu, MF_STRING, REFRESH, wide("새로고침").as_ptr());
                    AppendMenuW(menu, MF_SEPARATOR, 0, null());
                    AppendMenuW(menu, MF_STRING, EXIT, wide("종료").as_ptr());
                    let mut point: POINT = zeroed();
                    GetCursorPos(&mut point);
                    SetForegroundWindow(hwnd);
                    TrackPopupMenu(menu, TPM_RIGHTBUTTON, point.x, point.y, 0, hwnd, null());
                    DestroyMenu(menu);
                }
                _ => {}
            },
            WM_PAINT => {
                let mut ps: PAINTSTRUCT = zeroed();
                let dc = BeginPaint(hwnd, &mut ps);
                let mut rect = RECT {
                    left: 0,
                    top: 0,
                    right: 390,
                    bottom: 340,
                };
                let bg = CreateSolidBrush(0x00251b18);
                FillRect(dc, &rect, bg);
                DeleteObject(bg as _);
                SelectObject(dc, app.font as _);
                SetBkMode(dc, TRANSPARENT as i32);
                rect = RECT {
                    left: 28,
                    top: 25,
                    right: 360,
                    bottom: 58,
                };
                text(
                    dc,
                    "JOONS VPN",
                    &mut rect,
                    0x00ffffff,
                    DT_LEFT | DT_SINGLELINE,
                );
                rect = RECT {
                    left: 28,
                    top: 63,
                    right: 360,
                    bottom: 92,
                };
                text(
                    dc,
                    "시애틀  ·  VPN",
                    &mut rect,
                    0x00c5afa5,
                    DT_LEFT | DT_SINGLELINE,
                );
                rect = RECT {
                    left: 28,
                    top: 120,
                    right: 360,
                    bottom: 150,
                };
                text(
                    dc,
                    &app.status,
                    &mut rect,
                    0x00ffffff,
                    DT_LEFT | DT_SINGLELINE,
                );
                rect = RECT {
                    left: 28,
                    top: 157,
                    right: 360,
                    bottom: 184,
                };
                text(dc, &app.ip, &mut rect, 0x00c5afa5, DT_LEFT | DT_SINGLELINE);
                rect = RECT {
                    left: 28,
                    top: 194,
                    right: 360,
                    bottom: 247,
                };
                text(
                    dc,
                    &app.detail,
                    &mut rect,
                    0x00c5afa5,
                    DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS,
                );
                EndPaint(hwnd, &ps);
            }
            WM_DESTROY => {
                Shell_NotifyIconW(NIM_DELETE, &mut app.tray);
                KillTimer(hwnd, TIMER);
                DestroyIcon(app.icon);
                DeleteObject(app.font as _);
                PostQuitMessage(0);
            }
            _ => return DefWindowProcW(hwnd, msg, wp, lp),
        }
        0
    }
}
fn main() {
    unsafe {
        let instance = GetModuleHandleW(null());
        let class = wide("JoonsVpnTrayWindow");
        let hidden = std::env::args_os().any(|arg| arg == "--tray");
        let mutex = CreateMutexW(null_mut(), 0, wide("Local\\JOONS-VPN-Tray").as_ptr());
        if mutex.is_null() {
            return;
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if !hidden {
                let mut hwnd = null_mut();
                for _ in 0..100 {
                    hwnd = FindWindowW(class.as_ptr(), null());
                    if !hwnd.is_null() {
                        break;
                    }
                    thread::sleep(std::time::Duration::from_millis(50));
                }
                if hwnd.is_null() {
                    MessageBoxW(
                        null_mut(),
                        wide("실행 중인 창을 찾을 수 없습니다.").as_ptr(),
                        wide("JOONS VPN").as_ptr(),
                        MB_OK | MB_ICONERROR,
                    );
                } else {
                    AllowSetForegroundWindow(ASFW_ANY);
                    PostMessageW(hwnd, RESHOW, 0, 0);
                }
            }
            CloseHandle(mutex);
            return;
        }
        let icon = icon();
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wndproc),
            hInstance: instance,
            lpszClassName: class.as_ptr(),
            hIcon: icon,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: null_mut() as HBRUSH,
            ..zeroed()
        };
        if RegisterClassW(&wc) == 0 {
            return;
        }
        let font = CreateFontW(
            -18,
            0,
            0,
            0,
            FW_NORMAL,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            0,
            0,
            0,
            DEFAULT_PITCH | FF_DONTCARE,
            wide("맑은 고딕").as_ptr(),
        );
        let mut app = Box::new(App {
            connected: None,
            busy: false,
            rx: None,
            status: "상태 확인 중".into(),
            ip: String::new(),
            detail: String::new(),
            button: null_mut(),
            refresh: null_mut(),
            font,
            icon,
            tray: zeroed(),
        });
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            wide("JOONS VPN").as_ptr(),
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            406,
            379,
            null_mut(),
            null_mut(),
            instance,
            (&mut *app) as *mut App as _,
        );
        if hwnd.is_null() {
            return;
        }
        app.button = CreateWindowExW(
            0,
            wide("BUTTON").as_ptr(),
            wide("⏻  연결 켜기").as_ptr(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_PUSHBUTTON,
            28,
            264,
            210,
            43,
            hwnd,
            POWER as _,
            instance,
            null_mut(),
        );
        app.refresh = CreateWindowExW(
            0,
            wide("BUTTON").as_ptr(),
            wide("새로고침").as_ptr(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_PUSHBUTTON,
            247,
            264,
            112,
            43,
            hwnd,
            REFRESH as _,
            instance,
            null_mut(),
        );
        SendMessageW(app.button, WM_SETFONT, font as usize, 1);
        SendMessageW(app.refresh, WM_SETFONT, font as usize, 1);
        app.tray.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        app.tray.hWnd = hwnd;
        app.tray.uID = 1;
        app.tray.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        app.tray.uCallbackMessage = TRAY;
        app.tray.hIcon = icon;
        let tip = wide("JOONS VPN");
        app.tray.szTip[..tip.len()].copy_from_slice(&tip);
        if Shell_NotifyIconW(NIM_ADD, &mut app.tray) == 0 {
            MessageBoxW(
                hwnd,
                wide("알림 영역 아이콘을 만들지 못했습니다.").as_ptr(),
                wide("JOONS VPN").as_ptr(),
                MB_OK | MB_ICONERROR,
            );
            DestroyWindow(hwnd);
            return;
        }
        SetTimer(hwnd, TIMER, 150, None);
        if !hidden {
            ShowWindow(hwnd, SW_SHOW);
            UpdateWindow(hwnd);
        }
        start(hwnd, &mut app, "status");
        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        CloseHandle(mutex);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accepts_clean_off() {
        let reply = parse_reply(
            br#"{"ok":true,"connected":false,"mode":"off","ip":"","message":""}"#,
            true,
        )
        .unwrap();
        assert!(!reply.connected);
    }
    #[test]
    fn surfaces_json_on_error_exit() {
        let err = parse_reply(
            br#"{"ok":false,"connected":false,"mode":"","ip":"","message":"failed"}"#,
            false,
        )
        .unwrap_err();
        assert_eq!(err, "failed");
    }
    #[test]
    fn rejects_invalid_response() {
        assert!(parse_reply(b"not json", true).is_err());
    }
    #[test]
    fn rejects_unverified_exit_even_when_ok() {
        assert!(parse_reply(br#"{"ok":true,"connected":true,"mode":"unverified","ip":"","message":"unverified"}"#, true).is_err());
    }
}
