use crate::mdns::detect_local_ipv4;
use crate::state::AppState;
use anyhow::Result;
use qrcode::render::svg;
use qrcode::QrCode;
use serde::Serialize;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::ptr;
use std::sync::Arc;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIconBuilder};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, PostQuitMessage, TranslateMessage, MSG, SW_SHOWNORMAL,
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
<title>Pair PCBridge — {safe_name}</title>
<style>
  body {{ font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif; background: #0f172a; color: #f8fafc; display: grid; place-items: center; min-height: 100vh; margin: 0; }}
  .card {{ background: #1e293b; padding: 28px 32px; border-radius: 16px; text-align: center; max-width: 380px; box-shadow: 0 20px 50px rgba(0,0,0,0.4); }}
  .qr {{ background: #fff; padding: 14px; border-radius: 12px; display: inline-block; margin: 16px 0; }}
  code {{ display: block; background: #0f172a; padding: 8px 10px; border-radius: 8px; font-size: 12px; word-break: break-all; color: #38bdf8; margin-top: 8px; }}
  p {{ color: #94a3b8; font-size: 14px; margin: 6px 0; }}
</style>
</head>
<body>
  <div class="card">
    <h2 style="margin:0 0 6px;">Pair iPhone with {safe_name}</h2>
    <p>Open PCBridge on your iPhone → Settings → Scan QR</p>
    <div class="qr">{svg_markup}</div>
    <p><strong>Endpoint:</strong> {safe_host}:{port}</p>
    <p><strong>Token (for Apple Shortcut):</strong></p>
    <code>{safe_token}</code>
  </div>
</body>
</html>"#
    )
}

fn open_with_shell(target: &str) {
    let op: Vec<u16> = OsStr::new("open").encode_wide().chain(Some(0)).collect();
    let t: Vec<u16> = OsStr::new(target).encode_wide().chain(Some(0)).collect();
    unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            op.as_ptr(),
            t.as_ptr(),
            ptr::null(),
            ptr::null(),
            SW_SHOWNORMAL,
        );
    }
}

fn is_autostart_enabled() -> bool {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    hkcu.open_subkey(RUN_REG_PATH)
        .and_then(|k| k.get_value::<String, _>(RUN_VALUE_NAME))
        .is_ok()
}

fn set_autostart(enabled: bool) -> Result<()> {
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

fn make_tray_icon() -> Result<Icon> {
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

pub fn run_tray_loop(state: Arc<AppState>, rt: tokio::runtime::Handle) -> Result<()> {
    let menu = Menu::new();
    let item_pair = MenuItem::new("Pair iPhone (QR)", true, None);
    let initial_auto_open = rt.block_on(state.auto_open_links());
    let item_auto_open = CheckMenuItem::new("Auto-open Links", true, initial_auto_open, None);
    let item_open_dir = MenuItem::new("Open Received Folder", true, None);
    let item_autostart = CheckMenuItem::new("Start with Windows", true, is_autostart_enabled(), None);
    let item_quit = MenuItem::new("Quit PCBridge", true, None);

    menu.append(&item_pair)?;
    menu.append(&item_auto_open)?;
    menu.append(&item_open_dir)?;
    menu.append(&item_autostart)?;
    menu.append(&PredefinedMenuItem::separator())?;
    menu.append(&item_quit)?;

    let _tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip("PCBridge — Running")
        .with_icon(make_tray_icon()?)
        .build()?;

    let id_pair = item_pair.id().clone();
    let id_auto_open = item_auto_open.id().clone();
    let id_open_dir = item_open_dir.id().clone();
    let id_autostart = item_autostart.id().clone();
    let id_quit = item_quit.id().clone();
    let menu_rx = MenuEvent::receiver();

    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);

            while let Ok(event) = menu_rx.try_recv() {
                if event.id == id_pair {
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
