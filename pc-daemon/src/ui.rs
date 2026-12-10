use qrcode::render::svg;
use qrcode::QrCode;
use serde::Serialize;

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

pub fn render_qr_svg(host: &str, port: u16, token: &str, name: &str) -> String {
    let payload = PairingPayload {
        host,
        port,
        token,
        name,
    };
    let json = serde_json::to_string(&payload).unwrap_or_default();
    QrCode::new(json.as_bytes())
        .map(|code| {
            code.render::<svg::Color>()
                .min_dimensions(200, 200)
                .dark_color(svg::Color("#141415"))
                .light_color(svg::Color("#ffffff"))
                .build()
        })
        .unwrap_or_else(|_| "<svg></svg>".to_string())
}

pub fn render_miniplayer_html(host: &str, port: u16, token: &str, name: &str) -> String {
    let qr_svg = render_qr_svg(host, port, token, name);
    let safe_name = escape_html(name);
    let safe_host = escape_html(host);
    let js_token = serde_json::to_string(token).unwrap_or_else(|_| "\"\"".to_string());
    let js_endpoint =
        serde_json::to_string(&format!("http://{host}:{port}")).unwrap_or_else(|_| "\"\"".to_string());

    format!(
        r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width, initial-scale=1" />
<title>PCBridge</title>
<style>
  :root {{
    --bg: #141415;
    --card: #19191b;
    --raised: #232325;
    --hover: #2a2a2e;
    --line: rgba(237, 237, 237, 0.08);
    --line-strong: rgba(237, 237, 237, 0.16);
    --text: #ededed;
    --sec: #a1a1a6;
    --muted: #85858b;
    --green: #4cc38a;
    --amber: #d99b3c;
    --ease: cubic-bezier(0.22, 1, 0.36, 1);
  }}
  * {{ box-sizing: border-box; }}
  html, body {{
    height: 100%;
    margin: 0;
    background: var(--bg);
    color: var(--text);
    font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", system-ui, sans-serif;
    -webkit-font-smoothing: antialiased;
    overflow: hidden;
  }}
  .shell {{
    height: 100%;
    max-width: 420px;
    margin: 0 auto;
    display: flex;
    flex-direction: column;
    padding: 12px 16px 16px;
    gap: 12px;
  }}
  .shell.drag-over::after {{
    content: "Drop file or image to send to iPhone";
    position: fixed;
    inset: 12px;
    background: rgba(20, 20, 21, 0.92);
    border: 1px dashed var(--line-strong);
    border-radius: 16px;
    display: grid;
    place-items: center;
    font-size: 14px;
    font-weight: 500;
    color: var(--text);
    z-index: 30;
    pointer-events: none;
  }}
  /* Header */
  .head {{
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    min-height: 40px;
  }}
  .brand {{
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }}
  .title {{
    font-size: 16px;
    font-weight: 500;
    line-height: 20px;
    margin: 0;
  }}
  .readout {{
    display: inline-flex;
    align-items: center;
    gap: 8px;
    font-family: ui-monospace, "Cascadia Mono", Consolas, monospace;
    font-size: 12px;
    line-height: 16px;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }}
  .dot {{
    width: 8px;
    height: 8px;
    border-radius: 999px;
    background: var(--amber);
    flex-shrink: 0;
    transition: background-color 180ms var(--ease);
  }}
  .dot.live {{ background: var(--green); }}
  .icon-btn {{
    height: 32px;
    padding: 0 10px;
    border-radius: 8px;
    border: 1px solid var(--line);
    background: var(--card);
    color: var(--sec);
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
    transition: background-color 140ms var(--ease), color 140ms var(--ease), transform 140ms var(--ease);
  }}
  .icon-btn:hover {{ background: var(--raised); color: var(--text); }}
  .icon-btn:active {{ transform: scale(0.98); }}
  .icon-btn.active {{ background: var(--raised); color: var(--text); border-color: var(--line-strong); }}
  .icon-btn:focus-visible, .btn:focus-visible, input:focus-visible {{
    outline: 2px solid var(--text);
    outline-offset: 2px;
  }}

  /* Inline QR Drawer */
  .qr-panel {{
    display: none;
    background: var(--card);
    border: 1px solid var(--line);
    border-radius: 16px;
    padding: 16px;
    gap: 12px;
  }}
  .qr-panel.open {{ display: grid; }}
  .qr-top {{
    display: flex;
    gap: 16px;
    align-items: center;
  }}
  .qr-box {{
    background: #ffffff;
    border-radius: 10px;
    padding: 8px;
    flex-shrink: 0;
  }}
  .qr-box svg {{ display: block; width: 112px; height: 112px; }}
  .qr-info {{
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }}
  .qr-info p {{
    margin: 0;
    font-size: 12px;
    line-height: 18px;
    color: var(--sec);
  }}
  .qr-ep {{
    font-family: ui-monospace, "Cascadia Mono", Consolas, monospace;
    font-size: 12px;
    color: var(--text);
    font-variant-numeric: tabular-nums;
  }}
  .qr-actions {{
    display: flex;
    gap: 8px;
  }}

  /* Compose Dock */
  .dock {{
    background: var(--card);
    border: 1px solid var(--line);
    border-radius: 14px;
    padding: 10px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }}
  .dock-row {{
    display: flex;
    gap: 8px;
  }}
  input[type="text"] {{
    flex: 1;
    min-width: 0;
    height: 36px;
    padding: 0 12px;
    border-radius: 8px;
    border: 1px solid var(--line);
    background: var(--raised);
    color: var(--text);
    font-size: 13px;
    font-family: inherit;
  }}
  input[type="text"]::placeholder {{ color: var(--muted); }}
  .btn {{
    height: 36px;
    padding: 0 12px;
    border-radius: 8px;
    border: 1px solid var(--line);
    background: var(--raised);
    color: var(--text);
    font-size: 13px;
    font-weight: 500;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    cursor: pointer;
    white-space: nowrap;
    transition: background-color 140ms var(--ease), transform 140ms var(--ease);
  }}
  .btn:hover {{ background: var(--hover); }}
  .btn:active {{ transform: scale(0.98); }}
  .btn-primary {{
    background: var(--text);
    color: var(--bg);
    border-color: transparent;
  }}
  .btn-primary:hover {{ background: #dcdce0; }}
  .btn-sm {{
    height: 28px;
    padding: 0 10px;
    border-radius: 6px;
    font-size: 12px;
  }}
  .dock-hint {{
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 12px;
    color: var(--muted);
    padding: 0 2px;
  }}
  .keycap {{
    font-family: ui-monospace, "Cascadia Mono", Consolas, monospace;
    font-size: 11px;
    line-height: 14px;
    color: var(--sec);
    background: var(--raised);
    border: 1px solid var(--line);
    border-radius: 4px;
    padding: 2px 6px;
  }}

  /* Feed */
  .feed-head {{
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 0 4px;
    font-size: 12px;
    font-weight: 500;
    color: var(--sec);
  }}
  .count {{
    font-family: ui-monospace, "Cascadia Mono", Consolas, monospace;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }}
  .tabs {{
    display: flex;
    gap: 4px;
    background: var(--card);
    border: 1px solid var(--line);
    border-radius: 10px;
    padding: 4px;
  }}
  .tab {{
    flex: 1;
    height: 28px;
    padding: 0 6px;
    border-radius: 6px;
    border: 1px solid transparent;
    background: transparent;
    color: var(--muted);
    font-size: 12px;
    font-weight: 500;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 4px;
    cursor: pointer;
    transition: background-color 140ms var(--ease), color 140ms var(--ease), border-color 140ms var(--ease);
  }}
  .tab:hover {{ color: var(--sec); }}
  .tab.active {{
    background: var(--raised);
    border-color: var(--line);
    color: var(--text);
  }}
  .tab-n {{
    font-family: ui-monospace, "Cascadia Mono", Consolas, monospace;
    font-size: 11px;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }}
  .feed {{
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    background: var(--card);
    border: 1px solid var(--line);
    border-radius: 14px;
  }}
  .feed::-webkit-scrollbar {{ width: 6px; }}
  .feed::-webkit-scrollbar-thumb {{ background: var(--raised); border-radius: 3px; }}
  .empty {{
    padding: 24px 20px;
    font-size: 13px;
    line-height: 20px;
    color: var(--muted);
  }}
  .row {{
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 12px 14px;
    border-bottom: 1px solid var(--line);
    transition: background-color 120ms var(--ease);
  }}
  .row:last-child {{ border-bottom: none; }}
  .row:hover {{ background: rgba(255, 255, 255, 0.02); }}
  .row-ico {{
    width: 24px;
    height: 24px;
    display: grid;
    place-items: center;
    color: var(--muted);
    flex-shrink: 0;
  }}
  .row-body {{
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }}
  .row-text {{
    font-size: 13px;
    line-height: 18px;
    color: var(--text);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }}
  .row-meta {{
    display: flex;
    align-items: center;
    gap: 8px;
    font-family: ui-monospace, "Cascadia Mono", Consolas, monospace;
    font-size: 11px;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }}
  .toast {{
    position: fixed;
    left: 50%;
    bottom: 20px;
    transform: translate(-50%, 8px);
    opacity: 0;
    pointer-events: none;
    background: var(--raised);
    border: 1px solid var(--line-strong);
    border-radius: 8px;
    padding: 8px 14px;
    font-size: 12px;
    font-weight: 500;
    color: var(--text);
    transition: opacity 160ms var(--ease), transform 160ms var(--ease);
    z-index: 40;
  }}
  .toast.show {{
    opacity: 1;
    transform: translate(-50%, 0);
  }}
</style>
</head>
<body>
<div class="shell" id="shell">
  <header class="head">
    <div class="brand">
      <h1 class="title">PCBridge</h1>
      <span class="readout"><span class="dot" id="dot"></span>{safe_name} · {port}</span>
    </div>
    <button type="button" class="icon-btn" id="qrBtn" aria-expanded="false">
      <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><rect width="5" height="5" x="3" y="3" rx="1"/><rect width="5" height="5" x="16" y="3" rx="1"/><rect width="5" height="5" x="3" y="16" rx="1"/><path d="M21 16h-3a2 2 0 0 0-2 2v3"/><path d="M21 21v.01"/><path d="M12 7v3a2 2 0 0 1-2 2H7"/><path d="M3 12h.01"/><path d="M12 3h.01"/><path d="M12 16v.01"/><path d="M16 12h1"/><path d="M21 12v.01"/><path d="M12 21v-1"/></svg>
      Pair
    </button>
  </header>

  <section class="qr-panel" id="qrPanel">
    <div class="qr-top">
      <div class="qr-box">{qr_svg}</div>
      <div class="qr-info">
        <p>Scan in PCBridge on iPhone to pair</p>
        <div class="qr-ep">{safe_host}:{port}</div>
        <div class="qr-actions">
          <button type="button" class="btn btn-sm" id="copyEpBtn">Copy URL</button>
          <button type="button" class="btn btn-sm" id="copyTokBtn">Copy token</button>
        </div>
      </div>
    </div>
  </section>

  <section class="dock">
    <form class="dock-row" id="sendForm">
      <input type="text" id="textInput" placeholder="Send text or link" autocomplete="off" />
      <button type="submit" class="btn btn-primary">Send</button>
    </form>
    <div class="dock-hint">
      <span>Drop file or press <span class="keycap">Ctrl+V</span></span>
      <button type="button" class="btn btn-sm" id="pickBtn">File</button>
      <input type="file" id="fileInput" hidden />
    </div>
  </section>

  <div class="feed-head">
    <span>Recent</span>
    <span class="count" id="count">0</span>
  </div>

  <div class="tabs" id="tabs" role="tablist" aria-label="Filter recent items">
    <button type="button" class="tab active" data-cat="all" role="tab" aria-selected="true">All</button>
    <button type="button" class="tab" data-cat="text" role="tab" aria-selected="false">Text</button>
    <button type="button" class="tab" data-cat="link" role="tab" aria-selected="false">Links</button>
    <button type="button" class="tab" data-cat="image" role="tab" aria-selected="false">Images</button>
    <button type="button" class="tab" data-cat="file" role="tab" aria-selected="false">Docs</button>
  </div>

  <main class="feed" id="feed">
    <div class="empty">Copy anything on your PC or send from your iPhone to see it here.</div>
  </main>
</div>

<div class="toast" id="toast"></div>

<script>
const TOKEN = {js_token};
const LAN_ENDPOINT = {js_endpoint};
const AUTH = {{ "Authorization": "Bearer " + TOKEN }};
let items = [];
let activeCat = "all";

const shell = document.getElementById("shell");
const dot = document.getElementById("dot");
const feedEl = document.getElementById("feed");
const countEl = document.getElementById("count");
const tabsEl = document.getElementById("tabs");
const toastEl = document.getElementById("toast");
const qrBtn = document.getElementById("qrBtn");
const qrPanel = document.getElementById("qrPanel");
const textInput = document.getElementById("textInput");
const fileInput = document.getElementById("fileInput");

let toastTimer;
function showToast(msg) {{
  toastEl.textContent = msg;
  toastEl.classList.add("show");
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => toastEl.classList.remove("show"), 1600);
}}

qrBtn.addEventListener("click", () => {{
  const open = qrPanel.classList.toggle("open");
  qrBtn.classList.toggle("active", open);
  qrBtn.setAttribute("aria-expanded", String(open));
}});

document.getElementById("copyEpBtn").addEventListener("click", () => {{
  navigator.clipboard.writeText(LAN_ENDPOINT).then(() => showToast("Endpoint copied"));
}});
document.getElementById("copyTokBtn").addEventListener("click", () => {{
  navigator.clipboard.writeText(TOKEN).then(() => showToast("Token copied"));
}});

function iconSvg(kind) {{
  if (kind === "link") return '<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="M10 13a5 5 0 0 0 7.54.54l3-3a5 5 0 0 0-7.07-7.07l-1.72 1.71"/><path d="M14 11a5 5 0 0 0-7.54-.54l-3 3a5 5 0 0 0 7.07 7.07l1.71-1.71"/></svg>';
  if (kind === "image") return '<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><rect width="18" height="18" x="3" y="3" rx="2"/><circle cx="9" cy="9" r="2"/><path d="m21 15-3.086-3.086a2 2 0 0 0-2.828 0L6 21"/></svg>';
  if (kind === "file") return '<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M14 2v4a2 2 0 0 0 2 2h4"/></svg>';
  return '<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="M17 6H3"/><path d="M21 12H3"/><path d="M15 18H3"/></svg>';
}}

function formatBytes(b) {{
  if (b == null) return "";
  if (b < 1024) return b + " B";
  if (b < 1048576) return (b / 1024).toFixed(1) + " KB";
  return (b / 1048576).toFixed(1) + " MB";
}}

function formatTime(ms) {{
  const d = new Date(ms || Date.now());
  return d.toLocaleTimeString([], {{ hour: "2-digit", minute: "2-digit", hour12: false }});
}}

function renderTabs() {{
  const counts = {{ all: items.length, text: 0, link: 0, image: 0, file: 0 }};
  for (const it of items) {{
    if (counts[it.kind] != null) counts[it.kind]++;
  }}
  const labels = {{ all: "All", text: "Text", link: "Links", image: "Images", file: "Docs" }};
  for (const btn of tabsEl.querySelectorAll(".tab")) {{
    const cat = btn.dataset.cat;
    const isAct = cat === activeCat;
    btn.classList.toggle("active", isAct);
    btn.setAttribute("aria-selected", String(isAct));
    const n = counts[cat] || 0;
    btn.innerHTML = n > 0 && cat !== "all"
      ? `${{labels[cat]}} <span class="tab-n">${{n}}</span>`
      : labels[cat];
  }}
}}

tabsEl.addEventListener("click", (e) => {{
  const btn = e.target.closest(".tab");
  if (!btn) return;
  activeCat = btn.dataset.cat;
  renderFeed();
}});

function renderFeed() {{
  renderTabs();
  const visible = activeCat === "all" ? items : items.filter((it) => it.kind === activeCat);
  countEl.textContent = String(visible.length);
  if (!visible.length) {{
    const msg = items.length
      ? "No items in this category yet."
      : "Copy anything on your PC or send from your iPhone to see it here.";
    feedEl.innerHTML = `<div class="empty">${{msg}}</div>`;
    return;
  }}
  feedEl.innerHTML = "";
  for (const item of visible) {{
    const row = document.createElement("div");
    row.className = "row";

    const ico = document.createElement("div");
    ico.className = "row-ico";
    ico.innerHTML = iconSvg(item.kind);

    const body = document.createElement("div");
    body.className = "row-body";

    const text = document.createElement("div");
    text.className = "row-text";
    text.textContent = item.file_name || item.content;
    text.title = item.file_name || item.content;

    const meta = document.createElement("div");
    meta.className = "row-meta";
    const origin = document.createElement("span");
    origin.className = "keycap";
    origin.textContent = item.source === "pc" ? "PC" : "iOS";
    const info = document.createElement("span");
    const sz = formatBytes(item.size_bytes);
    info.textContent = sz ? `${{sz}} · ${{formatTime(item.created_at_ms)}}` : formatTime(item.created_at_ms);
    meta.append(origin, info);
    body.append(text, meta);

    const action = document.createElement("button");
    action.type = "button";
    action.className = "btn btn-sm";
    if (item.kind === "link") {{
      action.textContent = "Open";
      action.onclick = () => window.open(item.content, "_blank", "noopener");
    }} else if (item.kind === "image" || item.kind === "file") {{
      action.textContent = "Save";
      action.onclick = () => downloadItem(item);
    }} else {{
      action.textContent = "Copy";
      action.onclick = () => navigator.clipboard.writeText(item.content).then(() => showToast("Copied"));
    }}

    row.append(ico, body, action);
    feedEl.append(row);
  }}
}}

async function downloadItem(item) {{
  const res = await fetch("/api/files/" + encodeURIComponent(item.id), {{ headers: AUTH }});
  if (!res.ok) return showToast("Download failed");
  const blob = await res.blob();
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = item.file_name || "file.bin";
  a.click();
  URL.revokeObjectURL(url);
}}

async function sendText(content) {{
  const res = await fetch("/api/items", {{
    method: "POST",
    headers: {{ ...AUTH, "Content-Type": "application/json" }},
    body: JSON.stringify({{ content }})
  }});
  if (res.ok) showToast("Sent");
  else showToast("Send failed");
}}

async function uploadFile(file) {{
  const res = await fetch("/api/files", {{
    method: "POST",
    headers: {{
      ...AUTH,
      "Content-Type": file.type || "application/octet-stream",
      "X-Filename": file.name || "file.bin"
    }},
    body: file
  }});
  if (res.ok) showToast("Sent " + (file.name || "file"));
  else if (res.status === 413) showToast("Exceeds 100 MB limit");
  else showToast("Upload failed");
}}

document.getElementById("sendForm").addEventListener("submit", async (e) => {{
  e.preventDefault();
  const val = textInput.value.trim();
  if (!val) return;
  textInput.value = "";
  await sendText(val);
}});

document.getElementById("pickBtn").addEventListener("click", () => fileInput.click());
fileInput.addEventListener("change", async () => {{
  for (const f of fileInput.files) await uploadFile(f);
  fileInput.value = "";
}});

window.addEventListener("paste", async (e) => {{
  if (document.activeElement === textInput) return;
  const files = e.clipboardData?.files;
  if (files && files.length) {{
    for (const f of files) await uploadFile(f);
    return;
  }}
  const txt = e.clipboardData?.getData("text");
  if (txt) await sendText(txt);
}});

let dragDepth = 0;
window.addEventListener("dragenter", (e) => {{ e.preventDefault(); dragDepth++; shell.classList.add("drag-over"); }});
window.addEventListener("dragover", (e) => e.preventDefault());
window.addEventListener("dragleave", () => {{ dragDepth = Math.max(0, dragDepth - 1); if (!dragDepth) shell.classList.remove("drag-over"); }});
window.addEventListener("drop", async (e) => {{
  e.preventDefault();
  dragDepth = 0;
  shell.classList.remove("drag-over");
  for (const f of e.dataTransfer?.files || []) await uploadFile(f);
}});

function connectWs() {{
  const ws = new WebSocket(`ws://${{location.host}}/ws?token=${{encodeURIComponent(TOKEN)}}`);
  ws.onopen = () => dot.classList.add("live");
  ws.onmessage = (ev) => {{
    const data = JSON.parse(ev.data);
    if (data.type === "snapshot") {{
      items = data.items || [];
    }} else {{
      items = [data, ...items.filter((x) => x.id !== data.id)].slice(0, 50);
    }}
    renderFeed();
  }};
  ws.onclose = () => {{
    dot.classList.remove("live");
    setTimeout(connectWs, 1500);
  }};
}}
connectWs();
</script>
</body>
</html>"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn miniplayer_html_has_graphite_tokens_and_embedded_qr() {
        let html = render_miniplayer_html("192.168.1.4", 7878, "tok123", "PLUG");
        assert!(html.contains("#141415"));
        assert!(html.contains("<svg"));
        assert!(html.contains("192.168.1.4:7878"));
        assert!(html.contains("PLUG"));
        assert!(html.contains("/ws?token="));
        assert!(html.contains("data-cat=\"link\""));
        assert!(html.contains("data-cat=\"image\""));
        assert!(html.contains("data-cat=\"file\""));
    }
}
