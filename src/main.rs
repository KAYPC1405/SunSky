#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod config;
mod converter;
mod platform;

use chrono::Local;
use config::{load_config, save_config, AppConfig, ShelfItem, TaskItem};
use converter::{convert_file_sync, get_file_info, FileMeta};
use eframe::egui::{
    self, Align, Color32, ColorImage, CornerRadius, FontId, Layout, Margin, Rect, RichText,
    ScrollArea, Sense, Stroke, TextureHandle, Vec2, ViewportCommand,
};
use platform::{self as media, open_path, reveal_in_explorer, MediaInfo};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::time::{Duration, Instant};
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

const BG_BASE: (u8, u8, u8) = (0x11, 0x13, 0x18);
const BORDER_COLOR: Color32 = Color32::from_rgb(0x2A, 0x2F, 0x3A);
const ACCENT: Color32 = Color32::from_rgb(0x38, 0xBD, 0xF8);
const CRIMSON: Color32 = Color32::from_rgb(0xE1, 0x1D, 0x48);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Shelf,
    Tasks,
    Media,
    Pomodoro,
    Convert,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SettingsTab {
    General,
    Modules,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PomodoroMode {
    Focus,
    Short,
    Long,
}

struct ConvertResult {
    result: Result<String, String>,
}

struct SunSkyApp {
    config: AppConfig,
    expanded: bool,
    visible: bool,
    active_tab: Tab,
    settings_tab: SettingsTab,

    // Smooth animation & hover tracking
    last_window_size: Vec2,
    anim_progress: f32,
    last_frame_time: Instant,
    hover_leave_at: Option<Instant>,

    // Media shared state
    media_state: Arc<Mutex<MediaInfo>>,
    media_enabled_flag: Arc<AtomicBool>,
    media_tex: Option<(String, TextureHandle)>,
    seek_drag_ratio: Option<f32>,

    // Tasks input
    task_input: String,

    // Pomodoro
    pomo_mode: PomodoroMode,
    pomo_seconds_left: u32,
    pomo_running: bool,
    pomo_completed: bool,
    pomo_last_tick: Instant,

    // Converter
    conv_path: Option<String>,
    conv_meta: Option<FileMeta>,
    conv_target: String,
    conv_quality: u8,
    conv_running: bool,
    conv_result_slot: Arc<Mutex<Option<ConvertResult>>>,
    conv_output: Option<String>,
    conv_error: Option<String>,

    // Settings
    confirm_reset: bool,

    // Tray
    _tray: Option<TrayIcon>,
    tray_show_id: Option<tray_icon::menu::MenuId>,
    tray_pin_id: Option<tray_icon::menu::MenuId>,
    tray_settings_id: Option<tray_icon::menu::MenuId>,
    tray_quit_id: Option<tray_icon::menu::MenuId>,
}

impl SunSkyApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let config = load_config();
        let media_state = Arc::new(Mutex::new(MediaInfo::default()));
        let media_enabled_flag = Arc::new(AtomicBool::new(config.media_enabled));

        // Lightweight background GSMTC polling thread
        let state_clone = Arc::clone(&media_state);
        let enabled_clone = Arc::clone(&media_enabled_flag);
        let ctx_clone = cc.egui_ctx.clone();
        std::thread::spawn(move || {
            let mut last = MediaInfo::default();
            loop {
                if !enabled_clone.load(Ordering::Relaxed) {
                    if last.has_media {
                        last = MediaInfo::default();
                        if let Ok(mut g) = state_clone.lock() {
                            *g = last.clone();
                        }
                        ctx_clone.request_repaint();
                    }
                    std::thread::sleep(Duration::from_millis(1500));
                    continue;
                }
                let current = media::get_current_media();
                if current != last {
                    last = current.clone();
                    if let Ok(mut g) = state_clone.lock() {
                        *g = current;
                    }
                    ctx_clone.request_repaint();
                }
                std::thread::sleep(Duration::from_millis(1000));
            }
        });

        // System tray setup
        let (tray, show_id, pin_id, settings_id, quit_id) = build_tray();

        // Dark visuals
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = Color32::TRANSPARENT;
        visuals.window_fill = Color32::TRANSPARENT;
        cc.egui_ctx.set_visuals(visuals);

        let pomo_seconds_left = config.pomodoro_focus_min.clamp(1, 180) * 60;

        Self {
            config,
            expanded: false,
            visible: true,
            active_tab: Tab::Media,
            settings_tab: SettingsTab::General,
            last_window_size: Vec2::ZERO,
            anim_progress: 0.0,
            last_frame_time: Instant::now(),
            hover_leave_at: None,
            media_state,
            media_enabled_flag,
            media_tex: None,
            seek_drag_ratio: None,
            task_input: String::new(),
            pomo_mode: PomodoroMode::Focus,
            pomo_seconds_left,
            pomo_running: false,
            pomo_completed: false,
            pomo_last_tick: Instant::now(),
            conv_path: None,
            conv_meta: None,
            conv_target: String::new(),
            conv_quality: 85,
            conv_running: false,
            conv_result_slot: Arc::new(Mutex::new(None)),
            conv_output: None,
            conv_error: None,
            confirm_reset: false,
            _tray: tray,
            tray_show_id: show_id,
            tray_pin_id: pin_id,
            tray_settings_id: settings_id,
            tray_quit_id: quit_id,
        }
    }

    fn enabled_tabs(&self) -> Vec<(Tab, &'static str)> {
        let mut list = vec![(Tab::Shelf, "Shelf"), (Tab::Tasks, "Tasks")];
        if self.config.media_enabled {
            list.push((Tab::Media, "Media"));
        }
        if self.config.pomodoro_enabled {
            list.push((Tab::Pomodoro, "Pomodoro"));
        }
        if self.config.converter_enabled {
            list.push((Tab::Convert, "Convert"));
        }
        list
    }

    fn ease_out_cubic(t: f32) -> f32 {
        1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
    }

    fn collapsed_size(&self, media: &MediaInfo) -> Vec2 {
        let scale = (self.config.scale_percent as f32 / 100.0).clamp(0.7, 1.5);
        let (w, h) = if self.pomo_running && self.config.pomodoro_enabled {
            (126.0, 38.0)
        } else if self.config.media_enabled && media.has_media && media.is_playing {
            (196.0, 38.0)
        } else {
            (120.0, 38.0)
        };
        Vec2::new(w * scale + 8.0, h * scale + 8.0)
    }

    fn expanded_size(&self) -> Vec2 {
        let scale = (self.config.scale_percent as f32 / 100.0).clamp(0.7, 1.5);
        let (w, h) = if self.active_tab == Tab::Settings {
            (460.0, 276.0)
        } else {
            (420.0, 250.0)
        };
        Vec2::new(w * scale + 8.0, h * scale + 8.0)
    }

    fn target_size(&self, media: &MediaInfo) -> Vec2 {
        let c = self.collapsed_size(media);
        let e = self.expanded_size();
        let t = Self::ease_out_cubic(self.anim_progress);
        Vec2::new(egui::lerp(c.x..=e.x, t), egui::lerp(c.y..=e.y, t))
    }

    fn sync_viewport(&mut self, ctx: &egui::Context, desired: Vec2) {
        if (desired - self.last_window_size).length() > 1.0 {
            self.last_window_size = desired;
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(desired));
            if let Some(monitor_size) = ctx.input(|i| i.viewport().monitor_size) {
                let x = ((monitor_size.x - desired.x) * 0.5).max(0.0);
                let y = self.config.top_offset_px.max(0) as f32;
                ctx.send_viewport_cmd(ViewportCommand::OuterPosition(egui::pos2(x, y)));
            }
        }
    }

    fn handle_tray_events(&mut self, ctx: &egui::Context) {
        while let Ok(event) = TrayIconEvent::receiver().try_recv() {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                self.visible = !self.visible;
                ctx.send_viewport_cmd(ViewportCommand::Visible(self.visible));
                ctx.request_repaint();
            }
        }

        while let Ok(event) = MenuEvent::receiver().try_recv() {
            if self.tray_show_id.as_ref() == Some(&event.id) {
                self.visible = !self.visible;
                ctx.send_viewport_cmd(ViewportCommand::Visible(self.visible));
                ctx.request_repaint();
            } else if self.tray_pin_id.as_ref() == Some(&event.id) {
                self.config.always_on_top = !self.config.always_on_top;
                let level = if self.config.always_on_top {
                    egui::WindowLevel::AlwaysOnTop
                } else {
                    egui::WindowLevel::Normal
                };
                ctx.send_viewport_cmd(ViewportCommand::WindowLevel(level));
                save_config(&self.config);
                ctx.request_repaint();
            } else if self.tray_settings_id.as_ref() == Some(&event.id) {
                self.visible = true;
                self.expanded = true;
                self.active_tab = Tab::Settings;
                ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                ctx.request_repaint();
            } else if self.tray_quit_id.as_ref() == Some(&event.id) {
                self._tray = None;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
    }

    fn load_dropped_file(&mut self, path: String) {
        match get_file_info(&path) {
            Ok(meta) => {
                self.conv_target = meta.supported_formats.first().cloned().unwrap_or_default();
                self.conv_meta = Some(meta);
                self.conv_path = Some(path);
                self.conv_output = None;
                self.conv_error = None;
            }
            Err(e) => {
                self.conv_error = Some(e);
            }
        }
    }

    fn pomo_mode_minutes(&self, mode: PomodoroMode) -> u32 {
        match mode {
            PomodoroMode::Focus => self.config.pomodoro_focus_min,
            PomodoroMode::Short => self.config.pomodoro_short_min,
            PomodoroMode::Long => self.config.pomodoro_long_min,
        }
        .clamp(1, 180)
    }

    fn update_thumbnail_texture(&mut self, ctx: &egui::Context, media: &MediaInfo) {
        let key = format!("{}|{}|{}", media.title, media.artist, media.source_app);
        if self.media_tex.as_ref().map(|(k, _)| k) == Some(&key) {
            return;
        }
        let Some(bytes) = &media.thumbnail_bytes else {
            self.media_tex = None;
            return;
        };
        if let Ok(img) = image::load_from_memory(bytes) {
            let rgba = img.thumbnail(128, 128).to_rgba8();
            let size = [rgba.width() as usize, rgba.height() as usize];
            let color_img = ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
            let tex = ctx.load_texture("media-thumb", color_img, egui::TextureOptions::LINEAR);
            self.media_tex = Some((key, tex));
        } else {
            self.media_tex = None;
        }
    }
}

fn build_tray() -> (
    Option<TrayIcon>,
    Option<tray_icon::menu::MenuId>,
    Option<tray_icon::menu::MenuId>,
    Option<tray_icon::menu::MenuId>,
    Option<tray_icon::menu::MenuId>,
) {
    let menu = Menu::new();
    let show_item = MenuItem::new("Show / Hide Island", true, None);
    let pin_item = MenuItem::new("Pin / Unpin", true, None);
    let settings_item = MenuItem::new("Settings", true, None);
    let separator = PredefinedMenuItem::separator();
    let quit_item = MenuItem::new("Quit SunSky", true, None);
    let _ = menu.append(&show_item);
    let _ = menu.append(&pin_item);
    let _ = menu.append(&settings_item);
    let _ = menu.append(&separator);
    let _ = menu.append(&quit_item);

    let icon = load_tray_icon();
    let mut builder = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip("SunSky — Dynamic Island")
        .with_menu_on_left_click(false);
    if let Some(ic) = icon {
        builder = builder.with_icon(ic);
    }

    match builder.build() {
        Ok(tray) => (
            Some(tray),
            Some(show_item.id().clone()),
            Some(pin_item.id().clone()),
            Some(settings_item.id().clone()),
            Some(quit_item.id().clone()),
        ),
        Err(_) => (None, None, None, None, None),
    }
}

fn load_tray_icon() -> Option<Icon> {
    const ICON_BYTES: &[u8] = include_bytes!("../app-icon.png");
    let img = image::load_from_memory(ICON_BYTES).ok()?.resize_exact(
        32,
        32,
        image::imageops::FilterType::Lanczos3,
    );
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    Icon::from_rgba(rgba.into_raw(), w, h).ok()
}

fn format_mmss(total_sec: u64) -> String {
    let m = total_sec / 60;
    let s = total_sec % 60;
    format!("{m:02}:{s:02}")
}

fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.2} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

impl eframe::App for SunSkyApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // Drop tray icon cleanly so no ghost icon stays in Windows notification area
        self._tray = None;
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.handle_tray_events(ctx);

        // Poll background conversion result
        if self.conv_running {
            if let Ok(mut slot) = self.conv_result_slot.lock() {
                if let Some(res) = slot.take() {
                    self.conv_running = false;
                    match res.result {
                        Ok(out) => {
                            self.conv_output = Some(out);
                            self.conv_error = None;
                        }
                        Err(e) => {
                            self.conv_error = Some(e);
                        }
                    }
                }
            }
            ctx.request_repaint_after(Duration::from_millis(80));
        }

        // Handle dropped files from OS
        let dropped: Vec<String> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.as_ref().map(|p| p.to_string_lossy().to_string()))
                .collect()
        });
        if let Some(first) = dropped.into_iter().next() {
            if self.config.converter_enabled {
                self.expanded = true;
                self.active_tab = Tab::Convert;
                self.load_dropped_file(first);
            } else {
                let id = chrono::Utc::now().timestamp_millis() as u64;
                let name = std::path::Path::new(&first)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(&first)
                    .to_string();
                self.config.shelf.insert(0, ShelfItem { id, name, path: first });
                save_config(&self.config);
                self.expanded = true;
                self.active_tab = Tab::Shelf;
            }
        }

        // Pomodoro tick
        if self.pomo_running {
            if self.pomo_last_tick.elapsed() >= Duration::from_secs(1) {
                self.pomo_last_tick = Instant::now();
                if self.pomo_seconds_left > 1 {
                    self.pomo_seconds_left -= 1;
                } else {
                    self.pomo_seconds_left = 0;
                    self.pomo_running = false;
                    self.pomo_completed = true;
                }
            }
            ctx.request_repaint_after(Duration::from_millis(250));
        }

        let media = self
            .media_state
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        self.update_thumbnail_texture(ctx, &media);

        // Smooth animation progress (0.0 = collapsed, 1.0 = expanded)
        let now = Instant::now();
        let dt = (now - self.last_frame_time).as_secs_f32().min(0.05);
        self.last_frame_time = now;
        let target = if self.expanded { 1.0 } else { 0.0 };
        if self.config.eco_mode {
            self.anim_progress = target;
        } else {
            let speed = if self.expanded { 13.0 } else { 15.0 };
            self.anim_progress += (target - self.anim_progress) * (speed * dt).min(1.0);
            if (target - self.anim_progress).abs() > 0.004 {
                ctx.request_repaint();
            } else {
                self.anim_progress = target;
            }
        }

        let ease = Self::ease_out_cubic(self.anim_progress);
        let desired = self.target_size(&media);
        self.sync_viewport(ctx, desired);

        let alpha = ((self.config.opacity as f32 / 100.0) * 255.0).clamp(100.0, 255.0) as u8;
        let fill = Color32::from_rgba_unmultiplied(BG_BASE.0, BG_BASE.1, BG_BASE.2, alpha);
        let rounding_px = egui::lerp(19.0..=22.0, ease).round() as u8;
        let rounding = CornerRadius::same(rounding_px);
        let pad_x = egui::lerp(12.0..=10.0, ease).round() as i8;
        let pad_y = egui::lerp(6.0..=10.0, ease).round() as i8;

        let mut is_hovering_island = false;

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.inner_margin(Margin::same(4)))
            .show(ctx, |ui| {
                let frame = egui::Frame::NONE
                    .fill(fill)
                    .stroke(Stroke::new(1.0_f32, BORDER_COLOR))
                    .corner_radius(rounding)
                    .inner_margin(Margin::symmetric(pad_x, pad_y));

                let resp = frame.show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    if ease < 0.25 {
                        let pill_alpha = (1.0 - (ease / 0.25)).clamp(0.0, 1.0);
                        ui.multiply_opacity(pill_alpha);
                        self.render_collapsed(ui, &media);
                    } else {
                        let content_alpha = ((ease - 0.25) / 0.75).clamp(0.0, 1.0);
                        ui.multiply_opacity(content_alpha);
                        self.render_expanded(ui, &media);
                    }
                });

                // Detect mouse hovering inside the island rect
                let pointer_pos = ctx.input(|i| i.pointer.hover_pos());
                if let Some(pos) = pointer_pos {
                    if resp.response.rect.expand(4.0).contains(pos) {
                        is_hovering_island = true;
                    }
                }

                // Click pill to expand when collapsed
                if !self.expanded && self.anim_progress < 0.1 {
                    let click_resp =
                        ui.interact(resp.response.rect, ui.id().with("pill-click"), Sense::click());
                    if click_resp.clicked() {
                        self.expanded = true;
                        ctx.request_repaint();
                    }
                }
            });

        // Auto expand on hover, auto collapse after brief delay on leave
        if is_hovering_island {
            self.hover_leave_at = None;
            if !self.expanded {
                self.expanded = true;
                ctx.request_repaint();
            }
        } else if self.expanded && self.active_tab != Tab::Settings && self.seek_drag_ratio.is_none()
        {
            match self.hover_leave_at {
                None => {
                    self.hover_leave_at = Some(Instant::now());
                    ctx.request_repaint_after(Duration::from_millis(360));
                }
                Some(left_at) if left_at.elapsed() >= Duration::from_millis(350) => {
                    self.expanded = false;
                    self.hover_leave_at = None;
                    ctx.request_repaint();
                }
                Some(_) => {
                    ctx.request_repaint_after(Duration::from_millis(100));
                }
            }
        }

        // Keep clock updated once every 15s when idle (near 0% CPU)
        if !self.expanded && !self.pomo_running && !media.is_playing {
            ctx.request_repaint_after(Duration::from_secs(15));
        } else if media.is_playing && self.expanded && self.active_tab == Tab::Media {
            ctx.request_repaint_after(Duration::from_millis(500));
        }
    }
}

impl SunSkyApp {
    fn render_collapsed(&self, ui: &mut egui::Ui, media: &MediaInfo) {
        ui.horizontal_centered(|ui| {
            if self.pomo_running && self.config.pomodoro_enabled {
                ui.label(
                    RichText::new(format!("⏱ {}", format_mmss(self.pomo_seconds_left as u64)))
                        .size(12.0)
                        .color(Color32::from_rgb(0xFB, 0x71, 0x85)),
                );
            } else if self.config.media_enabled && media.has_media && media.is_playing {
                if let Some((_, tex)) = &self.media_tex {
                    ui.add(
                        egui::Image::new((tex.id(), Vec2::splat(20.0)))
                            .corner_radius(CornerRadius::same(10)),
                    );
                } else {
                    ui.label(RichText::new("♪").size(13.0).color(ACCENT));
                }
                let title = if media.title.is_empty() {
                    "Playing"
                } else {
                    &media.title
                };
                ui.add(
                    egui::Label::new(
                        RichText::new(title).size(11.5).color(Color32::from_white_alpha(230)),
                    )
                    .truncate(),
                );
            } else {
                let now_str = Local::now().format("%I:%M %p").to_string();
                ui.label(
                    RichText::new(now_str)
                        .size(12.0)
                        .color(Color32::from_white_alpha(240)),
                );
            }
        });
    }

    fn render_expanded(&mut self, ui: &mut egui::Ui, media: &MediaInfo) {
        // Strict 3-part header: scrollable tab strip + fixed Pin / Settings / Collapse
        ui.horizontal(|ui| {
            let right_controls_w = 88.0;
            let strip_w = (ui.available_width() - right_controls_w).max(60.0);

            ui.allocate_ui_with_layout(
                Vec2::new(strip_w, 24.0),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.set_max_width(strip_w);
                    let tabs = self.enabled_tabs();
                    let scroll_out = ScrollArea::horizontal()
                        .id_salt("header-tabs-scroll")
                        .max_width(strip_w)
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            for (tab, label) in tabs {
                                let active = self.active_tab == tab;
                                let btn = egui::Button::new(
                                    RichText::new(label).size(11.0).color(if active {
                                        Color32::WHITE
                                    } else {
                                        Color32::from_white_alpha(150)
                                    }),
                                )
                                .fill(if active {
                                    Color32::from_white_alpha(30)
                                } else {
                                    Color32::TRANSPARENT
                                })
                                .corner_radius(CornerRadius::same(12))
                                .min_size(Vec2::new(0.0, 22.0));
                                if ui.add(btn).clicked() {
                                    self.active_tab = tab;
                                }
                            }
                        });

                    // Allow mouse wheel to scroll tabs horizontally
                    if scroll_out.inner_rect.contains(
                        ui.input(|i| i.pointer.hover_pos().unwrap_or(egui::pos2(-1.0, -1.0))),
                    ) {
                        let delta = ui.input(|i| i.smooth_scroll_delta.y);
                        if delta.abs() > 0.1 {
                            let _ = scroll_out;
                        }
                    }
                },
            );

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                // Collapse button
                if ui
                    .add(
                        egui::Button::new(RichText::new("×").size(12.0))
                            .frame(false)
                            .min_size(Vec2::splat(22.0)),
                    )
                    .on_hover_text("Collapse")
                    .clicked()
                {
                    self.expanded = false;
                }
                // Settings (always visible)
                let is_set = self.active_tab == Tab::Settings;
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new("⚙")
                                .size(12.0)
                                .color(if is_set { Color32::WHITE } else { Color32::GRAY }),
                        )
                        .fill(if is_set {
                            Color32::from_white_alpha(28)
                        } else {
                            Color32::TRANSPARENT
                        })
                        .corner_radius(CornerRadius::same(11))
                        .min_size(Vec2::splat(22.0)),
                    )
                    .on_hover_text("Settings")
                    .clicked()
                {
                    self.active_tab = Tab::Settings;
                }
                // Pin (always visible)
                let pinned = self.config.always_on_top;
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new("📌")
                                .size(11.0)
                                .color(if pinned { ACCENT } else { Color32::GRAY }),
                        )
                        .fill(if pinned {
                            Color32::from_rgba_unmultiplied(0x38, 0xBD, 0xF8, 40)
                        } else {
                            Color32::TRANSPARENT
                        })
                        .corner_radius(CornerRadius::same(11))
                        .min_size(Vec2::splat(22.0)),
                    )
                    .on_hover_text(if pinned {
                        "Always on top: ON"
                    } else {
                        "Always on top: OFF"
                    })
                    .clicked()
                {
                    self.config.always_on_top = !self.config.always_on_top;
                    let level = if self.config.always_on_top {
                        egui::WindowLevel::AlwaysOnTop
                    } else {
                        egui::WindowLevel::Normal
                    };
                    ui.ctx().send_viewport_cmd(ViewportCommand::WindowLevel(level));
                    save_config(&self.config);
                }
            });
        });

        ui.separator();
        ui.add_space(2.0);

        match self.active_tab {
            Tab::Shelf => self.render_shelf(ui),
            Tab::Tasks => self.render_tasks(ui),
            Tab::Media => self.render_media(ui, media),
            Tab::Pomodoro => self.render_pomodoro(ui),
            Tab::Convert => self.render_converter(ui),
            Tab::Settings => self.render_settings(ui),
        }
    }

    fn render_shelf(&mut self, ui: &mut egui::Ui) {
        if ui.button("➕ Add file to shelf...").clicked() {
            if let Some(path) = rfd::FileDialog::new().pick_file() {
                let p = path.to_string_lossy().to_string();
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(&p)
                    .to_string();
                let id = chrono::Utc::now().timestamp_millis() as u64;
                self.config.shelf.insert(0, ShelfItem { id, name, path: p });
                save_config(&self.config);
            }
        }
        ui.add_space(4.0);
        ScrollArea::vertical().max_height(155.0).show(ui, |ui| {
            if self.config.shelf.is_empty() {
                ui.label(
                    RichText::new("Drop files onto SunSky or click Add above")
                        .size(11.0)
                        .color(Color32::from_white_alpha(100)),
                );
            }
            let mut remove_id = None;
            for item in &self.config.shelf {
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(RichText::new(&item.name).size(11.5))
                                .frame(false),
                        )
                        .clicked()
                    {
                        open_path(&item.path);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.small_button("×").clicked() {
                            remove_id = Some(item.id);
                        }
                    });
                });
            }
            if let Some(id) = remove_id {
                self.config.shelf.retain(|x| x.id != id);
                save_config(&self.config);
            }
        });
    }

    fn render_tasks(&mut self, ui: &mut egui::Ui) {
        let done_count = self.config.tasks.iter().filter(|t| t.done).count();
        ui.horizontal(|ui| {
            ui.label(RichText::new("Today's Tasks").size(11.0).color(Color32::GRAY));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("{done_count}/{} Completed", self.config.tasks.len()))
                        .size(10.5)
                        .color(Color32::from_white_alpha(180)),
                );
            });
        });

        ui.horizontal(|ui| {
            let enter = ui
                .add(
                    egui::TextEdit::singleline(&mut self.task_input)
                        .hint_text("Add a task...")
                        .desired_width(ui.available_width() - 48.0),
                )
                .lost_focus()
                && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (ui.button("Add").clicked() || enter) && !self.task_input.trim().is_empty() {
                let id = chrono::Utc::now().timestamp_millis() as u64;
                self.config.tasks.insert(
                    0,
                    TaskItem {
                        id,
                        text: self.task_input.trim().to_string(),
                        done: false,
                    },
                );
                self.task_input.clear();
                save_config(&self.config);
            }
        });

        ui.add_space(4.0);
        ScrollArea::vertical().max_height(130.0).show(ui, |ui| {
            let mut changed = false;
            let mut remove_id = None;
            for task in &mut self.config.tasks {
                ui.horizontal(|ui| {
                    if ui.checkbox(&mut task.done, "").changed() {
                        changed = true;
                    }
                    let txt = if task.done {
                        RichText::new(&task.text)
                            .strikethrough()
                            .color(Color32::from_white_alpha(100))
                    } else {
                        RichText::new(&task.text).color(Color32::from_white_alpha(230))
                    };
                    ui.label(txt.size(11.5));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.small_button("×").clicked() {
                            remove_id = Some(task.id);
                        }
                    });
                });
            }
            if let Some(id) = remove_id {
                self.config.tasks.retain(|t| t.id != id);
                changed = true;
            }
            if changed {
                save_config(&self.config);
            }
        });
    }

    fn render_media(&mut self, ui: &mut egui::Ui, media: &MediaInfo) {
        if !media.has_media {
            ui.centered_and_justified(|ui| {
                ui.label(
                    RichText::new("No media playing")
                        .size(12.0)
                        .color(Color32::from_white_alpha(130)),
                );
            });
            return;
        }

        ui.horizontal(|ui| {
            if let Some((_, tex)) = &self.media_tex {
                ui.add(
                    egui::Image::new((tex.id(), Vec2::splat(52.0)))
                        .corner_radius(CornerRadius::same(10)),
                );
            } else {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(52.0), Sense::hover());
                ui.painter()
                    .rect_filled(rect, CornerRadius::same(10), Color32::from_rgb(0x22, 0x26, 0x30));
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    "♪",
                    FontId::proportional(22.0),
                    Color32::WHITE,
                );
            }
            ui.vertical(|ui| {
                ui.add(
                    egui::Label::new(
                        RichText::new(if media.title.is_empty() {
                            "Untitled"
                        } else {
                            &media.title
                        })
                        .size(13.0)
                        .strong()
                        .color(Color32::WHITE),
                    )
                    .truncate(),
                );
                let sub = if !media.artist.is_empty() {
                    &media.artist
                } else {
                    media.album_title.as_deref().unwrap_or("Unknown artist")
                };
                ui.add(
                    egui::Label::new(RichText::new(sub).size(11.0).color(Color32::GRAY)).truncate(),
                );
                if !media.source_app.is_empty() {
                    let app_name = media.source_app.split('!').last().unwrap_or(&media.source_app);
                    ui.label(
                        RichText::new(app_name)
                            .size(9.5)
                            .color(Color32::from_white_alpha(110)),
                    );
                }
            });
        });

        ui.add_space(6.0);

        // YouTube-style seek bar
        let bar_w = ui.available_width();
        let (bar_rect, bar_resp) =
            ui.allocate_exact_size(Vec2::new(bar_w, 12.0), Sense::click_and_drag());
        let ratio = if let Some(drag) = self.seek_drag_ratio {
            drag
        } else if media.duration_ms > 0 {
            (media.position_ms as f32 / media.duration_ms as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };

        let track = Rect::from_center_size(bar_rect.center(), Vec2::new(bar_w, 4.0));
        ui.painter()
            .rect_filled(track, CornerRadius::same(2), Color32::from_rgb(0x3A, 0x3A, 0x3D));
        let fill_rect = Rect::from_min_size(track.min, Vec2::new(bar_w * ratio, 4.0));
        ui.painter().rect_filled(fill_rect, CornerRadius::same(2), CRIMSON);
        if media.can_seek && media.duration_ms > 0 {
            let thumb_x = track.min.x + bar_w * ratio;
            let r = if bar_resp.hovered() || bar_resp.dragged() {
                6.0
            } else {
                4.5
            };
            ui.painter()
                .circle_filled(egui::pos2(thumb_x, track.center().y), r, CRIMSON);

            if bar_resp.dragged() {
                if let Some(pos) = bar_resp.interact_pointer_pos() {
                    self.seek_drag_ratio =
                        Some(((pos.x - track.min.x) / bar_w).clamp(0.0, 1.0));
                }
            }
            if bar_resp.drag_stopped() {
                if let Some(drag) = self.seek_drag_ratio.take() {
                    let target_ms = (drag as f64 * media.duration_ms as f64) as u64;
                    std::thread::spawn(move || media::seek(target_ms));
                }
            } else if bar_resp.clicked() {
                if let Some(pos) = bar_resp.interact_pointer_pos() {
                    let r = ((pos.x - track.min.x) / bar_w).clamp(0.0, 1.0);
                    let target_ms = (r as f64 * media.duration_ms as f64) as u64;
                    std::thread::spawn(move || media::seek(target_ms));
                }
            }
        }

        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format_mmss(media.position_ms / 1000))
                    .size(10.0)
                    .color(Color32::GRAY),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let dur = if media.duration_ms > 0 {
                    format_mmss(media.duration_ms / 1000)
                } else {
                    "--:--".to_string()
                };
                ui.label(RichText::new(dur).size(10.0).color(Color32::GRAY));
            });
        });

        ui.add_space(4.0);
        ui.allocate_ui_with_layout(
            Vec2::new(ui.available_width(), 34.0),
            Layout::centered_and_justified(egui::Direction::LeftToRight),
            |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 14.0;
                    if ui
                        .add(
                            egui::Button::new(RichText::new("⏮").size(14.0))
                                .frame(false)
                                .min_size(Vec2::splat(30.0)),
                        )
                        .clicked()
                    {
                        std::thread::spawn(media::previous);
                    }
                    let pp_label = if media.is_playing { "⏸" } else { "▶" };
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(pp_label).size(15.0).color(Color32::BLACK),
                            )
                            .fill(Color32::WHITE)
                            .corner_radius(CornerRadius::same(16))
                            .min_size(Vec2::splat(32.0)),
                        )
                        .clicked()
                    {
                        std::thread::spawn(media::play_pause);
                    }
                    if ui
                        .add(
                            egui::Button::new(RichText::new("⏭").size(14.0))
                                .frame(false)
                                .min_size(Vec2::splat(30.0)),
                        )
                        .clicked()
                    {
                        std::thread::spawn(media::next);
                    }
                });
            },
        );
    }

    fn render_pomodoro(&mut self, ui: &mut egui::Ui) {
        ui.vertical_centered(|ui| {
            // Hàng 1: Focus / Short / Long
            ui.columns(3, |cols| {
                let modes = [
                    (PomodoroMode::Focus, "Focus"),
                    (PomodoroMode::Short, "Short"),
                    (PomodoroMode::Long, "Long"),
                ];
                for (i, (m, label)) in modes.into_iter().enumerate() {
                    cols[i].vertical_centered(|ui| {
                        let active = self.pomo_mode == m;
                        if ui
                            .add_sized(
                                Vec2::new(ui.available_width() - 4.0, 22.0),
                                egui::Button::new(RichText::new(label).size(10.5))
                                    .fill(if active {
                                        Color32::from_white_alpha(32)
                                    } else {
                                        Color32::from_white_alpha(10)
                                    })
                                    .corner_radius(CornerRadius::same(11)),
                            )
                            .clicked()
                        {
                            self.pomo_running = false;
                            self.pomo_completed = false;
                            self.pomo_mode = m;
                            self.pomo_seconds_left = self.pomo_mode_minutes(m) * 60;
                        }
                    });
                }
            });

            ui.add_space(6.0);
            let color = if self.pomo_completed {
                Color32::from_rgb(0x34, 0xD3, 0x99)
            } else {
                Color32::WHITE
            };
            ui.label(
                RichText::new(format_mmss(self.pomo_seconds_left as u64))
                    .size(34.0)
                    .strong()
                    .color(color),
            );

            // Hàng 2: -10, -5, +5, +10
            ui.add_space(4.0);
            ui.columns(4, |cols| {
                for (i, delta) in [-10_i32, -5, 5, 10].into_iter().enumerate() {
                    cols[i].vertical_centered(|ui| {
                        let lbl = if delta > 0 {
                            format!("+{delta}")
                        } else {
                            delta.to_string()
                        };
                        if ui
                            .add_sized(
                                Vec2::new(ui.available_width() - 4.0, 22.0),
                                egui::Button::new(RichText::new(lbl).size(10.0))
                                    .corner_radius(CornerRadius::same(10)),
                            )
                            .clicked()
                        {
                            self.pomo_completed = false;
                            if self.pomo_running {
                                let next = (self.pomo_seconds_left as i32 + delta * 60)
                                    .clamp(60, 180 * 60) as u32;
                                self.pomo_seconds_left = next;
                            } else {
                                let cur = self.pomo_mode_minutes(self.pomo_mode) as i32;
                                let next = (cur + delta).clamp(1, 180) as u32;
                                self.pomo_seconds_left = next * 60;
                                match self.pomo_mode {
                                    PomodoroMode::Focus => self.config.pomodoro_focus_min = next,
                                    PomodoroMode::Short => self.config.pomodoro_short_min = next,
                                    PomodoroMode::Long => self.config.pomodoro_long_min = next,
                                }
                                save_config(&self.config);
                            }
                        }
                    });
                }
            });

            // Hàng 3: Start/Pause, Reset, Skip
            ui.add_space(6.0);
            ui.allocate_ui_with_layout(
                Vec2::new(ui.available_width(), 28.0),
                Layout::centered_and_justified(egui::Direction::LeftToRight),
                |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        let label = if self.pomo_running { "Pause" } else { "Start" };
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(label).size(11.5).color(Color32::BLACK),
                                )
                                .fill(Color32::WHITE)
                                .corner_radius(CornerRadius::same(14))
                                .min_size(Vec2::new(68.0, 26.0)),
                            )
                            .clicked()
                        {
                            if self.pomo_completed {
                                self.pomo_completed = false;
                                self.pomo_seconds_left = self.pomo_mode_minutes(self.pomo_mode) * 60;
                            }
                            self.pomo_running = !self.pomo_running;
                            self.pomo_last_tick = Instant::now();
                        }
                        if ui
                            .add(egui::Button::new("↻").min_size(Vec2::new(28.0, 26.0)))
                            .clicked()
                        {
                            self.pomo_running = false;
                            self.pomo_completed = false;
                            self.pomo_seconds_left = self.pomo_mode_minutes(self.pomo_mode) * 60;
                        }
                        if ui
                            .add(egui::Button::new("⏭").min_size(Vec2::new(28.0, 26.0)))
                            .clicked()
                        {
                            self.pomo_running = false;
                            self.pomo_completed = false;
                            self.pomo_mode = match self.pomo_mode {
                                PomodoroMode::Focus => PomodoroMode::Short,
                                PomodoroMode::Short => PomodoroMode::Long,
                                PomodoroMode::Long => PomodoroMode::Focus,
                            };
                            self.pomo_seconds_left = self.pomo_mode_minutes(self.pomo_mode) * 60;
                        }
                    });
                },
            );
        });
    }

    fn render_converter(&mut self, ui: &mut egui::Ui) {
        if let Some(meta) = self.conv_meta.clone() {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!(
                        "{}  ({} · {})",
                        meta.name,
                        meta.ext,
                        format_bytes(meta.size_bytes)
                    ))
                    .size(11.5)
                    .color(Color32::WHITE),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.small_button("×").clicked() {
                        self.conv_path = None;
                        self.conv_meta = None;
                        self.conv_output = None;
                        self.conv_error = None;
                    }
                });
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("To:").size(10.5).color(Color32::GRAY));
                for fmt in &meta.supported_formats {
                    let active = &self.conv_target == fmt;
                    if ui
                        .add(
                            egui::Button::new(RichText::new(fmt).size(10.5))
                                .fill(if active {
                                    ACCENT
                                } else {
                                    Color32::from_white_alpha(15)
                                })
                                .corner_radius(CornerRadius::same(10)),
                        )
                        .clicked()
                    {
                        self.conv_target = fmt.clone();
                        self.conv_output = None;
                    }
                }
            });
            if self.conv_target == "JPG" || self.conv_target == "WEBP" {
                ui.add(egui::Slider::new(&mut self.conv_quality, 10..=100).text("Quality"));
            }
            ui.add_space(4.0);
            if let Some(out) = self.conv_output.clone() {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Saved!")
                            .size(11.0)
                            .color(Color32::from_rgb(0x34, 0xD3, 0x99)),
                    );
                    if ui.button("Reveal in Explorer").clicked() {
                        reveal_in_explorer(&out);
                    }
                });
            } else {
                let label = if self.conv_running {
                    "Converting..."
                } else {
                    "Convert"
                };
                if ui
                    .add_enabled(
                        !self.conv_running && !self.conv_target.is_empty(),
                        egui::Button::new(label),
                    )
                    .clicked()
                {
                    if let Some(input_path) = self.conv_path.clone() {
                        let target = self.conv_target.clone();
                        let quality = self.conv_quality;
                        let slot = Arc::clone(&self.conv_result_slot);
                        self.conv_running = true;
                        self.conv_error = None;
                        std::thread::spawn(move || {
                            let res = convert_file_sync(&input_path, &target, quality);
                            if let Ok(mut g) = slot.lock() {
                                *g = Some(ConvertResult { result: res });
                            }
                        });
                    }
                }
            }
            if let Some(err) = &self.conv_error {
                ui.label(RichText::new(err).size(10.0).color(Color32::LIGHT_RED));
            }
        } else {
            ui.vertical_centered(|ui| {
                ui.add_space(24.0);
                ui.label(
                    RichText::new("Drop an image here to convert")
                        .size(12.0)
                        .color(Color32::from_white_alpha(170)),
                );
                ui.label(
                    RichText::new("PNG · JPG · WEBP · ICO · BMP")
                        .size(10.0)
                        .color(Color32::GRAY),
                );
                ui.add_space(8.0);
                if ui.button("Pick Image...").clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("Images", &["png", "jpg", "jpeg", "webp", "ico", "bmp"])
                        .pick_file()
                    {
                        self.load_dropped_file(path.to_string_lossy().to_string());
                    }
                }
            });
        }
    }

    fn render_settings(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if ui
                .selectable_label(self.settings_tab == SettingsTab::General, "General")
                .clicked()
            {
                self.settings_tab = SettingsTab::General;
            }
            if ui
                .selectable_label(
                    self.settings_tab == SettingsTab::Modules,
                    "Modules & Performance",
                )
                .clicked()
            {
                self.settings_tab = SettingsTab::Modules;
            }
        });
        ui.separator();

        ScrollArea::vertical().max_height(172.0).show(ui, |ui| {
            let mut changed = false;
            match self.settings_tab {
                SettingsTab::General => {
                    changed |= ui
                        .add(
                            egui::Slider::new(&mut self.config.top_offset_px, 0..=100)
                                .text("Top Offset (px)"),
                        )
                        .changed();
                    changed |= ui
                        .add(
                            egui::Slider::new(&mut self.config.scale_percent, 70..=150)
                                .text("Scale (%)"),
                        )
                        .changed();
                    changed |= ui
                        .add(
                            egui::Slider::new(&mut self.config.opacity, 40..=100)
                                .text("Opacity (%)"),
                        )
                        .changed();
                    if ui
                        .checkbox(&mut self.config.always_on_top, "Always on Top")
                        .changed()
                    {
                        let level = if self.config.always_on_top {
                            egui::WindowLevel::AlwaysOnTop
                        } else {
                            egui::WindowLevel::Normal
                        };
                        ui.ctx().send_viewport_cmd(ViewportCommand::WindowLevel(level));
                        changed = true;
                    }
                }
                SettingsTab::Modules => {
                    if ui
                        .checkbox(&mut self.config.media_enabled, "Media Player (GSMTC)")
                        .changed()
                    {
                        self.media_enabled_flag
                            .store(self.config.media_enabled, Ordering::Relaxed);
                        changed = true;
                    }
                    changed |= ui
                        .checkbox(&mut self.config.pomodoro_enabled, "Pomodoro Timer")
                        .changed();
                    changed |= ui
                        .checkbox(&mut self.config.converter_enabled, "File Converter")
                        .changed();
                    changed |= ui
                        .checkbox(&mut self.config.eco_mode, "Eco / Low-Resource Mode")
                        .changed();

                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if self.confirm_reset {
                            ui.label(RichText::new("Reset all?").size(10.5).color(Color32::YELLOW));
                            if ui.small_button("Confirm").clicked() {
                                self.config = AppConfig::default();
                                self.media_enabled_flag.store(true, Ordering::Relaxed);
                                self.confirm_reset = false;
                                changed = true;
                            }
                            if ui.small_button("Cancel").clicked() {
                                self.confirm_reset = false;
                            }
                        } else if ui.button("Reset to Defaults").clicked() {
                            self.confirm_reset = true;
                        }
                        if ui.button("Quit App").clicked() {
                            ui.ctx().send_viewport_cmd(ViewportCommand::Close);
                        }
                    });
                }
            }
            if changed {
                save_config(&self.config);
            }
        });
    }
}

fn main() -> eframe::Result<()> {
    let cfg = load_config();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("SunSky")
            .with_inner_size([128.0, 46.0])
            .with_decorations(false)
            .with_transparent(true)
            .with_taskbar(false)
            .with_resizable(false)
            .with_always_on_top(),
        ..Default::default()
    };

    let _ = cfg;
    eframe::run_native(
        "SunSky",
        options,
        Box::new(|cc| Ok(Box::new(SunSkyApp::new(cc)))),
    )
}
