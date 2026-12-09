# PCBridge — Design Document

## 1. Intent & Why
A personal, always-ready, zero-delay bridge between the user's **iPhone 12** and **Windows PC**. Whenever the PC is turned on, the bridge is already running quietly in the background so sharing links, images, documents, and copy-pasted text between phone and PC feels instantaneous and frictionless.

## 2. Goals, Non-Goals & Anti-Goals
**Goals**
- **Instant, always-on connection:** Rust PC daemon auto-starts with Windows, advertises itself on the local network via mDNS/Bonjour, and keeps a live WebSocket open with the iPhone app.
- **Two-way sharing:**
  - **Text / Clipboard:** Copy on PC → appears instantly on iPhone (1-tap copy). Send/paste on iPhone → lands straight in the Windows clipboard immediately.
  - **Links:** Send a URL from iPhone → copies to Windows clipboard immediately, with a **"Send & Open"** action on iPhone (plus an optional **"Auto-open links"** toggle in the Windows tray) to open directly in the default Windows browser.
  - **Images & Documents:**
    - **iPhone → PC:** Send a photo/screenshot (converted from HEIC to JPEG on iOS) or any document (PDF, DOCX, ZIP, etc. via the iOS Files picker or Share Sheet Shortcut). Saved to `Downloads\PCBridge\` with sanitized filenames. Images are also copied to the Windows clipboard (`CF_DIB`), and documents are placed on the Windows clipboard as a file drop (`CF_HDROP`) so `Ctrl+V` works immediately.
    - **PC → iPhone:** Copy a screenshot (`Win+Shift+S`) or copy any image/document in Windows File Explorer (`Ctrl+C`) → appears immediately in the iPhone feed with 1-tap Copy / Save to Photos (for images) or Preview / Save to Files (for documents).
- **Share Sheet integration:** 1-tap sharing from Safari, Photos, or any iOS app via a companion **Apple Shortcut** (cleanest fit for a Free Apple ID).
- **Simple, clean UI:** Single-screen live feed on iPhone; lightweight system tray icon on Windows.

**Non-Goals**
- Multi-user accounts, cloud sync, or public internet hosting.
- Full file manager, remote desktop, or notification mirroring.
- Permanent chat history or database storage (in-memory recent feed of the last 50 items is enough).

**Anti-Goals**
- Manual IP-address typing on home Wi-Fi.
- Heavy background RAM/CPU usage on Windows.
- Slow polling or noticeable lag when sending text or links.
- Unauthenticated access from other devices on the same Wi-Fi.

## 3. Constraints
- **PC:** Windows (`cargo` already installed at `%USERPROFILE%\.cargo\bin`).
- **Phone:** Apple iPhone 12 (iOS).
- **iOS Build Toolchain:** Built from Windows via **WSL Ubuntu + `xtool`** (`xtool-org/xtool`), which requires installing Swift, `xtool`, `usbmuxd`/`usbipd` USB passthrough, and extracting the iOS SDK from an official Xcode `.xip` archive.
- **Free Apple ID Signing:**
  - Apps expire every **7 days** unless refreshed (via `xtool` or SideStore/AltStore).
  - Apple does not allow App Groups on free accounts, and caps free accounts at 3 active App IDs/week. Therefore, the iOS Share Sheet uses an **Apple Shortcut** instead of a second Share Extension target (uses only **1 App ID** and avoids App Group walls).
- **iOS Background Limits:** iOS suspends background WebSockets when the app is locked/backgrounded; the main app reconnects automatically on foreground, while outgoing shares from other apps work anytime via the Apple Shortcut (direct HTTP POST).
- **Git & GitHub:** Private repository under `heavenlytalisman` (`heavenlytalisman/pcbridge`), with every change committed and pushed.

## 4. Approaches Considered
1. **Approach A — Rust PC daemon + Native SwiftUI iOS app via `xtool` *(Selected)***
2. **Approach B — Rust PC daemon + Embedded Web App (PWA) & Apple Shortcut**
3. **Approach C — Rust PC daemon + Web UI first, then `xtool` SwiftUI app**

## 5. Architecture & Key Decisions
- **App / Repo Name:** `pcbridge` (`heavenlytalisman/pcbridge`).
- **Discovery:** `_pcbridge._tcp.local.` mDNS/Bonjour + optional Manual Host / Tailscale IP override.
- **Auth:** 256-bit random Bearer token stored in `%APPDATA%\PCBridge\config.json` and iOS Keychain, paired via QR code. `shortcut: plain HTTP+WS on LAN/Tailscale, upgrade to self-signed TLS + pinned cert if used on untrusted public Wi-Fi`.
- **PC Daemon (`pc-daemon/`):** `axum` + `tokio` HTTP/WS server on port `7878` (`GET /health`, `GET /ws`, `GET /api/items`, `POST /api/items`, `POST /api/files` up to 100 MB streaming, `GET /api/files/:id`), Win32 `AddClipboardFormatListener` (`CF_UNICODETEXT`, `CF_DIB`, `CF_HDROP`), `tray-icon` system tray, `HKCU\...\Run` auto-start, release build with `#![windows_subsystem = "windows"]`.
- **iOS App (`ios-app/`):** SwiftUI single-screen app built via `xtool` with Paste / Photo (HEIC→JPEG) / File (`fileImporter`) buttons, live WebSocket feed, Quick Look / Save to Photos / Copy, QR scanner, and Settings (Manual Host + Copy Shortcut Config).
