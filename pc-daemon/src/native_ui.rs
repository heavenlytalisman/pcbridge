use crate::clipboard::{classify_text, is_image_extension, send_current_clipboard};
use crate::mdns::detect_local_ipv4;
use crate::state::{AppState, FeedItem, ItemKind, ItemSource};
use crate::tray::{
    focus_existing_miniplayer_window, is_autostart_enabled, make_tray_icon, open_with_shell,
    set_autostart,
};
use anyhow::Result;
use eframe::egui::{
    self, Align, Align2, Color32, ColorImage, CornerRadius, FontData, FontDefinitions, FontFamily,
    Frame, Layout, Margin, RichText, Sense, Stroke, TextureHandle, Vec2,
};
use qrcode::{Color as QrColor, QrCode};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

// Graphite neutral ramp (unslop direction)
const BG: Color32 = Color32::from_rgb(0x14, 0x14, 0x15);
const CARD: Color32 = Color32::from_rgb(0x1A, 0x1A, 0x1C);
const RAISED: Color32 = Color32::from_rgb(0x23, 0x23, 0x26);
const HOVER: Color32 = Color32::from_rgb(0x2C, 0x2C, 0x30);
const TEXT_PRIMARY: Color32 = Color32::from_rgb(0xED, 0xED, 0xED);
const TEXT_SECONDARY: Color32 = Color32::from_rgb(0xA1, 0xA1, 0xA6);
const TEXT_MUTED: Color32 = Color32::from_rgb(0x7E, 0x7E, 0x85);
const HAIRLINE: Color32 = Color32::from_rgba_premultiplied(20, 20, 20, 20);
const HAIRLINE_STRONG: Color32 = Color32::from_rgba_premultiplied(42, 42, 42, 42);
const GREEN: Color32 = Color32::from_rgb(0x4C, 0xC3, 0x8A);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    All,
    Text,
    Links,
    Images,
    Docs,
}

impl Category {
    const ALL: [Category; 5] = [
        Category::All,
        Category::Text,
        Category::Links,
        Category::Images,
        Category::Docs,
    ];

    fn label(self) -> &'static str {
        match self {
            Category::All => "All",
            Category::Text => "Text",
            Category::Links => "Links",
            Category::Images => "Images",
            Category::Docs => "Docs",
        }
    }

    pub fn matches(self, kind: ItemKind) -> bool {
        match self {
            Category::All => true,
            Category::Text => kind == ItemKind::Text,
            Category::Links => kind == ItemKind::Link,
            Category::Images => kind == ItemKind::Image,
            Category::Docs => kind == ItemKind::File,
        }
    }
}

#[derive(Serialize)]
struct PairingPayload<'a> {
    host: &'a str,
    port: u16,
    token: &'a str,
    name: &'a str,
}

pub fn build_qr_rgba(host: &str, port: u16, token: &str, name: &str) -> Option<(usize, Vec<u8>)> {
    let payload = PairingPayload {
        host,
        port,
        token,
        name,
    };
    let json = serde_json::to_string(&payload).ok()?;
    let code = QrCode::new(json.as_bytes()).ok()?;
    let w = code.width();
    let quiet = 2usize;
    let scale = 5usize;
    let total = (w + quiet * 2) * scale;
    let mut rgba = vec![255u8; total * total * 4];
    for y in 0..w {
        for x in 0..w {
            if code[(x, y)] == QrColor::Dark {
                for dy in 0..scale {
                    for dx in 0..scale {
                        let px = (x + quiet) * scale + dx;
                        let py = (y + quiet) * scale + dy;
                        let idx = (py * total + px) * 4;
                        rgba[idx..idx + 4].copy_from_slice(&[0x14, 0x14, 0x15, 0xFF]);
                    }
                }
            }
        }
    }
    Some((total, rgba))
}

fn load_windows_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    let sans_candidates = [
        r"C:\Windows\Fonts\SegUIVar.ttf",
        r"C:\Windows\Fonts\segoeui.ttf",
        r"C:\Windows\Fonts\arial.ttf",
    ];
    for path in sans_candidates {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert("win_sans".to_owned(), Arc::new(FontData::from_owned(bytes)));
            fonts
                .families
                .entry(FontFamily::Proportional)
                .or_default()
                .insert(0, "win_sans".to_owned());
            break;
        }
    }

    let mono_candidates = [
        r"C:\Windows\Fonts\CascadiaMono.ttf",
        r"C:\Windows\Fonts\consola.ttf",
    ];
    for path in mono_candidates {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert("win_mono".to_owned(), Arc::new(FontData::from_owned(bytes)));
            fonts
                .families
                .entry(FontFamily::Monospace)
                .or_default()
                .insert(0, "win_mono".to_owned());
            break;
        }
    }

    ctx.set_fonts(fonts);
}

fn configure_style(ctx: &egui::Context) {
    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = Vec2::new(8.0, 8.0);
    style.spacing.button_padding = Vec2::new(10.0, 5.0);
    style.spacing.scroll = egui::style::ScrollStyle::thin();

    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BG;
    visuals.window_fill = BG;
    visuals.extreme_bg_color = RAISED;
    visuals.faint_bg_color = CARD;
    visuals.selection.bg_fill = Color32::from_rgba_unmultiplied(237, 237, 237, 36);
    visuals.selection.stroke = Stroke::new(1.0_f32, HAIRLINE_STRONG);

    visuals.widgets.noninteractive.bg_fill = CARD;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, HAIRLINE);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(8);

    visuals.widgets.inactive.bg_fill = RAISED;
    visuals.widgets.inactive.weak_bg_fill = RAISED;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, HAIRLINE);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(8);

    visuals.widgets.hovered.bg_fill = HOVER;
    visuals.widgets.hovered.weak_bg_fill = HOVER;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, HAIRLINE_STRONG);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(8);
    visuals.widgets.hovered.expansion = 0.0;

    visuals.widgets.active.bg_fill = Color32::from_rgb(0x32, 0x32, 0x37);
    visuals.widgets.active.weak_bg_fill = Color32::from_rgb(0x32, 0x32, 0x37);
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, HAIRLINE_STRONG);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.active.corner_radius = CornerRadius::same(8);
    visuals.widgets.active.expansion = 0.0;

    style.visuals = visuals;
    ctx.set_style(style);
}

struct TrayHandles {
    _tray: TrayIcon,
}

fn init_tray(
    state: &Arc<AppState>,
    rt: &tokio::runtime::Handle,
    ctx: egui::Context,
    show_qr: Arc<AtomicBool>,
    should_quit: Arc<AtomicBool>,
) -> Option<TrayHandles> {
    let menu = Menu::new();
    let item_open_ui = MenuItem::new("Open PCBridge", true, None);
    let item_pair = MenuItem::new("Pair iPhone (QR)", true, None);
    let initial_auto_sync = rt.block_on(state.auto_sync_clipboard());
    let item_auto_sync = CheckMenuItem::new("Auto-sync PC Clipboard", true, initial_auto_sync, None);
    let initial_auto_open = rt.block_on(state.auto_open_links());
    let item_auto_open = CheckMenuItem::new("Auto-open Links", true, initial_auto_open, None);
    let item_open_dir = MenuItem::new("Open Received Folder", true, None);
    let initial_autostart = is_autostart_enabled();
    let item_autostart = CheckMenuItem::new("Start with Windows", true, initial_autostart, None);
    let item_quit = MenuItem::new("Quit PCBridge", true, None);

    menu.append(&item_open_ui).ok()?;
    menu.append(&item_pair).ok()?;
    menu.append(&item_auto_sync).ok()?;
    menu.append(&item_auto_open).ok()?;
    menu.append(&item_open_dir).ok()?;
    menu.append(&item_autostart).ok()?;
    menu.append(&PredefinedMenuItem::separator()).ok()?;
    menu.append(&item_quit).ok()?;

    let icon = make_tray_icon().ok()?;
    let tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip("PCBridge — Running")
        .with_icon(icon)
        .build()
        .ok()?;

    let id_open_ui: MenuId = item_open_ui.id().clone();
    let id_pair: MenuId = item_pair.id().clone();
    let id_auto_sync: MenuId = item_auto_sync.id().clone();
    let id_auto_open: MenuId = item_auto_open.id().clone();
    let id_open_dir: MenuId = item_open_dir.id().clone();
    let id_autostart: MenuId = item_autostart.id().clone();
    let id_quit: MenuId = item_quit.id().clone();

    let ctx_tray = ctx.clone();
    TrayIconEvent::set_event_handler(Some(move |ev: TrayIconEvent| {
        if let TrayIconEvent::Click {
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            ..
        } = ev
        {
            focus_existing_miniplayer_window();
            ctx_tray.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx_tray.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx_tray.send_viewport_cmd(egui::ViewportCommand::Focus);
            ctx_tray.request_repaint();
        }
    }));

    let auto_sync_flag = Arc::new(AtomicBool::new(initial_auto_sync));
    let auto_open_flag = Arc::new(AtomicBool::new(initial_auto_open));
    let autostart_flag = Arc::new(AtomicBool::new(initial_autostart));
    let st = state.clone();
    let rt_handle = rt.clone();

    MenuEvent::set_event_handler(Some(move |ev: MenuEvent| {
        if ev.id == id_open_ui {
            focus_existing_miniplayer_window();
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            ctx.request_repaint();
        } else if ev.id == id_pair {
            show_qr.store(true, Ordering::SeqCst);
            focus_existing_miniplayer_window();
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            ctx.request_repaint();
        } else if ev.id == id_auto_sync {
            let next = !auto_sync_flag.load(Ordering::SeqCst);
            auto_sync_flag.store(next, Ordering::SeqCst);
            let s = st.clone();
            rt_handle.spawn(async move {
                let _ = s.set_auto_sync_clipboard(next).await;
            });
            ctx.request_repaint();
        } else if ev.id == id_auto_open {
            let next = !auto_open_flag.load(Ordering::SeqCst);
            auto_open_flag.store(next, Ordering::SeqCst);
            let s = st.clone();
            rt_handle.spawn(async move {
                let _ = s.set_auto_open_links(next).await;
            });
        } else if ev.id == id_open_dir {
            let _ = std::fs::create_dir_all(st.received_dir());
            open_with_shell(&st.received_dir().to_string_lossy());
        } else if ev.id == id_autostart {
            let next = !autostart_flag.load(Ordering::SeqCst);
            autostart_flag.store(next, Ordering::SeqCst);
            let _ = set_autostart(next);
        } else if ev.id == id_quit {
            should_quit.store(true, Ordering::SeqCst);
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            // Terminate cleanly even when the egui window is hidden and not pumping frames.
            std::process::exit(0);
        }
    }));

    Some(TrayHandles { _tray: tray })
}

struct PCBridgeApp {
    state: Arc<AppState>,
    rt: tokio::runtime::Handle,
    pc_name: String,
    lan_ip: String,
    category: Category,
    show_recent: bool,
    last_target_height: f32,
    draft: String,
    show_qr: Arc<AtomicBool>,
    qr_texture: Option<TextureHandle>,
    toast: Option<(String, Instant)>,
    _tray: Option<TrayHandles>,
    should_quit: Arc<AtomicBool>,
}

impl PCBridgeApp {
    fn new(
        cc: &eframe::CreationContext<'_>,
        state: Arc<AppState>,
        rt: tokio::runtime::Handle,
    ) -> Self {
        load_windows_fonts(&cc.egui_ctx);
        configure_style(&cc.egui_ctx);

        let ctx_ws = cc.egui_ctx.clone();
        let mut rx = state.subscribe();
        rt.spawn(async move {
            while rx.recv().await.is_ok() {
                ctx_ws.request_repaint();
            }
        });

        let pc_name = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "PC".to_string());
        let lan_ip = detect_local_ipv4();
        let show_qr = Arc::new(AtomicBool::new(false));
        let should_quit = Arc::new(AtomicBool::new(false));
        let tray = init_tray(
            &state,
            &rt,
            cc.egui_ctx.clone(),
            show_qr.clone(),
            should_quit.clone(),
        );

        let qr_texture = build_qr_rgba(&lan_ip, state.port(), state.token(), &pc_name).map(|(sz, rgba)| {
            let img = ColorImage::from_rgba_unmultiplied([sz, sz], &rgba);
            cc.egui_ctx
                .load_texture("pcbridge_qr", img, egui::TextureOptions::NEAREST)
        });

        Self {
            state,
            rt,
            pc_name,
            lan_ip,
            category: Category::All,
            show_recent: false,
            last_target_height: 268.0,
            draft: String::new(),
            show_qr,
            qr_texture,
            toast: None,
            _tray: tray,
            should_quit,
        }
    }

    fn set_toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now() + Duration::from_millis(1800)));
    }

    fn push_draft(&mut self) {
        let trimmed = self.draft.trim().to_string();
        if trimmed.is_empty() {
            return;
        }
        self.draft.clear();
        let item = match classify_text(&trimmed) {
            ItemKind::Link => FeedItem::link(ItemSource::Pc, trimmed),
            _ => FeedItem::text(ItemSource::Pc, trimmed),
        };
        let state = self.state.clone();
        self.rt.spawn(async move {
            state.push_item(item, None).await;
        });
        self.set_toast("Sent to feed");
    }

    fn push_files(&mut self, paths: Vec<PathBuf>) {
        let mut count = 0usize;
        for path in paths {
            if !path.is_file() {
                continue;
            }
            let Ok(meta) = std::fs::metadata(&path) else {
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
            let item = FeedItem::file(
                ItemSource::Pc,
                kind,
                name,
                "application/octet-stream".to_string(),
                meta.len(),
            );
            let state = self.state.clone();
            self.rt.spawn(async move {
                state.push_item(item, Some(path)).await;
            });
            count += 1;
        }
        if count > 0 {
            self.set_toast(if count == 1 { "Sent 1 file" } else { "Sent files" });
        }
    }
}

fn format_bytes(b: u64) -> String {
    if b < 1024 {
        format!("{b} B")
    } else if b < 1_048_576 {
        format!("{:.1} KB", b as f64 / 1024.0)
    } else {
        format!("{:.1} MB", b as f64 / 1_048_576.0)
    }
}

const MS_24H: i64 = 24 * 3_600_000;

fn format_date_label(epoch_ms: i64) -> String {
    // Howard Hinnant's civil_from_days algorithm (UTC date, zero extra crate)
    let days = epoch_ms.div_euclid(86_400_000);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    let month = match m {
        1 => "Jan",
        2 => "Feb",
        3 => "Mar",
        4 => "Apr",
        5 => "May",
        6 => "Jun",
        7 => "Jul",
        8 => "Aug",
        9 => "Sep",
        10 => "Oct",
        11 => "Nov",
        _ => "Dec",
    };
    format!("{month} {d}, {year}")
}

pub fn group_by_recency<'a>(items: &[&'a FeedItem], now_ms: i64) -> Vec<(String, Vec<&'a FeedItem>)> {
    let mut sorted: Vec<&'a FeedItem> = items.to_vec();
    sorted.sort_by(|a, b| b.created_at_ms.cmp(&a.created_at_ms));

    let mut groups: Vec<(String, Vec<&'a FeedItem>)> = Vec::new();
    for item in sorted {
        let label = if now_ms.saturating_sub(item.created_at_ms) <= MS_24H {
            "Last 24 hours".to_string()
        } else {
            format_date_label(item.created_at_ms)
        };
        if let Some(last) = groups.last_mut() {
            if last.0 == label {
                last.1.push(item);
                continue;
            }
        }
        groups.push((label, vec![item]));
    }
    groups
}

fn format_age(created_at_ms: i64) -> String {
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    let secs = (now_ms - created_at_ms).max(0) / 1000;
    if secs < 60 {
        "now".to_string()
    } else if secs < 3600 {
        format!("{}m", secs / 60)
    } else if secs < 86400 {
        format!("{}h", secs / 3600)
    } else {
        format!("{}d", secs / 86400)
    }
}

fn quiet_button(ui: &mut egui::Ui, label: &str, height: f32) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(label).size(12.0).color(TEXT_PRIMARY))
            .fill(RAISED)
            .stroke(Stroke::new(1.0_f32, HAIRLINE))
            .corner_radius(CornerRadius::same(7))
            .min_size(Vec2::new(0.0, height)),
    )
}

impl eframe::App for PCBridgeApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if ctx.input(|i| i.viewport().close_requested()) && !self.should_quit.load(Ordering::SeqCst) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            return;
        }

        let hovering_files = ctx.input(|i| !i.raw.hovered_files.is_empty());
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if !dropped.is_empty() {
            self.push_files(dropped);
        }

        let items = self.rt.block_on(self.state.recent_items());

        egui::CentralPanel::default()
            .frame(Frame::new().fill(BG).inner_margin(Margin::same(16)))
            .show(ctx, |ui| {
                // 1. Header
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 3.0;
                        ui.label(RichText::new("PCBridge").size(17.0).strong().color(TEXT_PRIMARY));
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            let (rect, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                            ui.painter().circle_filled(rect.center(), 3.5, GREEN);
                            ui.label(
                                RichText::new(format!("{} · {}", self.pc_name, self.state.port()))
                                    .size(11.5)
                                    .monospace()
                                    .color(TEXT_MUTED),
                            );
                        });
                    });

                    let qr_open = self.show_qr.load(Ordering::SeqCst);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let pair_btn = egui::Button::new(
                            RichText::new(if qr_open { "Done" } else { "Settings" })
                                .size(12.0)
                                .color(if qr_open { TEXT_PRIMARY } else { TEXT_SECONDARY }),
                        )
                        .fill(if qr_open { RAISED } else { CARD })
                        .stroke(Stroke::new(
                            1.0_f32,
                            if qr_open { HAIRLINE_STRONG } else { HAIRLINE },
                        ))
                        .corner_radius(CornerRadius::same(8))
                        .min_size(Vec2::new(68.0, 30.0));
                        if ui.add(pair_btn).clicked() {
                            self.show_qr.store(!qr_open, Ordering::SeqCst);
                        }
                    });
                });

                ui.add_space(12.0);

                // 2. Inline Settings & QR drawer
                if self.show_qr.load(Ordering::SeqCst) {
                    Frame::new()
                        .fill(CARD)
                        .stroke(Stroke::new(1.0_f32, HAIRLINE))
                        .corner_radius(CornerRadius::same(14))
                        .inner_margin(Margin::same(14))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                if let Some(tex) = &self.qr_texture {
                                    Frame::new()
                                        .fill(Color32::WHITE)
                                        .corner_radius(CornerRadius::same(10))
                                        .inner_margin(Margin::same(6))
                                        .show(ui, |ui| {
                                            ui.image((tex.id(), Vec2::splat(100.0)));
                                        });
                                }
                                ui.add_space(6.0);
                                ui.vertical(|ui| {
                                    ui.label(
                                        RichText::new("Scan in PCBridge on iPhone")
                                            .size(12.5)
                                            .color(TEXT_SECONDARY),
                                    );
                                    ui.add_space(2.0);
                                    ui.label(
                                        RichText::new(format!("{}:{}", self.lan_ip, self.state.port()))
                                            .size(12.0)
                                            .monospace()
                                            .color(TEXT_PRIMARY),
                                    );
                                    ui.add_space(10.0);
                                    ui.horizontal(|ui| {
                                        if quiet_button(ui, "Copy URL", 28.0).clicked() {
                                            ctx.copy_text(format!(
                                                "http://{}:{}",
                                                self.lan_ip,
                                                self.state.port()
                                            ));
                                            self.set_toast("Endpoint copied");
                                        }
                                        if quiet_button(ui, "Token", 28.0).clicked() {
                                            ctx.copy_text(self.state.token().to_string());
                                            self.set_toast("Token copied");
                                        }
                                    });
                                });
                            });

                            ui.add_space(10.0);
                            let current_ret = self.rt.block_on(self.state.retention_hours());
                            ui.label(
                                RichText::new("Auto-clear recent")
                                    .size(11.5)
                                    .color(TEXT_SECONDARY),
                            );
                            ui.add_space(4.0);
                            let opts: [(Option<u32>, &str); 5] = [
                                (None, "Never"),
                                (Some(24), "24h"),
                                (Some(72), "3d"),
                                (Some(168), "7d"),
                                (Some(720), "30d"),
                            ];
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                for (val, label) in opts {
                                    let active = current_ret == val;
                                    let btn = egui::Button::new(
                                        RichText::new(label)
                                            .size(11.5)
                                            .color(if active { TEXT_PRIMARY } else { TEXT_MUTED }),
                                    )
                                    .fill(if active { RAISED } else { BG })
                                    .stroke(Stroke::new(
                                        1.0_f32,
                                        if active { HAIRLINE_STRONG } else { HAIRLINE },
                                    ))
                                    .corner_radius(CornerRadius::same(6))
                                    .min_size(Vec2::new(56.0, 26.0));
                                    if ui.add(btn).clicked() {
                                        let _ = self.rt.block_on(self.state.set_retention_hours(val));
                                        self.set_toast(match val {
                                            None => "Auto-clear off",
                                            Some(24) => "Auto-clear: 24h",
                                            Some(72) => "Auto-clear: 3 days",
                                            Some(168) => "Auto-clear: 7 days",
                                            Some(_) => "Auto-clear: 30 days",
                                        });
                                    }
                                }
                            });
                        });
                    ui.add_space(12.0);
                }

                // 3. Compose & Drop Dock
                Frame::new()
                    .fill(CARD)
                    .stroke(Stroke::new(1.0_f32, HAIRLINE))
                    .corner_radius(CornerRadius::same(14))
                    .inner_margin(Margin::same(12))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let input_w = (ui.available_width() - 72.0).max(120.0);
                            Frame::new()
                                .fill(RAISED)
                                .stroke(Stroke::new(1.0_f32, HAIRLINE))
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(Margin::symmetric(10, 7))
                                .show(ui, |ui| {
                                    let resp = ui.add_sized(
                                        [input_w - 20.0, 20.0],
                                        egui::TextEdit::singleline(&mut self.draft)
                                            .frame(false)
                                            .font(egui::FontId::proportional(13.0))
                                            .hint_text(
                                                RichText::new("Send text or link").color(TEXT_MUTED),
                                            ),
                                    );
                                    if resp.lost_focus()
                                        && ui.input(|i| i.key_pressed(egui::Key::Enter))
                                    {
                                        self.push_draft();
                                    }
                                });

                            let send_btn = egui::Button::new(
                                RichText::new("Send").size(13.0).strong().color(BG),
                            )
                            .fill(TEXT_PRIMARY)
                            .stroke(Stroke::NONE)
                            .corner_radius(CornerRadius::same(8))
                            .min_size(Vec2::new(62.0, 34.0));
                            if ui.add(send_btn).clicked() {
                                self.push_draft();
                            }
                        });

                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            let auto_sync = self.rt.block_on(self.state.auto_sync_clipboard());
                            ui.label(
                                RichText::new(if auto_sync {
                                    "Auto-sync on · drop files or Ctrl+C"
                                } else {
                                    "Drop files here or paste clipboard"
                                })
                                .size(11.5)
                                .color(TEXT_MUTED),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if quiet_button(ui, "Attach file", 26.0).clicked() {
                                    if let Some(files) = rfd::FileDialog::new().pick_files() {
                                        self.push_files(files);
                                    }
                                }
                                if quiet_button(ui, "Paste", 26.0).clicked() {
                                    let sent = self
                                        .rt
                                        .block_on(send_current_clipboard(self.state.clone()));
                                    self.set_toast(if sent {
                                        "Sent clipboard"
                                    } else {
                                        "Clipboard is empty"
                                    });
                                }
                            });
                        });
                    });

                ui.add_space(14.0);

                // 4. Recent Collapsible Header (left-aligned label, right-aligned count + Show/Hide)
                let visible: Vec<&FeedItem> = items
                    .iter()
                    .filter(|it| self.category.matches(it.kind))
                    .collect();

                ui.horizontal(|ui| {
                    let bar_w = if self.show_recent && !items.is_empty() {
                        (ui.available_width() - 56.0).max(160.0)
                    } else {
                        ui.available_width()
                    };

                    let bar_id = ui.make_persistent_id("recent_toggle_bar");
                    let bar_resp = Frame::new()
                        .fill(CARD)
                        .stroke(Stroke::new(1.0_f32, HAIRLINE))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::symmetric(12, 10))
                        .show(ui, |ui| {
                            ui.set_width((bar_w - 24.0).max(120.0));
                            ui.horizontal_centered(|ui| {
                                ui.label(
                                    RichText::new("Recent")
                                        .size(12.5)
                                        .color(TEXT_PRIMARY),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(
                                        RichText::new(if self.show_recent { "Hide" } else { "Show" })
                                            .size(11.5)
                                            .color(TEXT_MUTED),
                                    );
                                    ui.add_space(6.0);
                                    ui.label(
                                        RichText::new(items.len().to_string())
                                            .size(11.5)
                                            .monospace()
                                            .color(TEXT_SECONDARY),
                                    );
                                });
                            });
                        })
                        .response;

                    let click = ui.interact(bar_resp.rect, bar_id, Sense::click());
                    if click.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if click.clicked() {
                        self.show_recent = !self.show_recent;
                    }

                    if self.show_recent && !items.is_empty() {
                        let clear_btn = egui::Button::new(
                            RichText::new("Clear").size(12.0).color(TEXT_MUTED),
                        )
                        .fill(CARD)
                        .stroke(Stroke::new(1.0_f32, HAIRLINE))
                        .corner_radius(CornerRadius::same(10))
                        .min_size(Vec2::new(48.0, 34.0));
                        if ui.add(clear_btn).clicked() {
                            self.rt.block_on(self.state.clear_items());
                            self.set_toast("Cleared");
                        }
                    }
                });

                // Keep the miniplayer tightly sized with balanced 16px bottom breathing room
                let target_h = if self.show_recent {
                    576.0
                } else if self.show_qr.load(Ordering::SeqCst) {
                    468.0
                } else {
                    268.0
                };
                if (self.last_target_height - target_h).abs() > 1.0 {
                    self.last_target_height = target_h;
                    let cur_w = ctx.screen_rect().width().max(390.0);
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::new(
                        cur_w, target_h,
                    )));
                }

                if !self.show_recent {
                    return;
                }
                ui.add_space(8.0);

                Frame::new()
                    .fill(CARD)
                    .stroke(Stroke::new(1.0_f32, HAIRLINE))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::same(4))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        let total_w = ui.available_width();
                        let tab_w = (total_w - 16.0) / 5.0;
                        ui.horizontal(|ui| {
                            for cat in Category::ALL {
                                let count = items.iter().filter(|it| cat.matches(it.kind)).count();
                                let selected = self.category == cat;
                                let label = if cat != Category::All && count > 0 {
                                    format!("{} {}", cat.label(), count)
                                } else {
                                    cat.label().to_string()
                                };
                                let btn = egui::Button::new(
                                    RichText::new(label)
                                        .size(11.5)
                                        .color(if selected { TEXT_PRIMARY } else { TEXT_MUTED }),
                                )
                                .fill(if selected { RAISED } else { Color32::TRANSPARENT })
                                .stroke(if selected {
                                    Stroke::new(1.0_f32, HAIRLINE)
                                } else {
                                    Stroke::NONE
                                })
                                .corner_radius(CornerRadius::same(6))
                                .min_size(Vec2::new(tab_w, 28.0));
                                if ui.add(btn).clicked() {
                                    self.category = cat;
                                }
                            }
                        });
                    });

                ui.add_space(8.0);

                // 5. Feed List Card
                Frame::new()
                    .fill(CARD)
                    .stroke(Stroke::new(1.0_f32, HAIRLINE))
                    .corner_radius(CornerRadius::same(14))
                    .inner_margin(Margin::symmetric(0, 4))
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                if visible.is_empty() {
                                    Frame::new()
                                        .inner_margin(Margin::same(20))
                                        .show(ui, |ui| {
                                            ui.label(
                                                RichText::new(if items.is_empty() {
                                                    "Copy text, screenshots, or files on your PC, or send from your iPhone."
                                                } else {
                                                    "No items in this category yet."
                                                })
                                                .size(12.5)
                                                .color(TEXT_MUTED),
                                            );
                                        });
                                    return;
                                }

                                let now_ms = SystemTime::now()
                                    .duration_since(UNIX_EPOCH)
                                    .map(|d| d.as_millis() as i64)
                                    .unwrap_or(0);
                                let groups = group_by_recency(&visible, now_ms);

                                for (g_idx, (group_label, group_items)) in groups.iter().enumerate() {
                                    if g_idx > 0 {
                                        ui.add_space(6.0);
                                    }
                                    Frame::new()
                                        .inner_margin(Margin {
                                            left: 12,
                                            right: 12,
                                            top: 6,
                                            bottom: 2,
                                        })
                                        .show(ui, |ui| {
                                            ui.label(
                                                RichText::new(group_label)
                                                    .size(11.0)
                                                    .monospace()
                                                    .color(TEXT_MUTED),
                                            );
                                        });

                                    for (idx, item) in group_items.iter().enumerate() {
                                        let row_id = ui.make_persistent_id(("feed_row", &item.id));
                                        let prev_rect = ui.ctx().data(|d| d.get_temp::<egui::Rect>(row_id));
                                        let is_hovered = prev_rect
                                            .map(|r| ui.rect_contains_pointer(r))
                                            .unwrap_or(false);

                                        let mut delete_clicked = false;
                                        // Register row context-menu interaction BEFORE child buttons so it never steals clicks from Open/Copy/×.
                                        if let Some(rect) = prev_rect {
                                            let interact = ui.interact(rect, row_id, Sense::click());
                                            interact.context_menu(|ui| {
                                                if ui.button("Delete").clicked() {
                                                    delete_clicked = true;
                                                    ui.close_menu();
                                                }
                                            });
                                        }

                                        let row_resp = Frame::new()
                                            .fill(if is_hovered {
                                                Color32::from_rgba_premultiplied(8, 8, 9, 8)
                                            } else {
                                                Color32::TRANSPARENT
                                            })
                                            .inner_margin(Margin::symmetric(12, 10))
                                            .show(ui, |ui| {
                                                ui.horizontal(|ui| {
                                                    // Fixed-width muted type badge
                                                    let tag = match item.kind {
                                                        ItemKind::Text => "TXT",
                                                        ItemKind::Link => "URL",
                                                        ItemKind::Image => "IMG",
                                                        ItemKind::File => "DOC",
                                                    };
                                                    Frame::new()
                                                        .fill(RAISED)
                                                        .stroke(Stroke::new(1.0_f32, HAIRLINE))
                                                        .corner_radius(CornerRadius::same(6))
                                                        .show(ui, |ui| {
                                                            ui.allocate_ui_with_layout(
                                                                Vec2::new(34.0, 26.0),
                                                                Layout::centered_and_justified(
                                                                    egui::Direction::LeftToRight,
                                                                ),
                                                                |ui| {
                                                                    ui.label(
                                                                        RichText::new(tag)
                                                                            .size(10.0)
                                                                            .monospace()
                                                                            .color(TEXT_MUTED),
                                                                    );
                                                                },
                                                            );
                                                        });

                                                    ui.add_space(4.0);

                                                    // Title + Meta
                                                    let reserved_right = if is_hovered { 86.0 } else { 64.0 };
                                                    let text_w = (ui.available_width() - reserved_right).max(76.0);
                                                    ui.allocate_ui(Vec2::new(text_w, 34.0), |ui| {
                                                        ui.vertical(|ui| {
                                                            ui.spacing_mut().item_spacing.y = 2.0;
                                                            let full = item
                                                                .file_name
                                                                .as_deref()
                                                                .unwrap_or(&item.content);
                                                            let max_chars = if is_hovered { 28 } else { 32 };
                                                            let mut short: String =
                                                                full.chars().take(max_chars).collect();
                                                            if full.chars().count() > max_chars {
                                                                short.push('…');
                                                            }
                                                            ui.label(
                                                                RichText::new(short)
                                                                    .size(13.0)
                                                                    .color(TEXT_PRIMARY),
                                                            )
                                                            .on_hover_text(full);

                                                            let origin = if item.source == ItemSource::Pc {
                                                                "PC"
                                                            } else {
                                                                "iOS"
                                                            };
                                                            let age = format_age(item.created_at_ms);
                                                            let meta = match item.size_bytes {
                                                                Some(sz) => format!(
                                                                    "{origin} · {} · {age}",
                                                                    format_bytes(sz)
                                                                ),
                                                                None => format!("{origin} · {age}"),
                                                            };
                                                            ui.label(
                                                                RichText::new(meta)
                                                                    .size(11.0)
                                                                    .monospace()
                                                                    .color(TEXT_MUTED),
                                                            );
                                                        });
                                                    });

                                                    // Hover-only compact delete + Action button
                                                    ui.with_layout(
                                                        Layout::right_to_left(Align::Center),
                                                        |ui| {
                                                            if is_hovered {
                                                                let del_btn = egui::Button::new(
                                                                    RichText::new("×")
                                                                        .size(13.0)
                                                                        .color(TEXT_MUTED),
                                                                )
                                                                .fill(Color32::TRANSPARENT)
                                                                .stroke(Stroke::NONE)
                                                                .min_size(Vec2::new(20.0, 24.0));
                                                                if ui
                                                                    .add(del_btn)
                                                                    .on_hover_text("Delete")
                                                                    .clicked()
                                                                {
                                                                    delete_clicked = true;
                                                                }
                                                            }

                                                            match item.kind {
                                                                ItemKind::Link => {
                                                                    if quiet_button(ui, "Open", 26.0)
                                                                        .clicked()
                                                                    {
                                                                        open_with_shell(&item.content);
                                                                        self.set_toast("Opened");
                                                                    }
                                                                }
                                                                ItemKind::Image | ItemKind::File => {
                                                                    if quiet_button(ui, "Open", 26.0)
                                                                        .clicked()
                                                                    {
                                                                        open_with_shell(
                                                                            &self
                                                                                .state
                                                                                .received_dir()
                                                                                .to_string_lossy(),
                                                                        );
                                                                    }
                                                                }
                                                                ItemKind::Text => {
                                                                    if quiet_button(ui, "Copy", 26.0)
                                                                        .clicked()
                                                                    {
                                                                        ctx.copy_text(
                                                                            item.content.clone(),
                                                                        );
                                                                        self.set_toast("Copied");
                                                                    }
                                                                }
                                                            }
                                                        },
                                                    );
                                                });
                                            })
                                            .response;

                                        ui.ctx().data_mut(|d| d.insert_temp(row_id, row_resp.rect));

                                        if delete_clicked {
                                            self.rt.block_on(self.state.delete_item(&item.id));
                                            self.set_toast("Deleted");
                                        }

                                        if idx + 1 < group_items.len() {
                                            let r = row_resp.rect;
                                            ui.painter().hline(
                                                (r.left() + 12.0)..=(r.right() - 12.0),
                                                r.bottom(),
                                                Stroke::new(1.0_f32, HAIRLINE),
                                            );
                                        }
                                    }
                                }
                            });
                    });
            });

        // Drag-over overlay
        if hovering_files {
            egui::Area::new(egui::Id::new("drop_overlay"))
                .fixed_pos(egui::Pos2::ZERO)
                .order(egui::Order::Foreground)
                .show(ctx, |ui| {
                    let screen = ctx.screen_rect();
                    let inset = screen.shrink(12.0);
                    ui.painter()
                        .rect_filled(screen, 0.0, Color32::from_rgba_unmultiplied(20, 20, 21, 220));
                    ui.painter().rect_stroke(
                        inset,
                        CornerRadius::same(14),
                        Stroke::new(1.5_f32, HAIRLINE_STRONG),
                        egui::StrokeKind::Inside,
                    );
                    ui.painter().text(
                        screen.center(),
                        Align2::CENTER_CENTER,
                        "Drop file or image to send to iPhone",
                        egui::FontId::proportional(14.0),
                        TEXT_PRIMARY,
                    );
                });
        }

        // Floating toast pill (no layout shift)
        if let Some((msg, until)) = &self.toast {
            if Instant::now() < *until {
                egui::Area::new(egui::Id::new("toast_pill"))
                    .anchor(Align2::CENTER_BOTTOM, Vec2::new(0.0, -20.0))
                    .order(egui::Order::Foreground)
                    .show(ctx, |ui| {
                        Frame::new()
                            .fill(RAISED)
                            .stroke(Stroke::new(1.0_f32, HAIRLINE_STRONG))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::symmetric(14, 8))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    let (rect, _) =
                                        ui.allocate_exact_size(Vec2::splat(7.0), Sense::hover());
                                    ui.painter().circle_filled(rect.center(), 3.5, GREEN);
                                    ui.label(RichText::new(msg).size(12.0).color(TEXT_PRIMARY));
                                });
                            });
                    });
            } else {
                self.toast = None;
            }
        }
    }
}

pub fn run_native_miniplayer(state: Arc<AppState>, rt: tokio::runtime::Handle) -> Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("PCBridge")
            .with_inner_size([390.0, 268.0])
            .with_min_inner_size([350.0, 256.0])
            .with_resizable(true),
        ..Default::default()
    };

    eframe::run_native(
        "PCBridge",
        options,
        Box::new(move |cc| Ok(Box::new(PCBridgeApp::new(cc, state, rt)))),
    )
    .map_err(|e| anyhow::anyhow!("eframe error: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_qr_rgba_generates_square_dark_and_light_pixels() {
        let (size, rgba) = build_qr_rgba("192.168.1.4", 7878, "tok", "PLUG").unwrap();
        assert!(size >= 80);
        assert_eq!(rgba.len(), size * size * 4);
        assert!(rgba
            .chunks_exact(4)
            .any(|px| px == [0x14, 0x14, 0x15, 0xFF]));
        assert!(rgba
            .chunks_exact(4)
            .any(|px| px == [0xFF, 0xFF, 0xFF, 0xFF]));
    }

    #[test]
    fn category_matches_expected_item_kinds() {
        assert!(Category::All.matches(ItemKind::File));
        assert!(Category::Links.matches(ItemKind::Link));
        assert!(!Category::Links.matches(ItemKind::Text));
        assert!(Category::Images.matches(ItemKind::Image));
        assert!(Category::Docs.matches(ItemKind::File));
    }

    #[test]
    fn group_by_recency_splits_last_24h_and_older_dates() {
        let now_ms: i64 = 1_765_400_000_000; // 2025-12-10 ~20:53 UTC
        let mut recent = FeedItem::text(ItemSource::Pc, "fresh".into());
        recent.created_at_ms = now_ms - 3_600_000; // 1h ago
        let mut old1 = FeedItem::text(ItemSource::Pc, "day1".into());
        old1.created_at_ms = now_ms - 30 * 3_600_000; // 30h ago
        let mut old2 = FeedItem::text(ItemSource::Pc, "day2".into());
        old2.created_at_ms = now_ms - 72 * 3_600_000; // 3d ago

        let items = vec![&recent, &old1, &old2];
        let groups = group_by_recency(&items, now_ms);
        assert_eq!(groups.len(), 3);
        assert_eq!(groups[0].0, "Last 24 hours");
        assert_eq!(groups[0].1.len(), 1);
        assert_ne!(groups[1].0, "Last 24 hours");
        assert_ne!(groups[1].0, groups[2].0);
    }
}
