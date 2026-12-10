use crate::clipboard::{classify_text, is_image_extension};
use crate::mdns::detect_local_ipv4;
use crate::state::{AppState, FeedItem, ItemKind, ItemSource};
use crate::tray::{is_autostart_enabled, make_tray_icon, open_with_shell, set_autostart};
use anyhow::Result;
use eframe::egui::{self, Color32, ColorImage, CornerRadius, Margin, RichText, Stroke, TextureHandle, Vec2};
use qrcode::{Color as QrColor, QrCode};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

// Graphite neutral ramp (unslop direction)
const BG: Color32 = Color32::from_rgb(0x14, 0x14, 0x15);
const CARD: Color32 = Color32::from_rgb(0x19, 0x19, 0x1B);
const RAISED: Color32 = Color32::from_rgb(0x23, 0x23, 0x25);
const TEXT_PRIMARY: Color32 = Color32::from_rgb(0xED, 0xED, 0xED);
const TEXT_SECONDARY: Color32 = Color32::from_rgb(0xA1, 0xA1, 0xA6);
const TEXT_MUTED: Color32 = Color32::from_rgb(0x85, 0x85, 0x8B);
const HAIRLINE: Color32 = Color32::from_rgba_premultiplied(237, 237, 237, 20);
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
    let scale = 4usize;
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

struct TrayHandles {
    _tray: TrayIcon,
    id_open_ui: MenuId,
    id_pair: MenuId,
    id_auto_open: MenuId,
    id_open_dir: MenuId,
    id_autostart: MenuId,
    id_quit: MenuId,
    item_auto_open: CheckMenuItem,
    item_autostart: CheckMenuItem,
}

fn init_tray(state: &Arc<AppState>, rt: &tokio::runtime::Handle) -> Option<TrayHandles> {
    let menu = Menu::new();
    let item_open_ui = MenuItem::new("Open PCBridge", true, None);
    let item_pair = MenuItem::new("Pair iPhone (QR)", true, None);
    let initial_auto_open = rt.block_on(state.auto_open_links());
    let item_auto_open = CheckMenuItem::new("Auto-open Links", true, initial_auto_open, None);
    let item_open_dir = MenuItem::new("Open Received Folder", true, None);
    let item_autostart = CheckMenuItem::new("Start with Windows", true, is_autostart_enabled(), None);
    let item_quit = MenuItem::new("Quit PCBridge", true, None);

    menu.append(&item_open_ui).ok()?;
    menu.append(&item_pair).ok()?;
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

    Some(TrayHandles {
        _tray: tray,
        id_open_ui: item_open_ui.id().clone(),
        id_pair: item_pair.id().clone(),
        id_auto_open: item_auto_open.id().clone(),
        id_open_dir: item_open_dir.id().clone(),
        id_autostart: item_autostart.id().clone(),
        id_quit: item_quit.id().clone(),
        item_auto_open,
        item_autostart,
    })
}

struct PCBridgeApp {
    state: Arc<AppState>,
    rt: tokio::runtime::Handle,
    pc_name: String,
    lan_ip: String,
    category: Category,
    draft: String,
    show_qr: bool,
    qr_texture: Option<TextureHandle>,
    toast: Option<(String, Instant)>,
    tray: Option<TrayHandles>,
    should_quit: Arc<AtomicBool>,
}

impl PCBridgeApp {
    fn new(
        cc: &eframe::CreationContext<'_>,
        state: Arc<AppState>,
        rt: tokio::runtime::Handle,
    ) -> Self {
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = BG;
        visuals.window_fill = BG;
        visuals.extreme_bg_color = RAISED;
        visuals.widgets.noninteractive.bg_fill = CARD;
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, HAIRLINE);
        visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT_PRIMARY);
        visuals.widgets.inactive.bg_fill = RAISED;
        visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, HAIRLINE);
        visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT_PRIMARY);
        visuals.widgets.hovered.bg_fill = Color32::from_rgb(0x2C, 0x2C, 0x30);
        visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, HAIRLINE);
        visuals.widgets.active.bg_fill = Color32::from_rgb(0x32, 0x32, 0x36);
        visuals.selection.bg_fill = Color32::from_rgb(0x2C, 0x2C, 0x30);
        cc.egui_ctx.set_visuals(visuals);

        // Wake UI whenever a new feed item arrives over WS/clipboard
        let ctx_ws = cc.egui_ctx.clone();
        let mut rx = state.subscribe();
        rt.spawn(async move {
            while rx.recv().await.is_ok() {
                ctx_ws.request_repaint();
            }
        });

        let pc_name = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "PC".to_string());
        let lan_ip = detect_local_ipv4();
        let tray = init_tray(&state, &rt);

        let qr_texture = build_qr_rgba(&lan_ip, state.port(), state.token(), &pc_name).map(|(sz, rgba)| {
            let img = ColorImage::from_rgba_unmultiplied([sz, sz], &rgba);
            cc.egui_ctx.load_texture("pcbridge_qr", img, egui::TextureOptions::NEAREST)
        });

        Self {
            state,
            rt,
            pc_name,
            lan_ip,
            category: Category::All,
            draft: String::new(),
            show_qr: false,
            qr_texture,
            toast: None,
            tray,
            should_quit: Arc::new(AtomicBool::new(false)),
        }
    }

    fn set_toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now() + Duration::from_secs(2)));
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
            self.set_toast(if count == 1 {
                "Sent 1 file"
            } else {
                "Sent files"
            });
        }
    }

    fn poll_tray(&mut self, ctx: &egui::Context) {
        while let Ok(ev) = TrayIconEvent::receiver().try_recv() {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = ev
            {
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
        }

        let Some(tray) = &self.tray else { return };
        while let Ok(ev) = MenuEvent::receiver().try_recv() {
            if ev.id == tray.id_open_ui {
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            } else if ev.id == tray.id_pair {
                self.show_qr = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            } else if ev.id == tray.id_auto_open {
                let checked = tray.item_auto_open.is_checked();
                let st = self.state.clone();
                self.rt.spawn(async move {
                    let _ = st.set_auto_open_links(checked).await;
                });
            } else if ev.id == tray.id_open_dir {
                let _ = std::fs::create_dir_all(self.state.received_dir());
                open_with_shell(&self.state.received_dir().to_string_lossy());
            } else if ev.id == tray.id_autostart {
                let _ = set_autostart(tray.item_autostart.is_checked());
            } else if ev.id == tray.id_quit {
                self.should_quit.store(true, Ordering::SeqCst);
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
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

impl eframe::App for PCBridgeApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Keep tray responsive even when window is hidden/minimized
        ctx.request_repaint_after(Duration::from_millis(250));
        self.poll_tray(ctx);

        // Hide to tray on X button instead of exiting (unless Quit was clicked)
        if ctx.input(|i| i.viewport().close_requested()) && !self.should_quit.load(Ordering::SeqCst) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            return;
        }

        // Handle drag-and-drop files onto the native window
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
            .frame(egui::Frame::new().fill(BG).inner_margin(Margin::same(16)))
            .show(ctx, |ui| {
                // Header
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(RichText::new("PCBridge").size(16.0).strong().color(TEXT_PRIMARY));
                        ui.horizontal(|ui| {
                            let (rect, _) = ui.allocate_exact_size(Vec2::splat(8.0), egui::Sense::hover());
                            ui.painter().circle_filled(rect.center(), 4.0, GREEN);
                            ui.label(
                                RichText::new(format!("{} · {}", self.pc_name, self.state.port()))
                                    .size(12.0)
                                    .monospace()
                                    .color(TEXT_MUTED),
                            );
                        });
                    });

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let pair_btn = egui::Button::new(
                            RichText::new(if self.show_qr { "Hide QR" } else { "Pair" })
                                .size(12.0)
                                .color(TEXT_PRIMARY),
                        )
                        .fill(if self.show_qr { RAISED } else { CARD })
                        .stroke(Stroke::new(1.0, HAIRLINE))
                        .corner_radius(CornerRadius::same(8))
                        .min_size(Vec2::new(60.0, 30.0));
                        if ui.add(pair_btn).clicked() {
                            self.show_qr = !self.show_qr;
                        }
                    });
                });

                ui.add_space(12.0);

                // Inline native QR drawer
                if self.show_qr {
                    egui::Frame::new()
                        .fill(CARD)
                        .stroke(Stroke::new(1.0, HAIRLINE))
                        .corner_radius(CornerRadius::same(14))
                        .inner_margin(Margin::same(12))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                if let Some(tex) = &self.qr_texture {
                                    egui::Frame::new()
                                        .fill(Color32::WHITE)
                                        .corner_radius(CornerRadius::same(10))
                                        .inner_margin(Margin::same(6))
                                        .show(ui, |ui| {
                                            ui.image((tex.id(), Vec2::splat(112.0)));
                                        });
                                }
                                ui.add_space(8.0);
                                ui.vertical(|ui| {
                                    ui.label(
                                        RichText::new("Scan in PCBridge on iPhone")
                                            .size(12.0)
                                            .color(TEXT_SECONDARY),
                                    );
                                    ui.add_space(4.0);
                                    ui.label(
                                        RichText::new(format!("{}:{}", self.lan_ip, self.state.port()))
                                            .size(12.0)
                                            .monospace()
                                            .color(TEXT_PRIMARY),
                                    );
                                    ui.add_space(8.0);
                                    ui.horizontal(|ui| {
                                        if ui.small_button("Copy URL").clicked() {
                                            ctx.copy_text(format!("http://{}:{}", self.lan_ip, self.state.port()));
                                            self.set_toast("Endpoint copied");
                                        }
                                        if ui.small_button("Copy token").clicked() {
                                            ctx.copy_text(self.state.token().to_string());
                                            self.set_toast("Token copied");
                                        }
                                    });
                                });
                            });
                        });
                    ui.add_space(12.0);
                }

                // Compose & Drop Dock
                egui::Frame::new()
                    .fill(CARD)
                    .stroke(Stroke::new(1.0, HAIRLINE))
                    .corner_radius(CornerRadius::same(14))
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let resp = ui.add_sized(
                                [ui.available_width() - 68.0, 34.0],
                                egui::TextEdit::singleline(&mut self.draft)
                                    .hint_text("Send text or link"),
                            );
                            if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                self.push_draft();
                            }
                            let send_btn = egui::Button::new(
                                RichText::new("Send").size(13.0).color(BG),
                            )
                            .fill(TEXT_PRIMARY)
                            .corner_radius(CornerRadius::same(8))
                            .min_size(Vec2::new(60.0, 34.0));
                            if ui.add(send_btn).clicked() {
                                self.push_draft();
                            }
                        });
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Drop files here or Ctrl+C anywhere")
                                    .size(12.0)
                                    .color(TEXT_MUTED),
                            );
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.small_button("File").clicked() {
                                    if let Some(files) = rfd::FileDialog::new().pick_files() {
                                        self.push_files(files);
                                    }
                                }
                            });
                        });
                    });

                ui.add_space(12.0);

                // Category Tabs
                let visible: Vec<&FeedItem> = items
                    .iter()
                    .filter(|it| self.category.matches(it.kind))
                    .collect();

                ui.horizontal(|ui| {
                    ui.label(RichText::new("Recent").size(12.0).color(TEXT_SECONDARY));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(visible.len().to_string())
                                .size(12.0)
                                .monospace()
                                .color(TEXT_MUTED),
                        );
                    });
                });
                ui.add_space(6.0);

                egui::Frame::new()
                    .fill(CARD)
                    .stroke(Stroke::new(1.0, HAIRLINE))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::same(4))
                    .show(ui, |ui| {
                        ui.columns(5, |cols| {
                            for (i, cat) in Category::ALL.iter().enumerate() {
                                let count = items.iter().filter(|it| cat.matches(it.kind)).count();
                                let label = if *cat != Category::All && count > 0 {
                                    format!("{} {}", cat.label(), count)
                                } else {
                                    cat.label().to_string()
                                };
                                let selected = self.category == *cat;
                                let btn = egui::Button::new(
                                    RichText::new(label)
                                        .size(11.5)
                                        .color(if selected { TEXT_PRIMARY } else { TEXT_MUTED }),
                                )
                                .fill(if selected { RAISED } else { Color32::TRANSPARENT })
                                .stroke(if selected {
                                    Stroke::new(1.0, HAIRLINE)
                                } else {
                                    Stroke::NONE
                                })
                                .corner_radius(CornerRadius::same(6))
                                .min_size(Vec2::new(cols[i].available_width(), 28.0));
                                if cols[i].add(btn).clicked() {
                                    self.category = *cat;
                                }
                            }
                        });
                    });

                ui.add_space(8.0);

                // Feed List
                egui::Frame::new()
                    .fill(CARD)
                    .stroke(Stroke::new(1.0, HAIRLINE))
                    .corner_radius(CornerRadius::same(14))
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                if visible.is_empty() {
                                    ui.add_space(16.0);
                                    ui.label(
                                        RichText::new(if items.is_empty() {
                                            "Copy anything on PC or send from iPhone to see it here."
                                        } else {
                                            "No items in this category yet."
                                        })
                                        .size(13.0)
                                        .color(TEXT_MUTED),
                                    );
                                    return;
                                }

                                for (idx, item) in visible.iter().enumerate() {
                                    ui.horizontal(|ui| {
                                        let tag = match item.kind {
                                            ItemKind::Text => "TXT",
                                            ItemKind::Link => "URL",
                                            ItemKind::Image => "IMG",
                                            ItemKind::File => "DOC",
                                        };
                                        ui.label(
                                            RichText::new(tag)
                                                .size(10.5)
                                                .monospace()
                                                .color(TEXT_MUTED),
                                        );
                                        ui.vertical(|ui| {
                                            let title = item.file_name.as_deref().unwrap_or(&item.content);
                                            let short: String = title.chars().take(34).collect();
                                            ui.label(RichText::new(short).size(13.0).color(TEXT_PRIMARY));
                                            let origin = if item.source == ItemSource::Pc { "PC" } else { "iOS" };
                                            let meta = match item.size_bytes {
                                                Some(sz) => format!("{origin} · {}", format_bytes(sz)),
                                                None => origin.to_string(),
                                            };
                                            ui.label(
                                                RichText::new(meta)
                                                    .size(11.0)
                                                    .monospace()
                                                    .color(TEXT_MUTED),
                                            );
                                        });
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            match item.kind {
                                                ItemKind::Link => {
                                                    if ui.small_button("Open").clicked() {
                                                        open_with_shell(&item.content);
                                                    }
                                                }
                                                ItemKind::Image | ItemKind::File => {
                                                    if ui.small_button("Folder").clicked() {
                                                        open_with_shell(&self.state.received_dir().to_string_lossy());
                                                    }
                                                }
                                                ItemKind::Text => {
                                                    if ui.small_button("Copy").clicked() {
                                                        ctx.copy_text(item.content.clone());
                                                        self.set_toast("Copied");
                                                    }
                                                }
                                            }
                                        });
                                    });
                                    if idx + 1 < visible.len() {
                                        ui.separator();
                                    }
                                }
                            });
                    });

                // Toast banner
                if let Some((msg, until)) = &self.toast {
                    if Instant::now() < *until {
                        ui.add_space(6.0);
                        ui.label(RichText::new(msg).size(12.0).color(GREEN));
                    } else {
                        self.toast = None;
                    }
                }
            });
    }
}

pub fn run_native_miniplayer(state: Arc<AppState>, rt: tokio::runtime::Handle) -> Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("PCBridge")
            .with_inner_size([380.0, 560.0])
            .with_min_inner_size([340.0, 440.0])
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
        assert!(rgba.chunks_exact(4).any(|px| px == [0x14, 0x14, 0x15, 0xFF]));
        assert!(rgba.chunks_exact(4).any(|px| px == [0xFF, 0xFF, 0xFF, 0xFF]));
    }

    #[test]
    fn category_matches_expected_item_kinds() {
        assert!(Category::All.matches(ItemKind::File));
        assert!(Category::Links.matches(ItemKind::Link));
        assert!(!Category::Links.matches(ItemKind::Text));
        assert!(Category::Images.matches(ItemKind::Image));
        assert!(Category::Docs.matches(ItemKind::File));
    }
}
