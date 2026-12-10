#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use anyhow::Result;
use pc_daemon::clipboard::{spawn_clipboard_listener, WinClipboardSink};
use pc_daemon::config::{default_config_path, load_or_create};
use pc_daemon::mdns::register_service;
use pc_daemon::native_ui::run_native_miniplayer;
use pc_daemon::server::{build_router, MAX_UPLOAD_BYTES};
use pc_daemon::state::AppState;
use pc_daemon::tray::focus_existing_miniplayer_window;
use std::ffi::OsStr;
use std::net::SocketAddr;
use std::os::windows::ffi::OsStrExt;
use std::ptr;
use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
use windows_sys::Win32::System::Threading::CreateMutexW;

fn main() -> Result<()> {
    let config_path = default_config_path();
    let cfg = load_or_create(&config_path)?;
    let port = cfg.port;

    // Enforce single running instance; if already running, restore/focus the native window and exit.
    let mutex_name: Vec<u16> = OsStr::new("Local\\PCBridgeSingleInstance")
        .encode_wide()
        .chain(Some(0))
        .collect();
    let _instance_mutex = unsafe { CreateMutexW(ptr::null(), 0, mutex_name.as_ptr()) };
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        focus_existing_miniplayer_window();
        return Ok(());
    }

    std::fs::create_dir_all(&cfg.received_dir)?;
    let state = AppState::new(cfg, config_path);

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;

    let handle = rt.handle().clone();
    let sink = WinClipboardSink::new(state.clone());
    let router = build_router(state.clone(), sink, MAX_UPLOAD_BYTES);

    let server_addr = SocketAddr::from(([0, 0, 0, 0], port));
    rt.spawn(async move {
        // shortcut: plain HTTP+WS on LAN/Tailscale, upgrade to self-signed TLS + pinned cert if used on untrusted public Wi-Fi
        if let Ok(listener) = tokio::net::TcpListener::bind(server_addr).await {
            let _ = axum::serve(
                listener,
                router.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .await;
        }
    });

    let pc_name = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "PCBridge".to_string());
    let _mdns = register_service(port, &pc_name).ok();

    // Background retention cleanup every 5 minutes
    let prune_state = state.clone();
    rt.spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(300));
        loop {
            interval.tick().await;
            let _ = prune_state.prune_expired().await;
        }
    });

    spawn_clipboard_listener(state.clone(), handle.clone());
    run_native_miniplayer(state, handle)?;
    Ok(())
}
