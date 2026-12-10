#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use anyhow::Result;
use pc_daemon::clipboard::{spawn_clipboard_listener, WinClipboardSink};
use pc_daemon::config::{default_config_path, load_or_create};
use pc_daemon::mdns::register_service;
use pc_daemon::server::{build_router, MAX_UPLOAD_BYTES};
use pc_daemon::state::AppState;
use pc_daemon::tray::run_tray_loop;
use std::net::SocketAddr;

fn main() -> Result<()> {
    let config_path = default_config_path();
    let cfg = load_or_create(&config_path)?;
    std::fs::create_dir_all(&cfg.received_dir)?;

    let port = cfg.port;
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

    spawn_clipboard_listener(state.clone(), handle.clone());
    run_tray_loop(state, handle)?;
    Ok(())
}
