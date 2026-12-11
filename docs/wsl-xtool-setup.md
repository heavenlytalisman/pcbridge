# Building & Deploying `ios-app` on Windows via WSL Ubuntu + `xtool`

## 1. Windows Prerequisites (Run in Administrator PowerShell)
1. Allow PCBridge through Windows Firewall on Private Wi-Fi:
   ```powershell
   .\scripts\setup-firewall.ps1
   ```
2. Install `usbipd-win` to pass your iPhone 12 over USB into WSL:
   ```powershell
   winget install dorssel.usbipd-win
   ```

## 2. Install Swift & `xtool` in WSL Ubuntu
Open **Ubuntu (WSL)**:
```bash
# Install Swift 6 toolchain via swiftly
curl -L https://swift-server.github.io/swiftly/swiftly-install.sh | bash
source ~/.local/share/swiftly/env.sh
swiftly install latest

# Install xtool (see https://xtool.sh for latest release)
curl -fsSL https://xtool.sh/install.sh | bash

# Install usbmuxd for USB communication with iPhone
sudo apt update && sudo apt install -y usbmuxd libimobiledevice-utils
sudo service usbmuxd start
```

## 3. One-Time `xtool` Setup (Free Apple ID + Xcode `.xip`)
1. Download an official `Xcode.xip` from [developer.apple.com/download/all/](https://developer.apple.com/download/all/) (free Apple ID login works).
2. In WSL Ubuntu, run:
   ```bash
   xtool setup /mnt/c/Users/<YourUser>/Downloads/Xcode_*.xip
   xtool auth
   ```
   Sign in with your Free Apple ID when prompted.

## 4. Attach Your iPhone 12 & Deploy
1. Plug your iPhone 12 into your PC via USB and tap **Trust** on the iPhone.
2. In Administrator PowerShell on Windows:
   ```powershell
   usbipd list
   # Replace <BUSID> with your Apple Mobile Device USB bus ID
   usbipd bind --busid <BUSID>
   usbipd attach --wsl Ubuntu --busid <BUSID>
   ```
3. In WSL Ubuntu:
   ```bash
   cd /mnt/c/Users/<YourUser>/Documents/Projects/pcbridge/ios-app
   swift test        # Run PCBridgeCore unit tests
   xtool dev         # Build, sign, and install PCBridge onto your iPhone 12
   ```
4. On your iPhone 12: **Settings → General → VPN & Device Management → Trust** your Apple ID certificate.
5. Run `pc-daemon\target\release\pc-daemon.exe` on Windows, right-click the blue tray icon → **Pair iPhone (QR)**, and scan it inside **PCBridge**!

> **Note (Free Apple ID 7-day limit):** Re-run `xtool dev` every 7 days to refresh the signing certificate (or install via SideStore for automatic on-device refresh).
