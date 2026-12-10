# Companion Apple Shortcut ("Send to PC")

Because Free Apple IDs block iOS App Groups (and cap you at 3 App IDs/week), use this 5-step Apple Shortcut to send links, text, photos, or documents straight from the iOS Share Sheet to your Windows PC.

## Prerequisites
1. Open **PCBridge** on your iPhone → **Settings (⚙)**.
2. Copy your **Base URL** (e.g., `http://192.168.1.10:7878` or your Tailscale IP) and your **Bearer Token**.

## Build the Shortcut (1 minute)
1. Open the **Shortcuts** app on your iPhone → tap **+** → name it **Send to PC**.
2. Tap the **ⓘ** (info) button → enable **Show in Share Sheet** → keep **Receive Any input from Share Sheet**.
3. Add **If** `Shortcut Input` → `Type` → `is` → **URL** (or **Text**):
   - Add **Get Contents of URL**:
     - URL: `<Base URL>/api/items`
     - Method: **POST**
     - Headers:
       - `Authorization`: `Bearer <your-token>`
       - `Content-Type`: `application/json`
     - Request Body: **JSON**
       - `content`: `Shortcut Input` (Text)
       - `open`: `false` (or `true` if you want shared links to open automatically on PC)
4. Under **Otherwise** (for WhatsApp PDFs, Photos & Documents):
   - Add **Get Contents of URL**:
     - URL: `<Base URL>/api/files`
     - Method: **POST**
     - Headers:
       - `Authorization`: `Bearer <your-token>`
       - `X-Filename`: `Shortcut Input` (tap variable → **Name**) followed by `.` followed by `Shortcut Input` (tap variable → **File Extension**)
     - Request Body: **File** → `Shortcut Input`
5. Tap **Done**. Now **Send to PC** appears in WhatsApp, Safari, Photos, Files, and every iOS Share Sheet.
