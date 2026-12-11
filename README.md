# PCBridge

<p align="center">
  <strong>Personal, zero-delay bridge between Windows and iPhone</strong><br />
  Built with Rust (<code>axum</code> + <code>egui</code>) &amp; SwiftUI · Direct LAN / Tailscale sync with no cloud
</p>

<p align="center">
  <img alt="License: MIT" src="https://img.shields.io/badge/License-MIT-171513.svg" />
  <img alt="Desktop" src="https://img.shields.io/badge/Windows-Rust%20%2B%20egui-171513.svg" />
  <img alt="Mobile" src="https://img.shields.io/badge/iOS-SwiftUI%2017%2B-171513.svg" />
</p>

---

## Overview

PCBridge is a lightweight native utility that connects your Windows PC and iPhone over your local Wi-Fi (or Tailscale) whenever your PC is on. It shares links, plain text, images, and documents in both directions with sub-second latency, zero third-party cloud relays, and a quiet Graphite interface on both devices.

## Why PCBridge

Most Windows-to-iPhone tools force a tradeoff between clunky setup, cloud relays, or manual file-picking every time you want to move a single link or PDF. PCBridge is built for one personal pair of devices that stay quietly connected all day.

| | PCBridge | LocalSend / PairDrop | Windows Phone Link | Self-chat (WhatsApp / Telegram) |
|---|---|---|---|---|
| **Always ready (no pairing/accept prompts)** | Yes — auto-connects when PC is on | No — open both apps & accept each transfer | Bluetooth drops, iOS limits file/clipboard | Needs internet + app open on both ends |
| **Direct clipboard paste (`Ctrl+V`)** | Yes — text, images (`CF_DIB`), & files (`CF_HDROP`) | No — saves to folder only | No on iOS | No — manual download & copy |
| **Share from any iOS app (e.g., WhatsApp PDF)** | Yes — 1-tap Share Extension | Extra steps or foreground app | Not supported | Re-uploads to cloud servers |
| **Works when PC is asleep / offline** | Yes — queues drafts & auto-sends on wake | Fails immediately | Fails immediately | Cloud-dependent |
| **Privacy & footprint** | 100% local LAN/Tailscale, native Rust + SwiftUI | Local LAN, heavier UI | Microsoft account + cloud | Third-party servers + compression |

### Built for everyday convenience

- **Hit `Ctrl+V`, not File Explorer:** Send a screenshot, photo, link, or PDF from your iPhone and it lands directly in your Windows clipboard (`CF_DIB` for images, `CF_HDROP` for documents) while also saving a copy to `Downloads\PCBridge\`.
- **Zero-step iOS Share Sheet:** Tap Share on a PDF in WhatsApp, a link in Safari, or a photo in Photos → tap **PCBridge** → done. No saving to Files first and no switching apps.
- **Draft now, deliver when PC wakes:** Queue links, notes, photos, or files on your iPhone while away from your desk; the moment your PC turns on, PCBridge reconnects and flushes the queue in order.
- **Stays out of your way:** The Windows app opens as a compact `390×268` miniplayer and lives quietly in the system tray — no browser tabs, no Electron RAM bloat, no duplicate windows, and no accounts to sign into.
- **Home Wi-Fi or anywhere:** Discovers your PC automatically over Bonjour/mDNS on local Wi-Fi, or works away from home over Tailscale with a single host entry.

## Features

- **Native Rust Windows miniplayer**: GPU-rendered `egui` window (`390×268` compact by default, expands on demand) using Windows system fonts (`Segoe UI Variable` / `Cascadia Mono`)
- **System tray & single instance**: close (`X`) hides to the tray, left-click restores and focuses the existing window, and **Quit PCBridge** shuts down cleanly via dedicated tray event handlers
- **Native SwiftUI iOS app + Share Extension**: full-screen iOS 17+ app (`PCBridge`) with an embedded `PCBridgeShare` extension so you can share PDFs, photos, links, and text straight from WhatsApp, Safari, Photos, or Files without saving first
- **Two-way clipboard & file transfer**:
  - Send text, links (with optional **Open link** / **Auto-open Links**), photos (HEIC converted to JPEG on iOS), and documents up to 100 MB
  - Incoming images copy straight to the Windows clipboard (`CF_DIB`); incoming documents copy as a file drop (`CF_HDROP`) and save to `Downloads\PCBridge\`
  - Opt-in **Auto-sync PC Clipboard** (off by default) plus an on-demand **Paste** button
- **Offline queue & persistent drafts**: queue notes, links, clipboard items, photos, and files on iPhone while your PC is offline — they flush automatically in order once the PC reconnects; PC items persist across restarts in `feed.json`
- **Organized history**: collapsed **Recent** bar by default (with random ambient ASCII art scenes under it on iOS), category tabs (**All / Text / Links / Images / Docs**), **Last 24 hours** + per-date grouping, swipe-left delete on iOS / hover & right-click delete on PC, and a synced **Auto-clear recent** setting (`Never`, `24h`, `3d`, `7d`, `30d`)
- **Zero-config discovery**: broadcasts `_pcbridge._tcp.local.` via mDNS/Bonjour on home Wi-Fi, with a **Manual host** override in iOS Settings for Tailscale

## Install

### Windows PC

Run the compiled Inno Setup installer:

```powershell
.\dist\PCBridge-Setup.exe
```

The installer stops any previous instance, installs to `C:\Program Files\PCBridge\PCBridge.exe`, adds the Windows Firewall rule for Private Wi-Fi (`TCP 7878`), registers Start Menu / Desktop shortcuts, and optionally enables **Start with Windows**.

### iPhone (Sideloadly — Free Apple ID)

1. Drag `PCBridge.ipa` into **Sideloadly** and sign with your Apple ID *(uses 2 of your 3 weekly Free Apple ID App IDs: `PCBridge` + `PCBridgeShare`)*.
2. On your iPhone, go to **Settings → General → VPN & Device Management** and trust your developer profile.
3. Open **PCBridge** on Windows → **Settings** (shows the QR code) → scan it in **PCBridge** on iPhone.
4. *(One-time Share Sheet setup)* In iOS **PCBridge → Settings**, tap **Copy config for Share Sheet**, then share any item from WhatsApp → tap **PCBridge** → **Paste config from PCBridge** → **Save and send**.

*(If you prefer using an Apple Shortcut instead of the Share Extension, see [docs/apple-shortcut.md](docs/apple-shortcut.md).)*

### Build from source

**Windows PC daemon + installer:**

```powershell
# Run tests and build release binary
cargo test --manifest-path pc-daemon/Cargo.toml
cargo build --release --manifest-path pc-daemon/Cargo.toml

# Build Windows installer (requires Inno Setup 6)
iscc installer\pcbridge.iss
```

**iOS `.ipa`:**

- **GitHub Actions (recommended):** Pushing to `ios-app/**` triggers [.github/workflows/build-ipa.yml](.github/workflows/build-ipa.yml) on `macos-15`, runs `swift test`, compiles `PCBridge` + `PCBridgeShare.appex` with XcodeGen + `xcodebuild`, and uploads `PCBridge.ipa` as a workflow artifact.
- **Local WSL Ubuntu + `xtool`:** See [docs/wsl-xtool-setup.md](docs/wsl-xtool-setup.md).

## Requirements

- **Windows PC:** Windows 10/11 (x64); Rust toolchain + Inno Setup 6 if building from source
- **iPhone:** iOS 17+ on the same Wi-Fi network (or connected via Tailscale)

## How it works

1. On startup, `PCBridge.exe` acquires `Local\PCBridgeSingleInstance` (focusing the existing window if already running)
2. Loads `%APPDATA%\PCBridge\config.json` (generating a 256-bit Bearer token on first run) and restores `%APPDATA%\PCBridge\feed.json`
3. Starts the local `axum` HTTP + WebSocket server on port `7878`, registers `_pcbridge._tcp.local.` via mDNS, starts the Win32 `AddClipboardFormatListener`, and launches the native `egui` miniplayer + tray icon
4. **Close (`X`)** → hides to tray | **Tray left-click** → restores window | **Quit PCBridge** → exits immediately

## Data & security

- Configuration and feed history stay local in `%APPDATA%\PCBridge\` (`config.json`, `feed.json`); received files save to `Downloads\PCBridge\`; iOS tokens are stored in iOS Keychain (both main app and Share Extension)
- Every `/api/*` and `/ws` endpoint requires `Authorization: Bearer <token>` (constant-time comparison) with per-IP rate limiting (20 failed attempts / 60s → `429`) and strict HTTP security headers (`nosniff`, `DENY`, `no-referrer`, `no-store`)
- Uploaded filenames are sanitized against path traversal and Windows reserved device names, streamed to disk with RAII temp cleanup, and capped at 100 MB
- No analytics, accounts, or external servers — all traffic stays on your LAN or private Tailscale network

## Platform support

| Platform | Status |
|---|---|
| Windows 10/11 (x64) | Supported (`PCBridge-Setup.exe`, native Rust + `egui`) |
| iOS 17+ (iPhone) | Supported (`PCBridge.ipa` via Sideloadly or `xtool`) |
| macOS / Linux / Android | Not targeted |

## Development

```powershell
# Rust unit + integration tests (27 tests)
cargo test --manifest-path pc-daemon/Cargo.toml

# Download latest CI-built iOS IPA
gh run download --name PCBridge-ipa
```

## License

MIT. UI polish follows the [unslop](https://heydamir.design/unslop) design method by Damir Sokolovsky (`@heydamir`, CC BY 4.0); iOS ambient ASCII scenes are inspired by the MIT-licensed [ascii-magic.com/ascii](https://www.ascii-magic.com/ascii) library.
