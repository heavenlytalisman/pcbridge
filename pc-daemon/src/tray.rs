use crate::mdns::detect_local_ipv4;
use crate::state::AppState;
use anyhow::{Context, Result};
use qrcode::render::svg;
use qrcode::QrCode;
use serde::Serialize;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::ptr;
use std::sync::Arc;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, FindWindowW, GetMessageW, PostQuitMessage, SetForegroundWindow, ShowWindow,
    TranslateMessage, MSG, SW_RESTORE, SW_SHOWNORMAL,
};
use winreg::enums::HKEY_CURRENT_USER;
use winreg::RegKey;

const RUN_REG_PATH: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE_NAME: &str = "PCBridge";

#[derive(Serialize)]
struct PairingPayload<'a> {
    host: &'a str,
    port: u16,
    token: &'a str,
    name: &'a str,
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub fn render_pairing_qr_html(host: &str, port: u16, token: &str, name: &str) -> String {
    let payload = PairingPayload {
        host,
        port,
        token,
        name,
    };
    let json = serde_json::to_string(&payload).unwrap_or_default();
    let svg_markup = QrCode::new(json.as_bytes())
        .map(|code| {
            code.render::<svg::Color>()
                .min_dimensions(260, 260)
                .dark_color(svg::Color("#111827"))
                .light_color(svg::Color("#ffffff"))
                .build()
        })
        .unwrap_or_else(|_| "<svg></svg>".to_string());

    let safe_name = escape_html(name);
    let safe_host = escape_html(host);
    let safe_token = escape_html(token);

    format!(
        r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width, initial-scale=1" />
<title>Pair PCBridge — {safe_name}</title>
<style>
  :root {{
    --bg: #141415;
    --card: #19191b;
    --raised: #232325;
    --line: rgba(237, 237, 237, 0.08);
    --text: #ededed;
    --muted: #a1a1a6;
    --subtle: #85858b;
    --green: #4cc38a;
  }}
  * {{ box-sizing: border-box; }}
  body {{
    font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", system-ui, sans-serif;
    background: var(--bg);
    color: var(--text);
    display: grid;
    place-items: center;
    min-height: 100vh;
    margin: 0;
    padding: 24px;
    -webkit-font-smoothing: antialiased;
  }}
  .plate {{
    background: var(--card);
    border: 1px solid var(--line);
    border-radius: 16px;
    padding: 24px;
    width: 100%;
    max-width: 360px;
  }}
  .head {{
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-bottom: 16px;
  }}
  .title {{
    font-size: 16px;
    font-weight: 500;
    margin: 0;
  }}
  .status {{
    display: inline-flex;
    align-items: center;
    gap: 8px;
    font-family: ui-monospace, "Cascadia Mono", Consolas, monospace;
    font-size: 12px;
    color: var(--subtle);
    font-variant-numeric: tabular-nums;
  }}
  .dot {{
    width: 8px;
    height: 8px;
    border-radius: 999px;
    background: var(--green);
  }}
  .sub {{
    color: var(--muted);
    font-size: 13px;
    line-height: 20px;
    margin: 0 0 20px;
  }}
  .qr-frame {{
    background: #ffffff;
    border-radius: 12px;
    padding: 12px;
    display: grid;
    place-items: center;
    margin-bottom: 20px;
  }}
  .qr-frame svg {{
    display: block;
    width: 240px;
    height: 240px;
  }}
  .rows {{
    display: grid;
    gap: 8px;
  }}
  .row {{
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    background: var(--raised);
    border: 1px solid var(--line);
    border-radius: 8px;
    padding: 8px 12px;
  }}
  .row-meta {{
    min-width: 0;
  }}
  .row-label {{
    font-size: 12px;
    color: var(--subtle);
    margin-bottom: 2px;
  }}
  .row-val {{
    font-family: ui-monospace, "Cascadia Mono", Consolas, monospace;
    font-size: 12px;
    color: var(--text);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }}
  button {{
    flex-shrink: 0;
    height: 32px;
    padding: 0 12px;
    border-radius: 6px;
    border: 1px solid var(--line);
    background: var(--card);
    color: var(--text);
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
    transition: background-color 140ms cubic-bezier(0.22, 1, 0.36, 1), transform 140ms cubic-bezier(0.22, 1, 0.36, 1);
  }}
  button:hover {{ background: #2c2c30; }}
  button:active {{ transform: scale(0.98); }}
  button:focus-visible {{ outline: 2px solid var(--text); outline-offset: 2px; }}
</style>
</head>
<body>
  <main class="plate">
    <div class="head">
      <h1 class="title">PCBridge</h1>
      <span class="status"><span class="dot"></span>{safe_name}</span>
    </div>
    <p class="sub">Open PCBridge on your iPhone, open Settings, and scan this code to pair.</p>
    <div class="qr-frame">{svg_markup}</div>
    <div class="rows">
      <div class="row">
        <div class="row-meta">
          <div class="row-label">Endpoint</div>
          <div class="row-val" id="ep">{safe_host}:{port}</div>
        </div>
        <button type="button" onclick="copyText('http://{safe_host}:{port}', this)">Copy</button>
      </div>
      <div class="row">
        <div class="row-meta">
          <div class="row-label">Shortcut token</div>
          <div class="row-val" id="tok">{safe_token}</div>
        </div>
        <button type="button" onclick="copyText('{safe_token}', this)">Copy</button>
      </div>
    </div>
  </main>
  <script>
    function copyText(val, btn) {{
      navigator.clipboard.writeText(val).then(() => {{
        btn.textContent = 'Copied';
        setTimeout(() => {{ btn.textContent = 'Copy'; }}, 1400);
      }});
    }}
  </script>
</body>
</html>"#
    )
}

pub fn open_with_shell(target: &str) {
    let trimmed = target.trim();
    if trimmed.is_empty() {
        return;
    }
    let is_web_url = trimmed.starts_with("http://") || trimmed.starts_with("https://");
    let is_local_path = std::path::Path::new(trimmed).exists();
    if !is_web_url && !is_local_path {
        return;
    }
    let owned = trimmed.to_string();
    std::thread::spawn(move || {
        unsafe {
            // COINIT_APARTMENTTHREADED (0x2) | COINIT_DISABLE_OLE1DDE (0x4)
            let _ = CoInitializeEx(ptr::null(), 0x2 | 0x4);
        }
        let op: Vec<u16> = OsStr::new("open").encode_wide().chain(Some(0)).collect();
        let t: Vec<u16> = OsStr::new(&owned).encode_wide().chain(Some(0)).collect();
        let res = unsafe {
            ShellExecuteW(
                ptr::null_mut(),
                op.as_ptr(),
                t.as_ptr(),
                ptr::null(),
                ptr::null(),
                SW_SHOWNORMAL,
            )
        };
        if (res as isize) <= 32 {
            let _ = std::process::Command::new("explorer.exe")
                .arg(&owned)
                .spawn();
        }
    });
}

pub fn is_autostart_enabled() -> bool {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    hkcu.open_subkey(RUN_REG_PATH)
        .and_then(|k| k.get_value::<String, _>(RUN_VALUE_NAME))
        .is_ok()
}

pub fn set_autostart(enabled: bool) -> Result<()> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (key, _) = hkcu.create_subkey(RUN_REG_PATH)?;
    if enabled {
        let exe = std::env::current_exe()?;
        let val = format!("\"{}\"", exe.display());
        key.set_value(RUN_VALUE_NAME, &val)?;
    } else {
        let _ = key.delete_value(RUN_VALUE_NAME);
    }
    Ok(())
}

pub fn make_tray_icon() -> Result<Icon> {
    let size = 16usize;
    let mut rgba = vec![0u8; size * size * 4];
    for y in 0..size {
        for x in 0..size {
            let dx = x as f32 - 7.5;
            let dy = y as f32 - 7.5;
            let dist = (dx * dx + dy * dy).sqrt();
            let idx = (y * size + x) * 4;
            if dist <= 7.0 {
                // Crisp sky-blue circle with white center dot
                if dist <= 2.6 {
                    rgba[idx..idx + 4].copy_from_slice(&[255, 255, 255, 255]);
                } else {
                    rgba[idx..idx + 4].copy_from_slice(&[56, 189, 248, 255]);
                }
            }
        }
    }
    Ok(Icon::from_rgba(rgba, size as u32, size as u32)?)
}

#[link(name = "ole32")]
extern "system" {
    fn CoInitializeEx(pv_reserved: *const std::ffi::c_void, dw_co_init: u32) -> i32;
}

pub fn focus_existing_miniplayer_window() -> bool {
    let title: Vec<u16> = OsStr::new("PCBridge").encode_wide().chain(Some(0)).collect();
    unsafe {
        let hwnd = FindWindowW(ptr::null(), title.as_ptr());
        if !hwnd.is_null() {
            ShowWindow(hwnd, SW_SHOWNORMAL);
            ShowWindow(hwnd, SW_RESTORE);
            SetForegroundWindow(hwnd);
            return true;
        }
    }
    false
}

pub fn open_or_focus_miniplayer_window(port: u16) {
    if focus_existing_miniplayer_window() {
        return;
    }
    let url = format!("http://127.0.0.1:{port}/");
    let app_arg = format!("--app={url}");
    let candidates = [
        r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
        r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
        r"C:\Program Files\Google\Chrome\Application\chrome.exe",
        r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe",
    ];
    for browser in candidates {
        if std::path::Path::new(browser).exists() {
            if std::process::Command::new(browser)
                .args([&app_arg, "--window-size=380,580"])
                .spawn()
                .is_ok()
            {
                return;
            }
        }
    }
    open_with_shell(&url);
}

pub fn run_tray_loop(state: Arc<AppState>, rt: tokio::runtime::Handle) -> Result<()> {
    // Initialize STA COM for Windows Shell_NotifyIconW / tray-icon
    unsafe {
        let _ = CoInitializeEx(ptr::null(), 0x2);
    }

    let menu = Menu::new();
    let item_open_ui = MenuItem::new("Open PCBridge", true, None);
    let item_pair = MenuItem::new("Pair iPhone (QR)", true, None);
    let initial_auto_open = rt.block_on(state.auto_open_links());
    let item_auto_open = CheckMenuItem::new("Auto-open Links", true, initial_auto_open, None);
    let item_open_dir = MenuItem::new("Open Received Folder", true, None);
    let item_autostart = CheckMenuItem::new("Start with Windows", true, is_autostart_enabled(), None);
    let item_quit = MenuItem::new("Quit PCBridge", true, None);

    menu.append(&item_open_ui)?;
    menu.append(&item_pair)?;
    menu.append(&item_auto_open)?;
    menu.append(&item_open_dir)?;
    menu.append(&item_autostart)?;
    menu.append(&PredefinedMenuItem::separator())?;
    menu.append(&item_quit)?;

    let icon = make_tray_icon().context("make_tray_icon failed")?;
    let mut tray_opt = None;
    for attempt in 0..3 {
        let builder = TrayIconBuilder::new()
            .with_menu(Box::new(menu.clone()))
            .with_tooltip("PCBridge — Running")
            .with_icon(icon.clone());
        match builder.build() {
            Ok(t) => {
                tray_opt = Some(t);
                break;
            }
            Err(_) if attempt < 2 => {
                std::thread::sleep(std::time::Duration::from_millis(400));
            }
            Err(_) => {
                // Non-interactive / headless session: keep HTTP/WS/mDNS/clipboard alive without tray icon.
                break;
            }
        }
    }
    let _tray = tray_opt;
    if _tray.is_none() {
        rt.block_on(std::future::pending::<()>());
        return Ok(());
    }

    let id_open_ui = item_open_ui.id().clone();
    let id_pair = item_pair.id().clone();
    let id_auto_open = item_auto_open.id().clone();
    let id_open_dir = item_open_dir.id().clone();
    let id_autostart = item_autostart.id().clone();
    let id_quit = item_quit.id().clone();
    let menu_rx = MenuEvent::receiver();
    let tray_rx = TrayIconEvent::receiver();

    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);

            while let Ok(tray_ev) = tray_rx.try_recv() {
                if let TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } = tray_ev
                {
                    open_or_focus_miniplayer_window(state.port());
                }
            }

            while let Ok(event) = menu_rx.try_recv() {
                if event.id == id_open_ui {
                    open_or_focus_miniplayer_window(state.port());
                } else if event.id == id_pair {
                    let host = detect_local_ipv4();
                    let name = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "PC".to_string());
                    let html = render_pairing_qr_html(&host, state.port(), state.token(), &name);
                    let path = std::env::temp_dir().join("pcbridge-pair.html");
                    if std::fs::write(&path, html).is_ok() {
                        open_with_shell(&path.to_string_lossy());
                    }
                } else if event.id == id_auto_open {
                    let checked = item_auto_open.is_checked();
                    let st = state.clone();
                    rt.spawn(async move {
                        let _ = st.set_auto_open_links(checked).await;
                    });
                } else if event.id == id_open_dir {
                    let _ = std::fs::create_dir_all(state.received_dir());
                    open_with_shell(&state.received_dir().to_string_lossy());
                } else if event.id == id_autostart {
                    let _ = set_autostart(item_autostart.is_checked());
                } else if event.id == id_quit {
                    PostQuitMessage(0);
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairing_qr_html_contains_svg_and_payload_fields() {
        let html = render_pairing_qr_html("192.168.1.10", 7878, "abc123", "My-PC");
        assert!(html.contains("<svg"));
        assert!(html.contains("192.168.1.10:7878"));
        assert!(html.contains("My-PC"));
    }
}
