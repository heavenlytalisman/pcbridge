use crate::server::IncomingSink;
use crate::state::{AppState, FeedItem, ItemKind, ItemSource};
use image::ImageEncoder;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::Duration;
use uuid::Uuid;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{BITMAPINFOHEADER, BI_RGB};
use windows_sys::Win32::System::DataExchange::{
    AddClipboardFormatListener, CloseClipboard, EmptyClipboard, GetClipboardData,
    IsClipboardFormatAvailable, OpenClipboard, SetClipboardData,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE};
use windows_sys::Win32::UI::Shell::{DragQueryFileW, ShellExecuteW, DROPFILES};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, RegisterClassW,
    TranslateMessage, HWND_MESSAGE, MSG, SW_SHOWNORMAL, WM_CLIPBOARDUPDATE, WNDCLASSW,
};

const CF_DIB: u32 = 8;
const CF_UNICODETEXT: u32 = 13;
const CF_HDROP: u32 = 15;

pub fn classify_text(text: &str) -> ItemKind {
    let trimmed = text.trim();
    if (trimmed.starts_with("http://") || trimmed.starts_with("https://"))
        && !trimmed.chars().any(char::is_whitespace)
    {
        ItemKind::Link
    } else {
        ItemKind::Text
    }
}

pub fn is_image_extension(path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase());
    matches!(
        ext.as_deref(),
        Some("png" | "jpg" | "jpeg" | "webp" | "bmp" | "gif")
    )
}

fn guess_mime(path: &Path) -> &'static str {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase());
    match ext.as_deref() {
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("bmp") => "image/bmp",
        Some("gif") => "image/gif",
        Some("pdf") => "application/pdf",
        Some("txt") => "text/plain",
        Some("json") => "application/json",
        Some("zip") => "application/zip",
        Some("docx") => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        Some("xlsx") => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        Some("pptx") => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        _ => "application/octet-stream",
    }
}

fn to_wide_null(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

fn open_clipboard_retry() -> bool {
    for _ in 0..6 {
        if unsafe { OpenClipboard(ptr::null_mut()) } != 0 {
            return true;
        }
        thread::sleep(Duration::from_millis(15));
    }
    false
}

fn write_clipboard_bytes(format: u32, data: &[u8]) -> bool {
    if !open_clipboard_retry() {
        return false;
    }
    let ok = unsafe {
        if EmptyClipboard() == 0 {
            CloseClipboard();
            return false;
        }
        let hmem = GlobalAlloc(GMEM_MOVEABLE, data.len());
        if hmem.is_null() {
            CloseClipboard();
            return false;
        }
        let dst = GlobalLock(hmem) as *mut u8;
        if dst.is_null() {
            CloseClipboard();
            return false;
        }
        ptr::copy_nonoverlapping(data.as_ptr(), dst, data.len());
        GlobalUnlock(hmem);
        let set_ok = !SetClipboardData(format, hmem).is_null();
        CloseClipboard();
        set_ok
    };
    ok
}

fn encode_png_rgba(width: u32, height: u32, rgba: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let encoder = image::codecs::png::PngEncoder::new(&mut out);
    encoder
        .write_image(rgba, width, height, image::ExtendedColorType::Rgba8)
        .ok()?;
    Some(out)
}

fn dib_to_png(dib: &[u8]) -> Option<Vec<u8>> {
    let hdr_size = std::mem::size_of::<BITMAPINFOHEADER>();
    if dib.len() < hdr_size {
        return None;
    }
    let hdr: BITMAPINFOHEADER = unsafe { ptr::read_unaligned(dib.as_ptr() as *const BITMAPINFOHEADER) };
    const BI_BITFIELDS: u32 = 3;
    if hdr.biCompression != BI_RGB && hdr.biCompression != BI_BITFIELDS {
        return None;
    }
    let width = hdr.biWidth;
    let raw_height = hdr.biHeight;
    if width <= 0 || raw_height == 0 || (hdr.biBitCount != 24 && hdr.biBitCount != 32) {
        return None;
    }
    let height = raw_height.unsigned_abs();
    let w = width as u32;
    let top_down = raw_height < 0;
    let extra_masks = if hdr.biCompression == BI_BITFIELDS && hdr.biSize as usize == hdr_size {
        12
    } else {
        0
    };
    let offset = (hdr.biSize as usize).max(hdr_size) + extra_masks;
    if offset >= dib.len() {
        return None;
    }
    let pixels = &dib[offset..];
    let bpp = (hdr.biBitCount / 8) as usize;
    let stride = ((w as usize * bpp) + 3) & !3;
    if pixels.len() < stride * height as usize {
        return None;
    }

    let mut rgba = vec![0u8; (w as usize) * (height as usize) * 4];
    for y in 0..height as usize {
        let src_y = if top_down { y } else { height as usize - 1 - y };
        let src_row = &pixels[src_y * stride..src_y * stride + w as usize * bpp];
        let dst_row = &mut rgba[y * w as usize * 4..(y + 1) * w as usize * 4];
        for x in 0..w as usize {
            let s = x * bpp;
            let d = x * 4;
            dst_row[d] = src_row[s + 2];
            dst_row[d + 1] = src_row[s + 1];
            dst_row[d + 2] = src_row[s];
            dst_row[d + 3] = if bpp == 4 { src_row[s + 3] } else { 255 };
        }
    }
    encode_png_rgba(w, height, &rgba)
}

fn rgba_to_dib(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let hdr_size = std::mem::size_of::<BITMAPINFOHEADER>();
    let pixel_bytes = (width as usize) * (height as usize) * 4;
    let mut out = vec![0u8; hdr_size + pixel_bytes];
    let hdr = BITMAPINFOHEADER {
        biSize: hdr_size as u32,
        biWidth: width as i32,
        biHeight: height as i32, // bottom-up DIB
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB,
        biSizeImage: pixel_bytes as u32,
        biXPelsPerMeter: 0,
        biYPelsPerMeter: 0,
        biClrUsed: 0,
        biClrImportant: 0,
    };
    unsafe {
        ptr::write_unaligned(out.as_mut_ptr() as *mut BITMAPINFOHEADER, hdr);
    }
    let dst = &mut out[hdr_size..];
    for y in 0..height as usize {
        let src_y = height as usize - 1 - y;
        let src_row = &rgba[src_y * width as usize * 4..(src_y + 1) * width as usize * 4];
        let dst_row = &mut dst[y * width as usize * 4..(y + 1) * width as usize * 4];
        for x in 0..width as usize {
            let i = x * 4;
            dst_row[i] = src_row[i + 2];
            dst_row[i + 1] = src_row[i + 1];
            dst_row[i + 2] = src_row[i];
            dst_row[i + 3] = src_row[i + 3];
        }
    }
    out
}

pub struct WinClipboardSink {
    state: Arc<AppState>,
}

impl WinClipboardSink {
    pub fn new(state: Arc<AppState>) -> Arc<Self> {
        Arc::new(Self { state })
    }
}

impl IncomingSink for WinClipboardSink {
    fn on_text(&self, text: &str) {
        let wide = to_wide_null(OsStr::new(text));
        let bytes = unsafe {
            std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2)
        };
        write_clipboard_bytes(CF_UNICODETEXT, bytes);
    }

    fn on_open_url(&self, url: &str) {
        if !url.starts_with("http://") && !url.starts_with("https://") {
            return;
        }
        let op = to_wide_null(OsStr::new("open"));
        let target = to_wide_null(OsStr::new(url));
        unsafe {
            ShellExecuteW(
                ptr::null_mut(),
                op.as_ptr(),
                target.as_ptr(),
                ptr::null(),
                ptr::null(),
                SW_SHOWNORMAL,
            );
        }
    }

    fn on_image_file(&self, path: &Path) {
        let Ok(img) = image::open(path) else {
            return;
        };
        let rgba = img.to_rgba8();
        let (w, h) = rgba.dimensions();
        if let Some(png) = encode_png_rgba(w, h, rgba.as_raw()) {
            self.state.mark_incoming_hash_sync(&png);
        }
        let dib = rgba_to_dib(w, h, rgba.as_raw());
        write_clipboard_bytes(CF_DIB, &dib);
    }

    fn on_document_file(&self, path: &Path) {
        let abs = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        // Strip \\?\ extended-length prefix so Explorer Paste works cleanly
        let clean_str = abs
            .to_string_lossy()
            .strip_prefix(r"\\?\")
            .map(|s| s.to_string())
            .unwrap_or_else(|| abs.to_string_lossy().to_string());

        self.state.mark_incoming_hash_sync(clean_str.as_bytes());

        let wide: Vec<u16> = OsStr::new(&clean_str)
            .encode_wide()
            .chain([0u16, 0u16])
            .collect();
        let header_size = std::mem::size_of::<DROPFILES>();
        let mut buf = vec![0u8; header_size + wide.len() * 2];
        let df = DROPFILES {
            pFiles: header_size as u32,
            pt: windows_sys::Win32::Foundation::POINT { x: 0, y: 0 },
            fNC: 0,
            fWide: 1,
        };
        unsafe {
            ptr::write_unaligned(buf.as_mut_ptr() as *mut DROPFILES, df);
            ptr::copy_nonoverlapping(
                wide.as_ptr() as *const u8,
                buf.as_mut_ptr().add(header_size),
                wide.len() * 2,
            );
        }
        write_clipboard_bytes(CF_HDROP, &buf);
    }
}

enum ClipboardSnapshot {
    Text(String),
    ImagePng(Vec<u8>),
    Files(Vec<PathBuf>),
}

fn read_clipboard_snapshot() -> Option<ClipboardSnapshot> {
    if !open_clipboard_retry() {
        return None;
    }
    let result = unsafe {
        if IsClipboardFormatAvailable(CF_HDROP) != 0 {
            let handle = GetClipboardData(CF_HDROP);
            if !handle.is_null() {
                let count = DragQueryFileW(handle as _, 0xFFFF_FFFF, ptr::null_mut(), 0);
                let mut paths = Vec::new();
                for i in 0..count {
                    let len = DragQueryFileW(handle as _, i, ptr::null_mut(), 0);
                    if len > 0 {
                        let mut buf = vec![0u16; len as usize + 1];
                        DragQueryFileW(handle as _, i, buf.as_mut_ptr(), buf.len() as u32);
                        let path_str = String::from_utf16_lossy(&buf[..len as usize]);
                        let p = PathBuf::from(path_str);
                        if p.is_file() {
                            paths.push(p);
                        }
                    }
                }
                if !paths.is_empty() {
                    Some(ClipboardSnapshot::Files(paths))
                } else {
                    None
                }
            } else {
                None
            }
        } else if IsClipboardFormatAvailable(CF_DIB) != 0 {
            let handle = GetClipboardData(CF_DIB);
            if !handle.is_null() {
                let size = GlobalSize(handle);
                let ptr_data = GlobalLock(handle) as *const u8;
                let png = if !ptr_data.is_null() && size > 0 {
                    let slice = std::slice::from_raw_parts(ptr_data, size);
                    dib_to_png(slice)
                } else {
                    None
                };
                GlobalUnlock(handle);
                png.map(ClipboardSnapshot::ImagePng)
            } else {
                None
            }
        } else if IsClipboardFormatAvailable(CF_UNICODETEXT) != 0 {
            let handle = GetClipboardData(CF_UNICODETEXT);
            if !handle.is_null() {
                let ptr_data = GlobalLock(handle) as *const u16;
                let text = if !ptr_data.is_null() {
                    let mut len = 0usize;
                    while *ptr_data.add(len) != 0 {
                        len += 1;
                    }
                    let slice = std::slice::from_raw_parts(ptr_data, len);
                    let s = String::from_utf16_lossy(slice);
                    if s.is_empty() { None } else { Some(s) }
                } else {
                    None
                };
                GlobalUnlock(handle);
                text.map(ClipboardSnapshot::Text)
            } else {
                None
            }
        } else {
            None
        }
    };
    unsafe {
        CloseClipboard();
    }
    result
}

struct ListenerCtx {
    state: Arc<AppState>,
    rt: tokio::runtime::Handle,
}

static LISTENER_CTX: OnceLock<ListenerCtx> = OnceLock::new();

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_CLIPBOARDUPDATE {
        if let Some(ctx) = LISTENER_CTX.get() {
            if let Some(snap) = read_clipboard_snapshot() {
                let state = ctx.state.clone();
                ctx.rt.spawn(async move {
                    handle_clipboard_snapshot(state, snap).await;
                });
            }
        }
        return 0;
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

async fn handle_clipboard_snapshot(state: Arc<AppState>, snap: ClipboardSnapshot) {
    if !state.auto_sync_clipboard().await {
        return;
    }
    push_clipboard_snapshot(state, snap, true).await;
}

pub async fn send_current_clipboard(state: Arc<AppState>) -> bool {
    let Some(snap) = read_clipboard_snapshot() else {
        return false;
    };
    push_clipboard_snapshot(state, snap, false).await
}

async fn push_clipboard_snapshot(
    state: Arc<AppState>,
    snap: ClipboardSnapshot,
    check_echo: bool,
) -> bool {
    match snap {
        ClipboardSnapshot::Text(text) => {
            if check_echo && state.should_suppress_echo(text.as_bytes()).await {
                return false;
            }
            let item = match classify_text(&text) {
                ItemKind::Link => FeedItem::link(ItemSource::Pc, text),
                _ => FeedItem::text(ItemSource::Pc, text),
            };
            state.push_item(item, None).await;
            true
        }
        ClipboardSnapshot::ImagePng(png) => {
            if check_echo && state.should_suppress_echo(&png).await {
                return false;
            }
            let temp_dir = std::env::temp_dir().join("PCBridge");
            if tokio::fs::create_dir_all(&temp_dir).await.is_err() {
                return false;
            }
            let file_name = format!("screenshot-{}.png", &Uuid::new_v4().to_string()[..8]);
            let path = temp_dir.join(&file_name);
            if tokio::fs::write(&path, &png).await.is_err() {
                return false;
            }
            let item = FeedItem::file(
                ItemSource::Pc,
                ItemKind::Image,
                file_name,
                "image/png".to_string(),
                png.len() as u64,
            );
            state.push_item(item, Some(path)).await;
            true
        }
        ClipboardSnapshot::Files(paths) => {
            let mut pushed = false;
            for path in paths {
                let key = path.to_string_lossy().to_string();
                if check_echo && state.should_suppress_echo(key.as_bytes()).await {
                    continue;
                }
                let Ok(meta) = tokio::fs::metadata(&path).await else {
                    continue;
                };
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("file.bin")
                    .to_string();
                let kind = if is_image_extension(&path) {
                    ItemKind::Image
                } else {
                    ItemKind::File
                };
                let mime = guess_mime(&path).to_string();
                let item = FeedItem::file(ItemSource::Pc, kind, name, mime, meta.len());
                state.push_item(item, Some(path)).await;
                pushed = true;
            }
            pushed
        }
    }
}

pub fn spawn_clipboard_listener(state: Arc<AppState>, rt: tokio::runtime::Handle) {
    let _ = LISTENER_CTX.set(ListenerCtx { state, rt });
    thread::spawn(|| unsafe {
        let hinstance = GetModuleHandleW(ptr::null());
        let class_name = to_wide_null(OsStr::new("PCBridgeClipboardListener"));
        let wc = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: ptr::null_mut(),
            hCursor: ptr::null_mut(),
            hbrBackground: ptr::null_mut(),
            lpszMenuName: ptr::null(),
            lpszClassName: class_name.as_ptr(),
        };
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(
            0,
            class_name.as_ptr(),
            class_name.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            ptr::null_mut(),
            hinstance,
            ptr::null(),
        );
        if hwnd.is_null() {
            return;
        }
        AddClipboardFormatListener(hwnd);
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_text_detects_urls_vs_plain_text() {
        assert_eq!(
            classify_text("https://github.com/xtool-org/xtool"),
            ItemKind::Link
        );
        assert_eq!(classify_text("http://192.168.1.5:7878"), ItemKind::Link);
        assert_eq!(
            classify_text("check https://example.com later"),
            ItemKind::Text
        );
        assert_eq!(classify_text("hello world"), ItemKind::Text);
    }

    #[test]
    fn is_image_extension_matches_common_formats() {
        assert!(is_image_extension(Path::new("photo.PNG")));
        assert!(is_image_extension(Path::new("pic.jpg")));
        assert!(is_image_extension(Path::new("shot.webp")));
        assert!(!is_image_extension(Path::new("report.pdf")));
    }

    #[test]
    fn dib_to_png_handles_bi_bitfields_offset_and_rejects_compressed() {
        // 1x1 32-bit BI_BITFIELDS (compression=3) DIB with 12-byte mask table before pixel
        let hdr_size = std::mem::size_of::<BITMAPINFOHEADER>();
        let mut dib = vec![0u8; hdr_size + 12 + 4];
        let hdr = BITMAPINFOHEADER {
            biSize: hdr_size as u32,
            biWidth: 1,
            biHeight: 1,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: 3, // BI_BITFIELDS
            biSizeImage: 4,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        };
        unsafe {
            ptr::write_unaligned(dib.as_mut_ptr() as *mut BITMAPINFOHEADER, hdr);
        }
        // 12-byte masks (0x00FF0000, 0x0000FF00, 0x000000FF)
        dib[hdr_size..hdr_size + 4].copy_from_slice(&0x00FF0000u32.to_le_bytes());
        dib[hdr_size + 4..hdr_size + 8].copy_from_slice(&0x0000FF00u32.to_le_bytes());
        dib[hdr_size + 8..hdr_size + 12].copy_from_slice(&0x000000FFu32.to_le_bytes());
        // Single pixel: B=10, G=20, R=30, A=255
        dib[hdr_size + 12..hdr_size + 16].copy_from_slice(&[10, 20, 30, 255]);

        let png = dib_to_png(&dib).expect("BI_BITFIELDS DIB should decode");
        let decoded = image::load_from_memory(&png).unwrap().to_rgba8();
        assert_eq!(decoded.get_pixel(0, 0).0, [30, 20, 10, 255]);

        // Unsupported compression (BI_JPEG = 4) must return None
        let mut bad = dib.clone();
        bad[16..20].copy_from_slice(&4u32.to_le_bytes());
        assert!(dib_to_png(&bad).is_none());
    }
}
