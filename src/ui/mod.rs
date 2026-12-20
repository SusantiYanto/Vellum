pub mod icons;
pub mod thumbnails;

use crate::config::{
    normalize_key, Config, Language, MultiMonitorMode, PlaybackOrder, ScaleMode, ShortcutsConfig,
    TransitionDirection, TransitionType,
};
use crate::daemon::tray::generate_vellum_icon_rgba;
use crate::hotkey_spec::{self, HotkeyAction};
use crate::i18n::Strings;
use crate::ipc::{self, DaemonStatus, IpcCommand, IpcResponse};
use crate::media::{self, is_video_extension};
use crate::playback::ffmpeg::is_ffmpeg_available;
use crate::platform::{self, AutoPauseReason, MonitorInfo};
use eframe::egui;
use egui::{
    Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Frame, Margin, Pos2,
    Rect, RichText, Sense, Stroke, Style, TextStyle, Ui, Vec2, Visuals,
};
use icons::{paint_icon, IconKind};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use thumbnails::ThumbnailCache;

const UI_SANS_BYTES: &[u8] = include_bytes!("../../assets/fonts/PlusJakartaSans-Medium.ttf");
const UI_MONO_BYTES: &[u8] = include_bytes!("../../assets/fonts/DMMono-Regular.ttf");

/// Neutral monochrome dark utility palette — exact 1:1 match with JustClock (Windows 11 Fluent / Swiss minimalist).
mod theme {
    use egui::Color32;

    pub const BG_WINDOW: Color32 = Color32::from_rgb(20, 20, 23);
    pub const BG_HEADER: Color32 = Color32::from_rgb(24, 24, 28);
    pub const BG_SURFACE: Color32 = Color32::from_rgb(28, 28, 33);
    pub const BG_WELL: Color32 = Color32::from_rgb(15, 15, 18);
    pub const BG_CONTROL: Color32 = Color32::from_rgb(38, 38, 44);
    pub const BG_CONTROL_HOVER: Color32 = Color32::from_rgb(49, 49, 57);

    pub const BORDER_HAIRLINE: Color32 = Color32::from_rgb(44, 44, 52);
    pub const BORDER_SUBTLE: Color32 = Color32::from_rgb(36, 36, 43);
    pub const BORDER_ACTIVE: Color32 = Color32::from_rgb(244, 244, 245);

    pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(244, 244, 246);
    pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(156, 156, 168);
    pub const TEXT_MUTED: Color32 = Color32::from_rgb(112, 112, 124);

    pub const ACCENT_FILL: Color32 = Color32::from_rgb(244, 244, 246);
    pub const ACCENT_INK: Color32 = Color32::from_rgb(18, 18, 20);
    pub const STATUS_LIVE: Color32 = Color32::from_rgb(52, 211, 153);

    pub const OCHRE: Color32 = Color32::from_rgb(230, 179, 86);
    pub const OCHRE_BG: Color32 = Color32::from_rgb(42, 36, 22);
    pub const CRIMSON: Color32 = Color32::from_rgb(232, 102, 102);
    pub const CRIMSON_BG: Color32 = Color32::from_rgb(48, 24, 26);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Library,
    Display,
    Video,
    Shortcuts,
    General,
    About,
}

impl Tab {
    const ALL: [Self; 6] = [
        Self::Library,
        Self::Display,
        Self::Video,
        Self::Shortcuts,
        Self::General,
        Self::About,
    ];

    fn short_label(self, s: Strings) -> String {
        match self {
            Self::Library => s.tab_library().to_string(),
            Self::Display => s.tab_display().to_string(),
            Self::Video => match s.lang {
                Language::English => "Video".to_string(),
                Language::Indonesian => "Video".to_string(),
            },
            Self::Shortcuts => s.tab_shortcuts().to_string(),
            Self::General => s.tab_general().to_string(),
            Self::About => s.tab_about().to_string(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MediaFilter {
    All,
    Favorites,
    Images,
    Videos,
}

pub fn run_settings_ui() -> Result<(), String> {
    let icon_rgba = generate_vellum_icon_rgba(64);
    let icon = egui::IconData {
        rgba: icon_rgba,
        width: 64,
        height: 64,
    };

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Vellum")
            .with_inner_size([1120.0, 720.0])
            .with_min_inner_size([860.0, 560.0])
            .with_drag_and_drop(true)
            .with_icon(icon),
        ..Default::default()
    };

    eframe::run_native(
        "Vellum",
        options,
        Box::new(|cc| {
            apply_studio_theme(&cc.egui_ctx);
            Ok(Box::new(VellumUiApp::new(cc.egui_ctx.clone())))
        }),
    )
    .map_err(|e| format!("Failed to start Vellum UI: {e}"))
}

fn install_studio_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::empty();
    fonts.font_data.insert(
        "ui_sans".to_owned(),
        Arc::new(FontData::from_static(UI_SANS_BYTES)),
    );
    fonts.font_data.insert(
        "ui_mono".to_owned(),
        Arc::new(FontData::from_static(UI_MONO_BYTES)),
    );
    fonts.families.insert(
        FontFamily::Proportional,
        vec!["ui_sans".to_owned(), "ui_mono".to_owned()],
    );
    fonts.families.insert(
        FontFamily::Monospace,
        vec!["ui_mono".to_owned(), "ui_sans".to_owned()],
    );
    ctx.set_fonts(fonts);
}

fn apply_studio_theme(ctx: &egui::Context) {
    install_studio_fonts(ctx);

    let mut style = Style::default();
    let mut visuals = Visuals::dark();

    visuals.dark_mode = true;
    visuals.override_text_color = Some(theme::TEXT_PRIMARY);
    visuals.panel_fill = theme::BG_WINDOW;
    visuals.window_fill = theme::BG_SURFACE;
    visuals.extreme_bg_color = Color32::from_rgb(16, 16, 18);
    visuals.faint_bg_color = theme::BG_HEADER;
    visuals.selection.bg_fill = Color32::from_rgba_unmultiplied(244, 244, 245, 36);
    visuals.selection.stroke = Stroke::new(1.0_f32, theme::BORDER_ACTIVE);
    visuals.window_stroke = Stroke::new(1.0_f32, theme::BORDER_HAIRLINE);
    visuals.window_corner_radius = CornerRadius::same(10);

    visuals.widgets.noninteractive.bg_fill = theme::BG_SURFACE;
    visuals.widgets.noninteractive.weak_bg_fill = theme::BG_HEADER;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, theme::BORDER_HAIRLINE);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, theme::TEXT_PRIMARY);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(7);

    visuals.widgets.inactive.bg_fill = theme::BG_CONTROL;
    visuals.widgets.inactive.weak_bg_fill = theme::BG_SURFACE;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, theme::BORDER_HAIRLINE);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, theme::TEXT_PRIMARY);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(7);

    visuals.widgets.hovered.bg_fill = theme::BG_CONTROL_HOVER;
    visuals.widgets.hovered.weak_bg_fill = theme::BG_CONTROL;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(92, 92, 102));
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, theme::TEXT_PRIMARY);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(7);

    visuals.widgets.active.bg_fill = Color32::from_rgb(62, 62, 70);
    visuals.widgets.active.weak_bg_fill = theme::BG_CONTROL_HOVER;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, theme::BORDER_ACTIVE);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, theme::TEXT_PRIMARY);
    visuals.widgets.active.corner_radius = CornerRadius::same(7);

    style.visuals = visuals;
    style.spacing.item_spacing = Vec2::new(8.0, 8.0);
    style.spacing.button_padding = Vec2::new(12.0, 6.0);
    style.spacing.window_margin = Margin::same(16);
    style.spacing.slider_width = 220.0;
    style.spacing.interact_size = Vec2::new(40.0, 26.0);

    style
        .text_styles
        .insert(TextStyle::Heading, FontId::proportional(16.0));
    style
        .text_styles
        .insert(TextStyle::Body, FontId::proportional(13.0));
    style
        .text_styles
        .insert(TextStyle::Button, FontId::proportional(12.5));
    style
        .text_styles
        .insert(TextStyle::Small, FontId::proportional(11.5));
    style
        .text_styles
        .insert(TextStyle::Monospace, FontId::monospace(12.0));

    ctx.set_style(style);
}

// ---------------------------------------------------------------------------
// JustClock-matched Swiss Monochrome UI primitives
// ---------------------------------------------------------------------------

fn primary_button(ui: &mut Ui, icon: Option<IconKind>, label: &str) -> egui::Response {
    let font = FontId::proportional(12.5);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font, theme::ACCENT_INK);
    let icon_space = if icon.is_some() { 17.0 } else { 0.0 };
    let desired = Vec2::new(galley.size().x + icon_space + 24.0, 30.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());

    let fill = if resp.hovered() {
        Color32::WHITE
    } else {
        theme::ACCENT_FILL
    };
    ui.painter()
        .rect_filled(rect, CornerRadius::same(7), fill);

    let mut x = rect.min.x + 11.0;
    if let Some(ic) = icon {
        let ir = Rect::from_center_size(Pos2::new(x + 6.0, rect.center().y), Vec2::splat(12.0));
        paint_icon(ui, ir, ic, theme::ACCENT_INK);
        x += 17.0;
    }
    ui.painter().galley(
        Pos2::new(x, rect.center().y - galley.size().y * 0.5),
        galley,
        theme::ACCENT_INK,
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn ghost_button(ui: &mut Ui, icon: Option<IconKind>, label: &str) -> egui::Response {
    styled_button(
        ui,
        icon,
        label,
        theme::BG_CONTROL,
        theme::BG_CONTROL_HOVER,
        theme::BORDER_HAIRLINE,
        Color32::from_rgb(92, 92, 102),
        theme::TEXT_PRIMARY,
        theme::TEXT_SECONDARY,
        30.0,
    )
}

fn active_toggle_button(
    ui: &mut Ui,
    icon: Option<IconKind>,
    label: &str,
    active: bool,
) -> egui::Response {
    if active {
        styled_button(
            ui,
            icon,
            label,
            theme::ACCENT_FILL,
            Color32::WHITE,
            theme::ACCENT_FILL,
            Color32::WHITE,
            theme::ACCENT_INK,
            theme::ACCENT_INK,
            30.0,
        )
    } else {
        ghost_button(ui, icon, label)
    }
}

fn danger_button(ui: &mut Ui, icon: Option<IconKind>, label: &str) -> egui::Response {
    styled_button(
        ui,
        icon,
        label,
        theme::CRIMSON_BG,
        Color32::from_rgb(68, 32, 35),
        theme::CRIMSON,
        theme::CRIMSON,
        Color32::from_rgb(255, 200, 200),
        theme::CRIMSON,
        28.0,
    )
}

#[allow(clippy::too_many_arguments)]
fn styled_button(
    ui: &mut Ui,
    icon: Option<IconKind>,
    label: &str,
    bg: Color32,
    bg_hover: Color32,
    border: Color32,
    border_hover: Color32,
    text_color: Color32,
    icon_color: Color32,
    height: f32,
) -> egui::Response {
    let font = FontId::proportional(12.5);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font, text_color);
    let icon_space = if icon.is_some() { 17.0 } else { 0.0 };
    let desired = Vec2::new(galley.size().x + icon_space + 22.0, height);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());

    let fill = if resp.hovered() { bg_hover } else { bg };
    let stroke_c = if resp.hovered() { border_hover } else { border };
    ui.painter()
        .rect_filled(rect, CornerRadius::same(7), fill);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(7),
        Stroke::new(1.0_f32, stroke_c),
        egui::StrokeKind::Inside,
    );

    let mut x = rect.min.x + 10.0;
    if let Some(ic) = icon {
        let ir = Rect::from_center_size(Pos2::new(x + 6.0, rect.center().y), Vec2::splat(12.0));
        paint_icon(ui, ir, ic, icon_color);
        x += 17.0;
    }
    ui.painter().galley(
        Pos2::new(x, rect.center().y - galley.size().y * 0.5),
        galley,
        text_color,
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn icon_button(
    ui: &mut Ui,
    icon: IconKind,
    box_size: f32,
    icon_size: f32,
    color: Color32,
    hover_bg: Color32,
    tooltip: &str,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(box_size), Sense::click());
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(6), hover_bg);
    }
    let ir = Rect::from_center_size(rect.center(), Vec2::splat(icon_size));
    let fg = if resp.hovered() {
        theme::TEXT_PRIMARY
    } else {
        color
    };
    paint_icon(ui, ir, icon, fg);
    resp.on_hover_text(tooltip)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Centered editorial settings column (identical to JustClock's calm centered cards).
fn centered_settings_container(ui: &mut Ui, body: impl FnOnce(&mut Ui)) {
    let avail = ui.available_width();
    let max_w = avail.min(820.0);
    let side_pad = ((avail - max_w) * 0.5).max(0.0);
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                if side_pad > 0.0 {
                    ui.add_space(side_pad);
                }
                ui.vertical(|ui| {
                    ui.set_width(max_w);
                    body(ui);
                    ui.add_space(16.0);
                });
            });
        });
}

fn section_card(ui: &mut Ui, title: &str, subtitle: Option<&str>, body: impl FnOnce(&mut Ui)) {
    Frame::new()
        .fill(theme::BG_SURFACE)
        .stroke(Stroke::new(1.0_f32, theme::BORDER_HAIRLINE))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(16))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(title)
                    .size(13.5)
                    .strong()
                    .color(theme::TEXT_PRIMARY),
            );
            if let Some(sub) = subtitle {
                ui.add_space(2.0);
                ui.label(RichText::new(sub).size(11.5).color(theme::TEXT_MUTED));
            }
            ui.add_space(12.0);
            body(ui);
        });
}

fn row_divider(ui: &mut Ui) {
    ui.add_space(6.0);
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 1.0), Sense::hover());
    ui.painter().line_segment(
        [
            Pos2::new(rect.left(), rect.center().y),
            Pos2::new(rect.right(), rect.center().y),
        ],
        Stroke::new(1.0_f32, theme::BORDER_SUBTLE),
    );
    ui.add_space(6.0);
}

/// Fixed-axis setting row (`148px` left label + right controls) matching JustClock's crisp alignment.
fn setting_row(ui: &mut Ui, label: &str, body: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            Vec2::new(148.0, 28.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_min_width(148.0);
                ui.label(RichText::new(label).size(12.5).color(theme::TEXT_SECONDARY));
            },
        );
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
            body(ui);
        });
    });
}

/// Unified recessed segmented control (exact JustClock pattern: BG_WELL + ACCENT_FILL active pill).
fn segmented_control<T: Copy + PartialEq>(
    ui: &mut Ui,
    current: T,
    options: &[(T, &str)],
    min_item_w: f32,
) -> Option<T> {
    let mut picked = None;
    Frame::new()
        .fill(theme::BG_WELL)
        .stroke(Stroke::new(1.0_f32, theme::BORDER_HAIRLINE))
        .corner_radius(CornerRadius::same(7))
        .inner_margin(Margin::same(3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                for &(val, label) in options {
                    let active = current == val;
                    let btn = egui::Button::new(
                        RichText::new(label)
                            .size(12.0)
                            .strong()
                            .color(if active {
                                theme::ACCENT_INK
                            } else {
                                theme::TEXT_SECONDARY
                            }),
                    )
                    .fill(if active {
                        theme::ACCENT_FILL
                    } else {
                        Color32::TRANSPARENT
                    })
                    .stroke(Stroke::NONE)
                    .corner_radius(CornerRadius::same(5))
                    .min_size(Vec2::new(min_item_w, 24.0));
                    if ui
                        .add(btn)
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                        && !active
                    {
                        picked = Some(val);
                    }
                }
            });
        });
    picked
}

/// Crisp vector pill toggle switch matching JustClock's exact geometry & monochrome styling.
fn toggle_switch(ui: &mut Ui, on: bool) -> bool {
    let (slot, resp) = ui.allocate_exact_size(Vec2::new(36.0, 26.0), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let rect = Rect::from_center_size(slot.center(), Vec2::new(36.0, 20.0));

    let track_bg = if on {
        theme::ACCENT_FILL
    } else if resp.hovered() {
        theme::BG_CONTROL_HOVER
    } else {
        theme::BG_CONTROL
    };
    let track_border = if on {
        theme::ACCENT_FILL
    } else if resp.hovered() {
        Color32::from_rgb(92, 92, 102)
    } else {
        theme::BORDER_HAIRLINE
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(10),
        track_bg,
        Stroke::new(1.0_f32, track_border),
        egui::StrokeKind::Inside,
    );

    let thumb_r = 7.0_f32;
    let thumb_x = if on {
        rect.right() - 10.0
    } else {
        rect.left() + 10.0
    };
    let thumb_color = if on {
        theme::ACCENT_INK
    } else {
        theme::TEXT_SECONDARY
    };
    ui.painter()
        .circle_filled(Pos2::new(thumb_x, rect.center().y), thumb_r, thumb_color);

    resp.clicked()
}

/// Full-width toggle row with title, optional subtitle, and flush-right monochrome pill switch.
fn behavior_toggle_row(
    ui: &mut Ui,
    title: &str,
    subtitle: Option<&str>,
    value: &mut bool,
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(RichText::new(title).size(12.5).color(theme::TEXT_PRIMARY));
            if let Some(sub) = subtitle {
                ui.label(RichText::new(sub).size(11.5).color(theme::TEXT_MUTED));
            }
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if toggle_switch(ui, *value) {
                *value = !*value;
                changed = true;
            }
        });
    });
    changed
}

fn render_keycaps(ui: &mut Ui, spec: &str, highlight: bool) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let parts: Vec<&str> = spec
            .split('+')
            .map(|p| p.trim())
            .filter(|p| !p.is_empty())
            .collect();
        if parts.is_empty() {
            ui.label(RichText::new("—").color(theme::TEXT_MUTED));
            return;
        }
        for (idx, part) in parts.iter().enumerate() {
            if idx > 0 {
                ui.label(RichText::new("+").size(11.0).color(theme::TEXT_MUTED));
            }
            let bg = if highlight {
                theme::ACCENT_FILL
            } else {
                theme::BG_CONTROL
            };
            let border = if highlight {
                theme::ACCENT_FILL
            } else {
                theme::BORDER_HAIRLINE
            };
            let fg = if highlight {
                theme::ACCENT_INK
            } else {
                theme::TEXT_PRIMARY
            };
            Frame::new()
                .fill(bg)
                .stroke(Stroke::new(1.0_f32, border))
                .corner_radius(CornerRadius::same(5))
                .inner_margin(Margin::symmetric(8, 3))
                .show(ui, |ui| {
                    ui.label(RichText::new(*part).monospace().size(11.5).color(fg));
                });
        }
    });
}

// ---------------------------------------------------------------------------
// Precision monochrome loading animations (Swiss / JustClock aesthetic)
// ---------------------------------------------------------------------------

/// Crisp monochrome arc spinner painted with vector segments.
fn paint_spinner(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    stroke_w: f32,
    color: Color32,
    time_secs: f64,
) {
    let track = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 34);
    painter.circle_stroke(center, radius, Stroke::new(stroke_w, track));

    let head = (time_secs * 5.6) as f32;
    let sweep = std::f32::consts::PI * 1.28;
    let steps = 20usize;
    let mut pts = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let t = (i as f32) / (steps as f32);
        let ang = head + t * sweep;
        pts.push(Pos2::new(
            center.x + radius * ang.cos(),
            center.y + radius * ang.sin(),
        ));
    }
    painter.add(egui::Shape::line(pts, Stroke::new(stroke_w, color)));
}

/// Subtle horizontal monochrome skeleton shimmer for thumbnails while generating.
fn paint_shimmer_box(painter: &egui::Painter, rect: Rect, rounding: u8, time_secs: f64) {
    painter.rect_filled(rect, CornerRadius::same(rounding), theme::BG_WELL);

    let phase = ((time_secs * 0.85) % 1.0) as f32;
    let band_w = (rect.width() * 0.48).max(36.0);
    let travel = rect.width() + band_w * 2.0;
    let cx = rect.left() - band_w + phase * travel;

    let clipped = painter.with_clip_rect(rect);
    let layers: [(f32, u8); 3] = [(1.0, 6), (0.62, 11), (0.30, 15)];
    for (frac, alpha) in layers {
        let half = band_w * 0.5 * frac;
        let strip = Rect::from_min_max(
            Pos2::new(cx - half, rect.top()),
            Pos2::new(cx + half, rect.bottom()),
        );
        clipped.rect_filled(
            strip,
            CornerRadius::ZERO,
            Color32::from_rgba_unmultiplied(244, 244, 246, alpha),
        );
    }
}

/// Indeterminate 2px monochrome ivory progress glide along the top edge of the dock.
fn paint_dock_loading_bar(painter: &egui::Painter, rect: Rect, time_secs: f64) {
    let p = ((time_secs * 0.95) % 1.0) as f32;
    // Ease-in-out glide across full width with gentle breathing width
    let ease = p * p * (3.0 - 2.0 * p);
    let seg_w = rect.width() * (0.16 + 0.14 * (p * std::f32::consts::PI).sin());
    let x0 = rect.left() - seg_w + ease * (rect.width() + seg_w);
    let clipped = painter.with_clip_rect(rect);
    let glow = Rect::from_min_max(
        Pos2::new(x0 - 18.0, rect.top()),
        Pos2::new(x0 + seg_w + 18.0, rect.bottom()),
    );
    clipped.rect_filled(
        glow,
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(244, 244, 246, 55),
    );
    let bar = Rect::from_min_max(
        Pos2::new(x0, rect.top()),
        Pos2::new(x0 + seg_w, rect.bottom()),
    );
    clipped.rect_filled(bar, CornerRadius::same(1), theme::ACCENT_FILL);
}

/// Compact dark pill with live rotating spinner + label for in-flight operations.
fn render_busy_pill(ui: &mut Ui, label: &str, time_secs: f64) {
    Frame::new()
        .fill(theme::BG_WELL)
        .stroke(Stroke::new(1.0_f32, theme::BORDER_HAIRLINE))
        .corner_radius(CornerRadius::same(7))
        .inner_margin(Margin::symmetric(10, 5))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 7.0;
                let (sr, _) = ui.allocate_exact_size(Vec2::splat(13.0), Sense::hover());
                paint_spinner(
                    ui.painter(),
                    sr.center(),
                    5.2,
                    1.6,
                    theme::ACCENT_FILL,
                    time_secs,
                );
                ui.label(RichText::new(label).size(11.5).color(theme::TEXT_PRIMARY));
            });
        });
}

// ---------------------------------------------------------------------------
// Async background IPC & Import jobs (keeps UI 100% responsive with loading UX)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
enum BusyKind {
    ApplyingWallpaper,
    Switching,
    Previewing,
    Rescanning,
    Importing { done: usize, total: usize },
}

enum IpcWork {
    SyncStatus,
    Command { op_id: u64, cmd: Box<IpcCommand> },
}

enum UiEvent {
    StatusSync(Option<Box<DaemonStatus>>),
    IpcDone {
        op_id: u64,
        is_config_push: bool,
        resp: Option<IpcResponse>,
    },
    ImportProgress {
        op_id: u64,
        done: usize,
        total: usize,
    },
    ImportDone {
        op_id: u64,
        watched_dirs: Vec<PathBuf>,
        managed_files: Vec<PathBuf>,
        target_playlist: Option<String>,
        auto_apply_single: bool,
        is_single_file: bool,
    },
}

// ---------------------------------------------------------------------------
// Application state
// ---------------------------------------------------------------------------

struct VellumUiApp {
    ctx: egui::Context,
    tab: Tab,
    config: Config,
    monitors: Vec<MonitorInfo>,
    selected_monitor: Option<String>,
    user_paused: bool,
    auto_pause_reason: Option<AutoPauseReason>,
    ffmpeg_available: bool,
    portable_mode: bool,
    daemon_online: bool,
    hotkey_warnings: Vec<(HotkeyAction, String)>,
    wallpaper_hotkey_warnings: Vec<(PathBuf, String)>,
    search: String,
    filter: MediaFilter,
    viewing_playlist: Option<String>,
    creating_playlist: bool,
    new_playlist_name: String,
    renaming_playlist: Option<String>,
    rename_playlist_buf: String,
    // Multi-select state in Library
    select_mode: bool,
    selected_keys: HashSet<String>,
    last_selected_idx: Option<usize>,
    creating_playlist_from_sel: bool,
    sel_playlist_name: String,
    // Shortcut recording
    recording_hotkey: Option<HotkeyAction>,
    recording_wallpaper_hotkey: Option<PathBuf>,
    thumbs: ThumbnailCache,
    brand_icon: egui::TextureHandle,
    // Non-blocking background IPC & import tracking
    ipc_tx: Sender<IpcWork>,
    ui_event_tx: Sender<UiEvent>,
    ui_event_rx: Receiver<UiEvent>,
    next_op_id: u64,
    active_ops: HashMap<u64, BusyKind>,
    pending_config_ops: usize,
    sync_in_flight: bool,
    initial_sync_done: bool,
    applying_key: Option<(String, u64)>,
    last_volume_send: Instant,
    last_sync: Instant,
    toast: Option<(String, Instant)>,
}

impl VellumUiApp {
    fn new(ctx: egui::Context) -> Self {
        let (ipc_tx, ipc_rx) = mpsc::channel::<IpcWork>();
        let (ui_event_tx, ui_event_rx) = mpsc::channel::<UiEvent>();

        {
            let ev_tx = ui_event_tx.clone();
            let worker_ctx = ctx.clone();
            std::thread::Builder::new()
                .name("vellum-ui-ipc".to_string())
                .spawn(move || {
                    while let Ok(work) = ipc_rx.recv() {
                        match work {
                            IpcWork::SyncStatus => {
                                let status = match ipc::send_command(IpcCommand::GetStatus) {
                                    Ok(IpcResponse::Status(st)) => Some(st),
                                    _ => None,
                                };
                                let _ = ev_tx.send(UiEvent::StatusSync(status));
                                worker_ctx.request_repaint();
                            }
                            IpcWork::Command { op_id, cmd } => {
                                let is_config_push = matches!(*cmd, IpcCommand::ApplyConfig(_));
                                let resp = ipc::send_command(*cmd).ok();
                                let _ = ev_tx.send(UiEvent::IpcDone {
                                    op_id,
                                    is_config_push,
                                    resp,
                                });
                                worker_ctx.request_repaint();
                            }
                        }
                    }
                })
                .ok();
        }

        let brand_rgba = generate_vellum_icon_rgba(64);
        let brand_icon = ctx.load_texture(
            "vellum_brand_icon",
            egui::ColorImage::from_rgba_unmultiplied([64, 64], &brand_rgba),
            egui::TextureOptions::LINEAR,
        );

        let mut app = Self {
            ctx: ctx.clone(),
            tab: Tab::Library,
            config: Config::load(),
            monitors: platform::detect_desktop_layout().monitors,
            selected_monitor: None,
            user_paused: false,
            auto_pause_reason: None,
            ffmpeg_available: is_ffmpeg_available(),
            portable_mode: platform::is_portable_mode(),
            daemon_online: false,
            hotkey_warnings: Vec::new(),
            wallpaper_hotkey_warnings: Vec::new(),
            search: String::new(),
            filter: MediaFilter::All,
            viewing_playlist: None,
            creating_playlist: false,
            new_playlist_name: String::new(),
            renaming_playlist: None,
            rename_playlist_buf: String::new(),
            select_mode: false,
            selected_keys: HashSet::new(),
            last_selected_idx: None,
            creating_playlist_from_sel: false,
            sel_playlist_name: String::new(),
            recording_hotkey: None,
            recording_wallpaper_hotkey: None,
            thumbs: ThumbnailCache::new(ctx),
            brand_icon,
            ipc_tx,
            ui_event_tx,
            ui_event_rx,
            next_op_id: 1,
            active_ops: HashMap::new(),
            pending_config_ops: 0,
            sync_in_flight: false,
            initial_sync_done: false,
            applying_key: None,
            last_volume_send: Instant::now() - Duration::from_secs(1),
            last_sync: Instant::now() - Duration::from_secs(10),
            toast: None,
        };
        app.sync_from_daemon();
        app
    }

    fn alloc_op_id(&mut self) -> u64 {
        let id = self.next_op_id;
        self.next_op_id = self.next_op_id.wrapping_add(1).max(1);
        id
    }

    fn poll_async_events(&mut self) {
        while let Ok(ev) = self.ui_event_rx.try_recv() {
            match ev {
                UiEvent::StatusSync(status) => {
                    self.sync_in_flight = false;
                    self.initial_sync_done = true;
                    match status {
                        Some(st) => {
                            if self.pending_config_ops == 0 && self.active_ops.is_empty() {
                                self.apply_status(*st);
                            } else {
                                // Keep local optimistic edits intact while mutations are in flight
                                self.monitors = st.monitors;
                                self.user_paused = st.user_paused;
                                self.auto_pause_reason = st.auto_pause_reason;
                                self.ffmpeg_available = st.ffmpeg_available;
                                self.portable_mode = st.portable_mode;
                                self.daemon_online = true;
                            }
                        }
                        None => {
                            self.daemon_online = false;
                            self.hotkey_warnings =
                                hotkey_spec::find_internal_conflicts(&self.config.shortcuts);
                            self.wallpaper_hotkey_warnings =
                                hotkey_spec::find_wallpaper_shortcut_conflicts(
                                    &self.config.shortcuts,
                                    &self.config.library.wallpaper_shortcuts,
                                );
                        }
                    }
                }
                UiEvent::IpcDone {
                    op_id,
                    is_config_push,
                    resp,
                } => {
                    self.active_ops.remove(&op_id);
                    if self.applying_key.as_ref().is_some_and(|(_, id)| *id == op_id) {
                        self.applying_key = None;
                    }
                    if is_config_push {
                        self.pending_config_ops = self.pending_config_ops.saturating_sub(1);
                    }
                    match resp {
                        Some(IpcResponse::Status(st)) => {
                            if self.pending_config_ops == 0 {
                                self.apply_status(*st);
                            } else {
                                self.daemon_online = true;
                            }
                        }
                        Some(IpcResponse::Ok) => {
                            self.daemon_online = true;
                        }
                        _ => {
                            self.daemon_online = false;
                            self.hotkey_warnings =
                                hotkey_spec::find_internal_conflicts(&self.config.shortcuts);
                            self.wallpaper_hotkey_warnings =
                                hotkey_spec::find_wallpaper_shortcut_conflicts(
                                    &self.config.shortcuts,
                                    &self.config.library.wallpaper_shortcuts,
                                );
                        }
                    }
                }
                UiEvent::ImportProgress { op_id, done, total } => {
                    if let Some(kind) = self.active_ops.get_mut(&op_id) {
                        *kind = BusyKind::Importing { done, total };
                    }
                }
                UiEvent::ImportDone {
                    op_id,
                    watched_dirs,
                    managed_files,
                    target_playlist,
                    auto_apply_single,
                    is_single_file,
                } => {
                    self.active_ops.remove(&op_id);
                    for dir in watched_dirs {
                        let key = normalize_key(&dir);
                        if !self
                            .config
                            .general
                            .watched_folders
                            .iter()
                            .any(|f| normalize_key(f) == key)
                        {
                            self.config.general.watched_folders.push(dir);
                        }
                    }
                    let mut existing: HashSet<String> = self
                        .config
                        .library
                        .items
                        .iter()
                        .map(|p| normalize_key(p))
                        .collect();
                    let mut added = 0usize;
                    let first_media = managed_files.first().cloned();
                    for managed in managed_files {
                        if existing.insert(normalize_key(&managed)) {
                            self.config.library.items.push(managed.clone());
                            added += 1;
                        }
                        if let Some(pid) = target_playlist.as_deref() {
                            self.config.add_to_playlist(pid, &managed);
                        }
                    }

                    self.push_config();

                    if let Some(first) = first_media {
                        if (auto_apply_single && is_single_file)
                            || self.config.library.active_wallpaper.is_none()
                        {
                            let mon = if self.config.display.multi_monitor_mode
                                == MultiMonitorMode::PerMonitor
                            {
                                self.selected_monitor.clone()
                            } else {
                                None
                            };
                            self.send_cmd(IpcCommand::SetWallpaper {
                                path: first,
                                monitor_id: mon,
                            });
                        }
                    }

                    if added > 0 {
                        self.set_toast(format!("Imported {added} item(s)"));
                    }
                }
            }
        }
    }

    fn apply_status(&mut self, st: DaemonStatus) {
        self.config = st.config;
        self.monitors = st.monitors;
        self.user_paused = st.user_paused;
        self.auto_pause_reason = st.auto_pause_reason;
        self.ffmpeg_available = st.ffmpeg_available;
        self.portable_mode = st.portable_mode;
        self.hotkey_warnings = st.hotkey_warnings;
        self.wallpaper_hotkey_warnings = st.wallpaper_hotkey_warnings;
        self.daemon_online = true;
        if let Some(vid) = &self.viewing_playlist {
            if !self.config.library.playlists.iter().any(|p| &p.id == vid) {
                self.viewing_playlist = None;
            }
        }
    }

    fn sync_from_daemon(&mut self) {
        self.last_sync = Instant::now();
        if self.sync_in_flight {
            return;
        }
        self.sync_in_flight = true;
        let _ = self.ipc_tx.send(IpcWork::SyncStatus);
    }

    fn push_config(&mut self) {
        self.config.sanitize();
        let _ = self.config.save();
        let op_id = self.alloc_op_id();
        self.pending_config_ops += 1;
        let _ = self.ipc_tx.send(IpcWork::Command {
            op_id,
            cmd: Box::new(IpcCommand::ApplyConfig(Box::new(self.config.clone()))),
        });
    }

    fn send_cmd(&mut self, cmd: IpcCommand) {
        let op_id = self.alloc_op_id();
        match &cmd {
            IpcCommand::SetWallpaper { path, .. } => {
                self.applying_key = Some((normalize_key(path), op_id));
                self.active_ops.insert(op_id, BusyKind::ApplyingWallpaper);
            }
            IpcCommand::NextWallpaper { .. }
            | IpcCommand::PrevWallpaper { .. }
            | IpcCommand::RandomWallpaper { .. }
            | IpcCommand::SetActivePlaylist(_) => {
                self.active_ops.insert(op_id, BusyKind::Switching);
            }
            IpcCommand::PreviewTransition => {
                self.active_ops.insert(op_id, BusyKind::Previewing);
            }
            IpcCommand::RescanFolders => {
                self.active_ops.insert(op_id, BusyKind::Rescanning);
            }
            _ => {}
        }
        let _ = self.ipc_tx.send(IpcWork::Command {
            op_id,
            cmd: Box::new(cmd),
        });
    }

    fn is_applying_wallpaper(&self, path: &Path) -> bool {
        let key = normalize_key(path);
        self.applying_key
            .as_ref()
            .is_some_and(|(k, _)| *k == key)
    }

    fn is_previewing(&self) -> bool {
        self.active_ops
            .values()
            .any(|k| matches!(k, BusyKind::Previewing))
    }

    fn is_rescanning(&self) -> bool {
        self.active_ops
            .values()
            .any(|k| matches!(k, BusyKind::Rescanning))
    }

    fn has_active_loading(&self) -> bool {
        !self.active_ops.is_empty() || self.thumbs.has_in_flight()
    }

    fn current_busy_label(&self, s: Strings) -> Option<String> {
        for kind in self.active_ops.values() {
            if let BusyKind::Importing { done, total } = kind {
                return Some(if *total > 1 {
                    s.importing_progress(*done, *total)
                } else {
                    s.importing_media().to_string()
                });
            }
        }
        for kind in self.active_ops.values() {
            if matches!(kind, BusyKind::ApplyingWallpaper) {
                return Some(s.applying_wallpaper().to_string());
            }
        }
        for kind in self.active_ops.values() {
            if matches!(kind, BusyKind::Rescanning) {
                return Some(s.rescanning_folders().to_string());
            }
        }
        for kind in self.active_ops.values() {
            if matches!(kind, BusyKind::Previewing) {
                return Some(s.previewing_transition().to_string());
            }
        }
        for kind in self.active_ops.values() {
            if matches!(kind, BusyKind::Switching) {
                return Some(s.switching_wallpaper().to_string());
            }
        }
        None
    }

    fn set_toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now()));
    }

    fn send_volume_throttled(&mut self, vol: f32, force: bool) {
        self.config.video.volume = vol.clamp(0.0, 1.0);
        if force || self.last_volume_send.elapsed() >= Duration::from_millis(60) {
            self.last_volume_send = Instant::now();
            self.send_cmd(IpcCommand::SetVolume(self.config.video.volume));
        }
    }

    fn start_background_daemon(&mut self) {
        if let Ok(exe) = std::env::current_exe() {
            let mut cmd = std::process::Command::new(exe);
            platform::configure_background_command(&mut cmd);
            if cmd.spawn().is_ok() {
                self.set_toast("Starting Vellum engine...");
                self.last_sync = Instant::now() - Duration::from_millis(1200);
            }
        }
    }

    fn clear_selection(&mut self) {
        self.selected_keys.clear();
        self.last_selected_idx = None;
        self.select_mode = false;
        self.creating_playlist_from_sel = false;
        self.sel_playlist_name.clear();
    }

    fn pick_and_add_files(&mut self) {
        let files = rfd::FileDialog::new()
            .add_filter(
                "Wallpapers (Images & Videos)",
                &[
                    "jpg", "jpeg", "png", "bmp", "webp", "gif", "tiff", "tif", "mp4", "mkv",
                    "webm", "mov", "avi",
                ],
            )
            .pick_files();
        if let Some(paths) = files {
            self.handle_add_paths(paths, true);
        }
    }

    fn handle_add_paths(&mut self, paths: Vec<PathBuf>, auto_apply_single: bool) {
        if paths.is_empty() {
            return;
        }
        let is_single_file = paths.len() == 1 && paths[0].is_file();
        let target_playlist = self.viewing_playlist.clone();
        let op_id = self.alloc_op_id();
        self.active_ops.insert(
            op_id,
            BusyKind::Importing {
                done: 0,
                total: paths.len(),
            },
        );

        let ev_tx = self.ui_event_tx.clone();
        let ctx = self.ctx.clone();
        std::thread::Builder::new()
            .name("vellum-ui-import".to_string())
            .spawn(move || {
                let mut watched_dirs = Vec::new();
                let mut source_files = Vec::new();
                for p in &paths {
                    if p.is_dir() {
                        watched_dirs.push(p.clone());
                        source_files.extend(media::scan_folder(p));
                    } else if p.is_file() && media::is_supported_media(p) {
                        source_files.push(p.clone());
                    }
                }
                let total = source_files.len();
                let _ = ev_tx.send(UiEvent::ImportProgress {
                    op_id,
                    done: 0,
                    total,
                });
                ctx.request_repaint();

                let mut managed_files = Vec::with_capacity(total);
                for (idx, file) in source_files.iter().enumerate() {
                    let managed = media::copy_into_vellum_folder(file);
                    managed_files.push(managed);
                    let _ = ev_tx.send(UiEvent::ImportProgress {
                        op_id,
                        done: idx + 1,
                        total,
                    });
                    ctx.request_repaint();
                }

                let _ = ev_tx.send(UiEvent::ImportDone {
                    op_id,
                    watched_dirs,
                    managed_files,
                    target_playlist,
                    auto_apply_single,
                    is_single_file,
                });
                ctx.request_repaint();
            })
            .ok();
    }

    fn is_active_wallpaper(&self, path: &Path) -> bool {
        let key = normalize_key(path);
        match self.config.display.multi_monitor_mode {
            MultiMonitorMode::PerMonitor => {
                if let Some(mid) = &self.selected_monitor {
                    self.config
                        .library
                        .monitor_wallpapers
                        .get(mid)
                        .is_some_and(|p| normalize_key(p) == key)
                } else {
                    self.config
                        .library
                        .monitor_wallpapers
                        .values()
                        .any(|p| normalize_key(p) == key)
                        || self
                            .config
                            .library
                            .active_wallpaper
                            .as_ref()
                            .is_some_and(|p| normalize_key(p) == key)
                }
            }
            _ => self
                .config
                .library
                .active_wallpaper
                .as_ref()
                .is_some_and(|p| normalize_key(p) == key),
        }
    }

    // -----------------------------------------------------------------------
    // 1. Balanced 3-Slot Top Navigation Bar (exact JustClock pattern)
    // -----------------------------------------------------------------------

    fn render_top_nav(&mut self, ui: &mut Ui, s: Strings) {
        let panel_rect = ui.max_rect();
        ui.painter().line_segment(
            [
                Pos2::new(panel_rect.left() - 20.0, panel_rect.bottom() + 9.5),
                Pos2::new(panel_rect.right() + 20.0, panel_rect.bottom() + 9.5),
            ],
            Stroke::new(1.0_f32, theme::BORDER_HAIRLINE),
        );

        ui.horizontal_centered(|ui| {
            let total_w = ui.available_width();
            let compact = total_w < 960.0;
            let tab_w = if compact { 68.0_f32 } else { 80.0_f32 };
            let seg_w = tab_w * (Tab::ALL.len() as f32) + 28.0;
            let side_w = ((total_w - seg_w - 16.0) * 0.5).max(110.0);

            // Left slot: Monochrome brand mark + "Vellum" + live connection dot
            ui.allocate_ui_with_layout(
                Vec2::new(side_w, 34.0),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.set_min_width(side_w);
                    let (mr, _) = ui.allocate_exact_size(Vec2::splat(25.0), Sense::hover());
                    ui.painter().image(
                        self.brand_icon.id(),
                        mr,
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );
                    ui.label(
                        RichText::new("Vellum")
                            .size(15.5)
                            .strong()
                            .color(theme::TEXT_PRIMARY),
                    );
                    let (dot_color, tip) = if !self.daemon_online {
                        (theme::CRIMSON, s.daemon_disconnected().to_string())
                    } else if let Some(reason) = self.auto_pause_reason {
                        (theme::OCHRE, s.paused_auto(reason).to_string())
                    } else {
                        (theme::STATUS_LIVE, s.daemon_connected().to_string())
                    };
                    let (dot_rect, dot_resp) =
                        ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                    ui.painter()
                        .circle_filled(dot_rect.center(), 3.5, dot_color);
                    dot_resp.on_hover_text(tip);
                },
            );

            // Center slot: Optically centered monochrome segmented tab bar
            Frame::new()
                .fill(theme::BG_WINDOW)
                .stroke(Stroke::new(1.0_f32, theme::BORDER_HAIRLINE))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(3))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 3.0;
                        for tab in Tab::ALL {
                            let active = self.tab == tab;
                            let btn = egui::Button::new(
                                RichText::new(tab.short_label(s))
                                    .size(12.5)
                                    .strong()
                                    .color(if active {
                                        theme::ACCENT_INK
                                    } else {
                                        theme::TEXT_SECONDARY
                                    }),
                            )
                            .fill(if active {
                                theme::ACCENT_FILL
                            } else {
                                Color32::TRANSPARENT
                            })
                            .stroke(Stroke::NONE)
                            .corner_radius(CornerRadius::same(6))
                            .min_size(Vec2::new(tab_w, 26.0));
                            if ui
                                .add(btn)
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                self.tab = tab;
                                self.recording_hotkey = None;
                            }
                        }
                    });
                });

            // Right slot: Primary "+ Add Files" button + live busy pill or subtle toast
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if primary_button(
                    ui,
                    Some(IconKind::Plus),
                    s.add_files().trim_start_matches("+ "),
                )
                .clicked()
                {
                    self.pick_and_add_files();
                }

                if let Some(busy_msg) = self.current_busy_label(s) {
                    ui.add_space(6.0);
                    let t = ui.input(|i| i.time);
                    render_busy_pill(ui, &busy_msg, t);
                } else if let Some((msg, at)) = &self.toast {
                    if at.elapsed() < Duration::from_secs(4) {
                        ui.add_space(6.0);
                        ui.label(RichText::new(msg).size(11.5).color(theme::TEXT_SECONDARY));
                    }
                }
            });
        });
    }

    // -----------------------------------------------------------------------
    // 2. Left Playlists Rail (shown cleanly ONLY inside Library tab)
    // -----------------------------------------------------------------------

    fn render_playlists_rail(&mut self, ui: &mut Ui, s: Strings) {
        ui.add_space(4.0);

        // "All Wallpapers" top item
        self.rail_playlist_row(
            ui,
            None,
            s.all_wallpapers(),
            self.config.library.items.len(),
            IconKind::Library,
        );

        ui.add_space(8.0);
        row_divider(ui);

        // PLAYLISTS section header + "+" icon
        ui.horizontal(|ui| {
            ui.add_space(6.0);
            ui.label(
                RichText::new(s.add_to_playlist().to_ascii_uppercase())
                    .monospace()
                    .size(10.0)
                    .extra_letter_spacing(1.1)
                    .color(theme::TEXT_MUTED),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icon_button(
                    ui,
                    IconKind::Plus,
                    22.0,
                    11.0,
                    theme::TEXT_SECONDARY,
                    theme::BG_CONTROL_HOVER,
                    s.new_playlist(),
                )
                .clicked()
                {
                    self.creating_playlist = !self.creating_playlist;
                    self.new_playlist_name.clear();
                }
            });
        });

        if self.creating_playlist {
            ui.add_space(4.0);
            let resp = ui.add(
                egui::TextEdit::singleline(&mut self.new_playlist_name)
                    .desired_width(ui.available_width())
                    .hint_text(s.playlist_name_placeholder()),
            );
            let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.horizontal(|ui| {
                if (primary_button(ui, None, s.create()).clicked() || enter)
                    && !self.new_playlist_name.trim().is_empty()
                {
                    let name = self.new_playlist_name.clone();
                    if let Some(new_id) = self.config.create_playlist(&name) {
                        self.viewing_playlist = Some(new_id);
                        self.clear_selection();
                        self.push_config();
                    }
                    self.creating_playlist = false;
                    self.new_playlist_name.clear();
                }
                if ghost_button(ui, None, s.cancel()).clicked() {
                    self.creating_playlist = false;
                    self.new_playlist_name.clear();
                }
            });
        }

        ui.add_space(4.0);

        egui::ScrollArea::vertical()
            .id_salt("playlists_rail_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let playlists_snapshot = self.config.library.playlists.clone();
                if playlists_snapshot.is_empty() {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(s.no_playlists_yet())
                                .size(11.5)
                                .color(theme::TEXT_MUTED),
                        );
                    });
                } else {
                    for pl in &playlists_snapshot {
                        self.rail_playlist_row(
                            ui,
                            Some(&pl.id),
                            &pl.name,
                            pl.items.len(),
                            IconKind::Playlist,
                        );
                    }
                }
            });
    }

    fn rail_playlist_row(
        &mut self,
        ui: &mut Ui,
        id: Option<&str>,
        name: &str,
        count: usize,
        icon: IconKind,
    ) {
        let is_viewing = self.viewing_playlist.as_deref() == id;
        let is_active = self.config.library.active_playlist_id.as_deref() == id;

        let desired = Vec2::new(ui.available_width(), 32.0);
        let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());

        if is_viewing {
            ui.painter()
                .rect_filled(rect, CornerRadius::same(7), theme::BG_CONTROL);
            ui.painter().rect_stroke(
                rect,
                CornerRadius::same(7),
                Stroke::new(1.0_f32, theme::BORDER_HAIRLINE),
                egui::StrokeKind::Inside,
            );
        } else if resp.hovered() {
            ui.painter()
                .rect_filled(rect, CornerRadius::same(7), theme::BG_SURFACE);
        }

        if is_active {
            ui.painter().circle_filled(
                Pos2::new(rect.min.x + 15.0, rect.center().y),
                3.5,
                theme::STATUS_LIVE,
            );
        } else {
            paint_icon(
                ui,
                Rect::from_center_size(
                    Pos2::new(rect.min.x + 15.0, rect.center().y),
                    Vec2::splat(12.0),
                ),
                icon,
                if is_viewing {
                    theme::TEXT_PRIMARY
                } else {
                    theme::TEXT_MUTED
                },
            );
        }

        let fg = if is_viewing || resp.hovered() {
            theme::TEXT_PRIMARY
        } else {
            theme::TEXT_SECONDARY
        };
        let disp = if name.chars().count() > 15 {
            format!("{}...", name.chars().take(14).collect::<String>())
        } else {
            name.to_string()
        };
        let name_galley = ui
            .painter()
            .layout_no_wrap(disp, FontId::proportional(12.5), fg);
        ui.painter().galley(
            Pos2::new(
                rect.min.x + 29.0,
                rect.center().y - name_galley.size().y * 0.5,
            ),
            name_galley,
            fg,
        );

        let cnt = ui.painter().layout_no_wrap(
            format!("{count}"),
            FontId::monospace(10.5),
            theme::TEXT_MUTED,
        );
        ui.painter().galley(
            Pos2::new(
                rect.max.x - cnt.size().x - 8.0,
                rect.center().y - cnt.size().y * 0.5,
            ),
            cnt,
            theme::TEXT_MUTED,
        );

        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            self.viewing_playlist = id.map(|v| v.to_string());
            self.renaming_playlist = None;
            self.clear_selection();
        }
    }

    // -----------------------------------------------------------------------
    // 3. Bottom Monochrome Playback Dock
    // -----------------------------------------------------------------------

    fn render_bottom_bar(&mut self, ui: &mut Ui, s: Strings) {
        let panel_rect = ui.max_rect();
        let top_y = panel_rect.top() - 7.5;
        ui.painter().line_segment(
            [
                Pos2::new(panel_rect.left() - 20.0, top_y),
                Pos2::new(panel_rect.right() + 20.0, top_y),
            ],
            Stroke::new(1.0_f32, theme::BORDER_HAIRLINE),
        );
        if !self.active_ops.is_empty() {
            let t = ui.input(|i| i.time);
            let bar_rect = Rect::from_min_max(
                Pos2::new(panel_rect.left() - 20.0, top_y - 0.5),
                Pos2::new(panel_rect.right() + 20.0, top_y + 1.5),
            );
            paint_dock_loading_bar(ui.painter(), bar_rect, t);
        }

        let mon = if self.config.display.multi_monitor_mode == MultiMonitorMode::PerMonitor {
            self.selected_monitor.clone()
        } else {
            None
        };

        let full_rect = ui.available_rect_before_wrap();
        let center_w = 190.0_f32;
        let side_w = ((full_rect.width() - center_w) * 0.5).max(120.0);

        let left_rect = Rect::from_min_size(full_rect.min, Vec2::new(side_w, full_rect.height()));
        let center_rect = Rect::from_min_size(
            Pos2::new(full_rect.center().x - center_w * 0.5, full_rect.min.y),
            Vec2::new(center_w, full_rect.height()),
        );
        let right_rect = Rect::from_min_size(
            Pos2::new(full_rect.max.x - side_w, full_rect.min.y),
            Vec2::new(side_w, full_rect.height()),
        );

        // LEFT: Active wallpaper mini preview + name
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(left_rect), |ui| {
            ui.horizontal_centered(|ui| {
                if let Some(active) = self.config.library.active_wallpaper.clone() {
                    let (thumb_rect, _) =
                        ui.allocate_exact_size(Vec2::new(46.0, 28.0), Sense::hover());
                    if let Some(tex) = self.thumbs.get_or_request(&active) {
                        ui.painter().image(
                            tex.id(),
                            thumb_rect,
                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                            Color32::WHITE,
                        );
                        ui.painter().rect_stroke(
                            thumb_rect,
                            CornerRadius::same(4),
                            Stroke::new(1.0_f32, theme::BORDER_HAIRLINE),
                            egui::StrokeKind::Inside,
                        );
                    } else if self.thumbs.is_loading(&active) {
                        let t = ui.input(|i| i.time);
                        paint_shimmer_box(ui.painter(), thumb_rect, 4, t);
                    } else {
                        ui.painter().rect_filled(
                            thumb_rect,
                            CornerRadius::same(4),
                            theme::BG_SURFACE,
                        );
                    }
                    let name = active
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("Wallpaper");
                    let short = if name.chars().count() > 28 {
                        format!("{}...", name.chars().take(26).collect::<String>())
                    } else {
                        name.to_string()
                    };
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.label(
                            RichText::new(short)
                                .size(12.5)
                                .strong()
                                .color(theme::TEXT_PRIMARY),
                        );
                        let active_pl = self
                            .config
                            .library
                            .active_playlist_id
                            .as_ref()
                            .and_then(|id| {
                                self.config.library.playlists.iter().find(|p| &p.id == id)
                            })
                            .map(|p| p.name.as_str())
                            .unwrap_or_else(|| s.all_wallpapers());
                        ui.label(
                            RichText::new(active_pl)
                                .size(10.5)
                                .color(theme::TEXT_MUTED),
                        );
                    });
                } else {
                    ui.label(
                        RichText::new(s.no_active_wallpaper())
                            .size(12.0)
                            .color(theme::TEXT_MUTED),
                    );
                }
            });
        });

        // CENTER: Precision monochrome transport cluster
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(center_rect), |ui| {
            ui.horizontal_centered(|ui| {
                ui.add_space(16.0);
                if icon_button(
                    ui,
                    IconKind::Prev,
                    32.0,
                    14.0,
                    theme::TEXT_SECONDARY,
                    theme::BG_CONTROL,
                    s.prev(),
                )
                .clicked()
                {
                    self.send_cmd(IpcCommand::PrevWallpaper {
                        monitor_id: mon.clone(),
                    });
                }

                let (pp_rect, pp_resp) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::click());
                let pp_fill = if pp_resp.hovered() {
                    Color32::WHITE
                } else {
                    theme::ACCENT_FILL
                };
                ui.painter()
                    .circle_filled(pp_rect.center(), 15.5, pp_fill);
                let pp_icon = if self.user_paused {
                    IconKind::Play
                } else {
                    IconKind::Pause
                };
                paint_icon(
                    ui,
                    Rect::from_center_size(pp_rect.center(), Vec2::splat(13.0)),
                    pp_icon,
                    theme::ACCENT_INK,
                );
                if pp_resp
                    .on_hover_text(if self.user_paused { s.resume() } else { s.pause() })
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    self.send_cmd(IpcCommand::TogglePause);
                }

                if icon_button(
                    ui,
                    IconKind::Next,
                    32.0,
                    14.0,
                    theme::TEXT_SECONDARY,
                    theme::BG_CONTROL,
                    s.next(),
                )
                .clicked()
                {
                    self.send_cmd(IpcCommand::NextWallpaper {
                        monitor_id: mon.clone(),
                    });
                }

                if icon_button(
                    ui,
                    IconKind::Shuffle,
                    32.0,
                    14.0,
                    theme::TEXT_SECONDARY,
                    theme::BG_CONTROL,
                    s.random(),
                )
                .clicked()
                {
                    self.send_cmd(IpcCommand::RandomWallpaper { monitor_id: mon });
                }
            });
        });

        // RIGHT: Volume / Mute
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(right_rect), |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let vol_icon = if self.config.video.muted {
                    IconKind::VolumeMuted
                } else {
                    IconKind::VolumeOn
                };
                let vol_color = if self.config.video.muted {
                    theme::TEXT_MUTED
                } else {
                    theme::TEXT_PRIMARY
                };
                if icon_button(
                    ui,
                    vol_icon,
                    32.0,
                    15.0,
                    vol_color,
                    theme::BG_CONTROL,
                    if self.config.video.muted {
                        s.unmute()
                    } else {
                        s.mute()
                    },
                )
                .clicked()
                {
                    self.send_cmd(IpcCommand::ToggleMute);
                }

                if !self.config.video.muted {
                    let mut pct = (self.config.video.volume * 100.0).round() as u32;
                    ui.spacing_mut().slider_width = 86.0;
                    let resp = ui.add(egui::Slider::new(&mut pct, 0..=100).show_value(false));
                    if resp.changed() || resp.drag_stopped() {
                        self.send_volume_throttled((pct as f32) / 100.0, resp.drag_stopped());
                    }
                }
            });
        });
    }

    // -----------------------------------------------------------------------
    // 4. Library Tab (Tidy 2-Row Header + Multi-Select Bar + 16:9 Gallery)
    // -----------------------------------------------------------------------

    fn render_library_tab(&mut self, ui: &mut Ui, ctx: &egui::Context, s: Strings) {
        if self.recording_wallpaper_hotkey.is_none()
            && (self.select_mode || !self.selected_keys.is_empty())
            && ctx.input(|i| i.key_pressed(egui::Key::Escape))
        {
            self.clear_selection();
        }

        let base_items: Vec<PathBuf> = if let Some(vid) = &self.viewing_playlist {
            self.config
                .library
                .playlists
                .iter()
                .find(|p| &p.id == vid)
                .map(|p| p.items.clone())
                .unwrap_or_default()
        } else {
            self.config.library.items.clone()
        };

        let current_title = self
            .viewing_playlist
            .as_ref()
            .and_then(|id| self.config.library.playlists.iter().find(|p| &p.id == id))
            .map(|p| p.name.clone())
            .unwrap_or_else(|| s.all_wallpapers().to_string());

        // ROW 1: Title + Playlist actions (left) | Select + Add Folder (right)
        ui.horizontal(|ui| {
            if let Some(vid) = self.viewing_playlist.clone() {
                if self.renaming_playlist.as_deref() == Some(vid.as_str()) {
                    let r = ui.add(
                        egui::TextEdit::singleline(&mut self.rename_playlist_buf)
                            .desired_width(180.0),
                    );
                    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if (primary_button(ui, None, "OK").clicked() || enter)
                        && !self.rename_playlist_buf.trim().is_empty()
                    {
                        let new_name = self.rename_playlist_buf.clone();
                        self.config.rename_playlist(&vid, &new_name);
                        self.renaming_playlist = None;
                        self.push_config();
                    }
                    if ghost_button(ui, None, s.cancel()).clicked() {
                        self.renaming_playlist = None;
                    }
                } else {
                    ui.label(
                        RichText::new(&current_title)
                            .size(18.5)
                            .strong()
                            .color(theme::TEXT_PRIMARY),
                    );
                    Frame::new()
                        .fill(theme::BG_SURFACE)
                        .stroke(Stroke::new(1.0_f32, theme::BORDER_HAIRLINE))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::symmetric(8, 2))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(format!("{}", base_items.len()))
                                    .monospace()
                                    .size(11.0)
                                    .color(theme::TEXT_SECONDARY),
                            );
                        });

                    ui.add_space(4.0);
                    if self.config.library.active_playlist_id.as_deref() != Some(vid.as_str()) {
                        if ghost_button(ui, None, s.set_active_playlist()).clicked() {
                            self.config.library.active_playlist_id = Some(vid.clone());
                            let _ = self.config.save();
                            self.send_cmd(IpcCommand::SetActivePlaylist(Some(vid.clone())));
                        }
                    } else {
                        Frame::new()
                            .fill(theme::BG_CONTROL)
                            .stroke(Stroke::new(1.0_f32, theme::BORDER_HAIRLINE))
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(Margin::symmetric(8, 3))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 5.0;
                                    let (dr, _) =
                                        ui.allocate_exact_size(Vec2::splat(7.0), Sense::hover());
                                    ui.painter().circle_filled(dr.center(), 3.2, theme::STATUS_LIVE);
                                    ui.label(
                                        RichText::new(s.active_playlist_badge())
                                            .monospace()
                                            .size(10.0)
                                            .color(theme::TEXT_PRIMARY),
                                    );
                                });
                            });
                    }
                    if icon_button(
                        ui,
                        IconKind::Edit,
                        28.0,
                        13.0,
                        theme::TEXT_SECONDARY,
                        theme::BG_CONTROL_HOVER,
                        s.rename(),
                    )
                    .clicked()
                    {
                        self.rename_playlist_buf = current_title.clone();
                        self.renaming_playlist = Some(vid.clone());
                    }
                    if icon_button(
                        ui,
                        IconKind::Trash,
                        28.0,
                        13.0,
                        theme::CRIMSON,
                        theme::CRIMSON_BG,
                        s.delete_playlist(),
                    )
                    .clicked()
                    {
                        self.config.delete_playlist(&vid);
                        self.viewing_playlist = None;
                        self.clear_selection();
                        self.push_config();
                    }
                }
            } else {
                ui.label(
                    RichText::new(&current_title)
                        .size(18.5)
                        .strong()
                        .color(theme::TEXT_PRIMARY),
                );
                Frame::new()
                    .fill(theme::BG_SURFACE)
                    .stroke(Stroke::new(1.0_f32, theme::BORDER_HAIRLINE))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::symmetric(8, 2))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(format!("{}", base_items.len()))
                                .monospace()
                                .size(11.0)
                                .color(theme::TEXT_SECONDARY),
                        );
                    });
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ghost_button(
                    ui,
                    Some(IconKind::Folder),
                    s.add_folder().trim_start_matches("+ "),
                )
                .clicked()
                {
                    if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                        self.handle_add_paths(vec![dir], false);
                    }
                }
                let in_sel = self.select_mode || !self.selected_keys.is_empty();
                let sel_label = if in_sel {
                    s.done_selecting()
                } else {
                    s.select_mode()
                };
                if active_toggle_button(ui, Some(IconKind::Check), sel_label, in_sel).clicked() {
                    if in_sel {
                        self.clear_selection();
                    } else {
                        self.select_mode = true;
                    }
                }
            });
        });

        ui.add_space(10.0);

        // ROW 2: Search + JustClock Segmented Filter (left) | Active Playlist + Monitor (right)
        ui.horizontal_wrapped(|ui| {
            Frame::new()
                .fill(theme::BG_WELL)
                .stroke(Stroke::new(1.0_f32, theme::BORDER_HAIRLINE))
                .corner_radius(CornerRadius::same(7))
                .inner_margin(Margin::symmetric(9, 4))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let (sr, _) = ui.allocate_exact_size(Vec2::splat(13.0), Sense::hover());
                        paint_icon(ui, sr, IconKind::Search, theme::TEXT_MUTED);
                        let search_w = if self.search.is_empty() { 185.0 } else { 165.0 };
                        ui.add(
                            egui::TextEdit::singleline(&mut self.search)
                                .frame(false)
                                .desired_width(search_w)
                                .hint_text(s.search_placeholder()),
                        );
                        if !self.search.is_empty() {
                            let (xr, xresp) =
                                ui.allocate_exact_size(Vec2::splat(16.0), Sense::click());
                            let xcol = if xresp.hovered() {
                                theme::TEXT_PRIMARY
                            } else {
                                theme::TEXT_MUTED
                            };
                            let c = xr.center();
                            let d = 3.5;
                            ui.painter().line_segment(
                                [Pos2::new(c.x - d, c.y - d), Pos2::new(c.x + d, c.y + d)],
                                Stroke::new(1.3_f32, xcol),
                            );
                            ui.painter().line_segment(
                                [Pos2::new(c.x + d, c.y - d), Pos2::new(c.x - d, c.y + d)],
                                Stroke::new(1.3_f32, xcol),
                            );
                            if xresp
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                self.search.clear();
                            }
                        }
                    });
                });

            if let Some(picked) = segmented_control(
                ui,
                self.filter,
                &[
                    (MediaFilter::All, s.filter_all()),
                    (MediaFilter::Favorites, s.filter_favorites()),
                    (MediaFilter::Images, s.filter_images()),
                    (MediaFilter::Videos, s.filter_videos()),
                ],
                54.0,
            ) {
                self.filter = picked;
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let active_name = self
                    .config
                    .library
                    .active_playlist_id
                    .as_ref()
                    .and_then(|id| self.config.library.playlists.iter().find(|p| &p.id == id))
                    .map(|p| p.name.clone())
                    .unwrap_or_else(|| s.all_wallpapers().to_string());

                let mut new_active: Option<Option<String>> = None;
                egui::ComboBox::from_id_salt("active_playlist_combo")
                    .width(150.0)
                    .selected_text(active_name)
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_label(
                                self.config.library.active_playlist_id.is_none(),
                                s.all_wallpapers(),
                            )
                            .clicked()
                        {
                            new_active = Some(None);
                        }
                        for pl in &self.config.library.playlists {
                            let selected = self.config.library.active_playlist_id.as_deref()
                                == Some(pl.id.as_str());
                            if ui
                                .selectable_label(
                                    selected,
                                    format!("{} ({})", pl.name, pl.items.len()),
                                )
                                .clicked()
                            {
                                new_active = Some(Some(pl.id.clone()));
                            }
                        }
                    });
                if let Some(target_pl) = new_active {
                    self.config.library.active_playlist_id = target_pl.clone();
                    let _ = self.config.save();
                    self.send_cmd(IpcCommand::SetActivePlaylist(target_pl));
                }
                ui.label(
                    RichText::new(s.active_playlist())
                        .size(11.5)
                        .color(theme::TEXT_MUTED),
                );

                if self.config.display.multi_monitor_mode == MultiMonitorMode::PerMonitor
                    && self.monitors.len() > 1
                {
                    let selected_label = self
                        .selected_monitor
                        .as_ref()
                        .and_then(|id| self.monitors.iter().find(|m| &m.id == id))
                        .map(|m| m.name.as_str())
                        .unwrap_or_else(|| s.all_monitors());

                    egui::ComboBox::from_id_salt("monitor_target_combo")
                        .width(135.0)
                        .selected_text(selected_label)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut self.selected_monitor, None, s.all_monitors());
                            for m in &self.monitors {
                                ui.selectable_value(
                                    &mut self.selected_monitor,
                                    Some(m.id.clone()),
                                    &m.name,
                                );
                            }
                        });
                }
            });
        });

        let q = self.search.trim().to_ascii_lowercase();
        let items: Vec<PathBuf> = base_items
            .iter()
            .filter(|p| {
                if !q.is_empty() {
                    let name = p
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    if !name.contains(&q) {
                        return false;
                    }
                }
                match self.filter {
                    MediaFilter::All => true,
                    MediaFilter::Favorites => self.config.is_favorite(p),
                    MediaFilter::Images => !is_video_extension(p),
                    MediaFilter::Videos => is_video_extension(p),
                }
            })
            .cloned()
            .collect();

        // Batch Multi-Select Action Bar
        if self.select_mode || !self.selected_keys.is_empty() {
            ui.add_space(10.0);
            let sel_paths: Vec<PathBuf> = items
                .iter()
                .filter(|p| self.selected_keys.contains(&normalize_key(p)))
                .cloned()
                .collect();
            let sel_count = sel_paths.len();

            Frame::new()
                .fill(theme::BG_SURFACE)
                .stroke(Stroke::new(1.0_f32, theme::BORDER_ACTIVE))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(s.selected_count(sel_count))
                                .strong()
                                .size(12.5)
                                .color(theme::TEXT_PRIMARY),
                        );

                        if ghost_button(ui, None, s.select_all()).clicked() {
                            for p in &items {
                                self.selected_keys.insert(normalize_key(p));
                            }
                        }
                        if sel_count > 0 && ghost_button(ui, None, s.clear_selection()).clicked() {
                            self.selected_keys.clear();
                            self.last_selected_idx = None;
                        }

                        if sel_count > 0 {
                            ui.add_space(6.0);

                            if !self.creating_playlist_from_sel {
                                if primary_button(
                                    ui,
                                    Some(IconKind::Plus),
                                    s.create_playlist_from_selection(),
                                )
                                .clicked()
                                {
                                    self.creating_playlist_from_sel = true;
                                    self.sel_playlist_name.clear();
                                }
                            } else {
                                let resp = ui.add(
                                    egui::TextEdit::singleline(&mut self.sel_playlist_name)
                                        .desired_width(145.0)
                                        .hint_text(s.playlist_name_placeholder()),
                                );
                                let enter = resp.lost_focus()
                                    && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                if (primary_button(ui, None, s.create()).clicked() || enter)
                                    && !self.sel_playlist_name.trim().is_empty()
                                {
                                    let name = self.sel_playlist_name.clone();
                                    if let Some(new_id) = self.config.create_playlist(&name) {
                                        for p in &sel_paths {
                                            self.config.add_to_playlist(&new_id, p);
                                        }
                                        self.viewing_playlist = Some(new_id);
                                        self.clear_selection();
                                        self.push_config();
                                        self.set_toast(format!(
                                            "Created \"{name}\" ({sel_count})"
                                        ));
                                    }
                                }
                                if ghost_button(ui, None, s.cancel()).clicked() {
                                    self.creating_playlist_from_sel = false;
                                }
                            }

                            if !self.config.library.playlists.is_empty() {
                                let mut target_existing: Option<(String, String)> = None;
                                egui::ComboBox::from_id_salt("batch_add_pl_combo")
                                    .selected_text(s.add_selection_to_playlist())
                                    .width(145.0)
                                    .show_ui(ui, |ui| {
                                        for pl in &self.config.library.playlists {
                                            if ui.selectable_label(false, &pl.name).clicked() {
                                                target_existing =
                                                    Some((pl.id.clone(), pl.name.clone()));
                                            }
                                        }
                                    });
                                if let Some((pid, pname)) = target_existing {
                                    for p in &sel_paths {
                                        self.config.add_to_playlist(&pid, p);
                                    }
                                    self.clear_selection();
                                    self.push_config();
                                    self.set_toast(format!("Added {sel_count} to \"{pname}\""));
                                }
                            }

                            if let Some(vid) = self.viewing_playlist.clone() {
                                if ghost_button(ui, None, s.remove_from_playlist()).clicked() {
                                    for p in &sel_paths {
                                        if self.config.is_in_playlist(&vid, p) {
                                            self.config.toggle_in_playlist(&vid, p);
                                        }
                                    }
                                    self.clear_selection();
                                    self.push_config();
                                    self.set_toast(format!("Removed {sel_count} from playlist"));
                                }
                            }

                            if danger_button(
                                ui,
                                Some(IconKind::Trash),
                                &format!("{} ({sel_count})", s.delete_selected()),
                            )
                            .clicked()
                            {
                                for p in &sel_paths {
                                    self.config.remove_wallpaper(p);
                                }
                                self.clear_selection();
                                self.push_config();
                                self.set_toast(format!("Deleted {sel_count} item(s)"));
                            }
                        }
                    });
                });
        }

        ui.add_space(10.0);

        if items.is_empty() {
            ui.centered_and_justified(|ui| {
                Frame::new()
                    .fill(theme::BG_SURFACE)
                    .stroke(Stroke::new(1.0_f32, theme::BORDER_HAIRLINE))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::symmetric(32, 28))
                    .show(ui, |ui| {
                        ui.vertical_centered(|ui| {
                            let (ir, _) =
                                ui.allocate_exact_size(Vec2::splat(34.0), Sense::hover());
                            paint_icon(ui, ir, IconKind::Photo, theme::TEXT_MUTED);
                            ui.add_space(10.0);
                            ui.label(
                                RichText::new(s.empty_library_title())
                                    .size(15.5)
                                    .strong()
                                    .color(theme::TEXT_PRIMARY),
                            );
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(if self.viewing_playlist.is_some() {
                                    s.empty_playlist_hint()
                                } else {
                                    s.empty_library_body()
                                })
                                .size(12.5)
                                .color(theme::TEXT_SECONDARY),
                            );
                        });
                    });
            });
            return;
        }

        // Virtualized cinema 16:9 gallery grid
        let spacing = 14.0_f32;
        let avail = ui.available_width();
        let cols = ((avail + spacing) / (236.0 + spacing)).floor().max(1.0) as usize;
        let card_w = ((avail - spacing * ((cols.saturating_sub(1)) as f32)) / (cols as f32))
            .clamp(200.0, 295.0);
        let thumb_w = card_w - 12.0;
        let thumb_h = (thumb_w * 9.0 / 16.0).round();

        let mut to_apply: Option<PathBuf> = None;
        let mut to_toggle_fav: Option<PathBuf> = None;
        let mut to_remove_library: Option<PathBuf> = None;
        let mut to_toggle_playlist: Option<(String, PathBuf)> = None;
        let mut to_record_shortcut: Option<PathBuf> = None;
        let mut to_clear_shortcut: Option<PathBuf> = None;
        let mut toggle_select_idx: Option<(usize, bool)> = None;

        let playlists_for_menu = self.config.library.playlists.clone();
        let current_view_pl = self.viewing_playlist.clone();
        let any_selected = self.select_mode || !self.selected_keys.is_empty();
        let (ctrl_down, shift_down) =
            ctx.input(|i| (i.modifiers.ctrl || i.modifiers.command, i.modifiers.shift));

        let total_rows = items.len().div_ceil(cols);
        let row_height = thumb_h + 52.0;

        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, row_height, total_rows, |ui, row_range| {
                for row_idx in row_range {
                    let start = row_idx * cols;
                    let end = (start + cols).min(items.len());
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = spacing;
                        for (offset, path) in items[start..end].iter().enumerate() {
                            let item_idx = start + offset;
                            let norm_key = normalize_key(path);
                            let is_selected = self.selected_keys.contains(&norm_key);
                            let is_active = self.is_active_wallpaper(path);
                            let is_applying = self.is_applying_wallpaper(path);
                            let is_fav = self.config.is_favorite(path);
                            let is_vid = is_video_extension(path);
                            let custom_shortcut = self
                                .config
                                .get_wallpaper_shortcut(path)
                                .map(|v| v.to_string());
                            let ext = path
                                .extension()
                                .and_then(|e| e.to_str())
                                .unwrap_or("")
                                .to_ascii_uppercase();
                            let name = path
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or("Media")
                                .to_string();

                            let border = if is_selected || is_applying {
                                Stroke::new(1.8_f32, theme::BORDER_ACTIVE)
                            } else if is_active {
                                Stroke::new(1.5_f32, theme::BORDER_ACTIVE)
                            } else {
                                Stroke::new(1.0_f32, theme::BORDER_HAIRLINE)
                            };

                            let card_fill = if is_selected {
                                theme::BG_CONTROL
                            } else {
                                theme::BG_SURFACE
                            };

                            let time_secs = ui.input(|i| i.time);

                            Frame::new()
                                .fill(card_fill)
                                .stroke(border)
                                .corner_radius(CornerRadius::same(10))
                                .inner_margin(Margin::same(6))
                                .show(ui, |ui| {
                                    ui.set_width(thumb_w);
                                    ui.vertical(|ui| {
                                        ui.spacing_mut().item_spacing.y = 6.0;
                                        let thumb_size = Vec2::new(thumb_w, thumb_h);
                                        let (rect, resp) =
                                            ui.allocate_exact_size(thumb_size, Sense::click());

                                        if let Some(tex) = self.thumbs.get_or_request(path) {
                                            ui.painter().image(
                                                tex.id(),
                                                rect,
                                                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                                Color32::WHITE,
                                            );
                                        } else if self.thumbs.is_loading(path) {
                                            paint_shimmer_box(ui.painter(), rect, 6, time_secs);
                                            paint_spinner(
                                                ui.painter(),
                                                rect.center(),
                                                10.0,
                                                1.8,
                                                theme::TEXT_SECONDARY,
                                                time_secs,
                                            );
                                        } else {
                                            ui.painter().rect_filled(
                                                rect,
                                                CornerRadius::same(6),
                                                theme::BG_WELL,
                                            );
                                            paint_icon(
                                                ui,
                                                Rect::from_center_size(
                                                    rect.center(),
                                                    Vec2::splat(26.0),
                                                ),
                                                if is_vid {
                                                    IconKind::Film
                                                } else {
                                                    IconKind::Photo
                                                },
                                                theme::TEXT_MUTED,
                                            );
                                        }

                                        if is_applying {
                                            ui.painter().rect_filled(
                                                rect,
                                                CornerRadius::same(6),
                                                Color32::from_rgba_unmultiplied(15, 15, 18, 170),
                                            );
                                            paint_spinner(
                                                ui.painter(),
                                                rect.center(),
                                                13.0,
                                                2.2,
                                                theme::ACCENT_FILL,
                                                time_secs,
                                            );
                                        } else if is_selected {
                                            ui.painter().rect_filled(
                                                rect,
                                                CornerRadius::same(6),
                                                Color32::from_rgba_unmultiplied(244, 244, 246, 28),
                                            );
                                        } else if resp.hovered() && !is_active {
                                            ui.painter().rect_stroke(
                                                rect,
                                                CornerRadius::same(6),
                                                Stroke::new(
                                                    1.0_f32,
                                                    Color32::from_rgb(92, 92, 102),
                                                ),
                                                egui::StrokeKind::Inside,
                                            );
                                        }

                                        // Selection checkbox (on hover or in Select mode)
                                        let show_checkbox = any_selected || resp.hovered();
                                        let cb_rect = Rect::from_min_size(
                                            rect.min + Vec2::new(7.0, 7.0),
                                            Vec2::splat(19.0),
                                        );
                                        let mut badge_x = rect.min.x + 7.0;
                                        if show_checkbox {
                                            let cb_fill = if is_selected {
                                                theme::ACCENT_FILL
                                            } else {
                                                Color32::from_rgba_unmultiplied(15, 15, 18, 215)
                                            };
                                            let cb_stroke = if is_selected {
                                                theme::ACCENT_FILL
                                            } else {
                                                Color32::from_rgb(120, 120, 132)
                                            };
                                            ui.painter().rect_filled(
                                                cb_rect,
                                                CornerRadius::same(5),
                                                cb_fill,
                                            );
                                            ui.painter().rect_stroke(
                                                cb_rect,
                                                CornerRadius::same(5),
                                                Stroke::new(1.2_f32, cb_stroke),
                                                egui::StrokeKind::Inside,
                                            );
                                            if is_selected {
                                                paint_icon(
                                                    ui,
                                                    cb_rect.shrink(3.5),
                                                    IconKind::Check,
                                                    theme::ACCENT_INK,
                                                );
                                            }
                                            badge_x = cb_rect.max.x + 5.0;
                                        }

                                        // Format pill
                                        let ext_w = ((ext.len() as f32) * 6.5 + 12.0).max(34.0);
                                        let badge_rect = Rect::from_min_size(
                                            Pos2::new(badge_x, rect.min.y + 7.0),
                                            Vec2::new(ext_w, 18.0),
                                        );
                                        ui.painter().rect_filled(
                                            badge_rect,
                                            CornerRadius::same(4),
                                            Color32::from_rgba_unmultiplied(15, 15, 18, 215),
                                        );
                                        ui.painter().text(
                                            badge_rect.center(),
                                            egui::Align2::CENTER_CENTER,
                                            &ext,
                                            FontId::monospace(9.5),
                                            theme::TEXT_PRIMARY,
                                        );

                                        // Top-right status badge: LOADING while switching, else ACTIVE
                                        if is_applying {
                                            let lb_txt = s.loading_badge();
                                            let lb_w = ((lb_txt.len() as f32) * 6.2 + 14.0).max(56.0);
                                            let lb = Rect::from_min_size(
                                                Pos2::new(rect.max.x - lb_w - 7.0, rect.min.y + 7.0),
                                                Vec2::new(lb_w, 18.0),
                                            );
                                            ui.painter().rect_filled(
                                                lb,
                                                CornerRadius::same(4),
                                                Color32::from_rgba_unmultiplied(15, 15, 18, 235),
                                            );
                                            ui.painter().rect_stroke(
                                                lb,
                                                CornerRadius::same(4),
                                                Stroke::new(1.0_f32, theme::BORDER_ACTIVE),
                                                egui::StrokeKind::Inside,
                                            );
                                            ui.painter().text(
                                                lb.center(),
                                                egui::Align2::CENTER_CENTER,
                                                lb_txt,
                                                FontId::monospace(9.5),
                                                theme::TEXT_PRIMARY,
                                            );
                                        } else if is_active {
                                            let ab = Rect::from_min_size(
                                                Pos2::new(rect.max.x - 56.0, rect.min.y + 7.0),
                                                Vec2::new(49.0, 18.0),
                                            );
                                            ui.painter().rect_filled(
                                                ab,
                                                CornerRadius::same(4),
                                                theme::ACCENT_FILL,
                                            );
                                            ui.painter().text(
                                                ab.center(),
                                                egui::Align2::CENTER_CENTER,
                                                s.active_badge(),
                                                FontId::monospace(9.5),
                                                theme::ACCENT_INK,
                                            );
                                        }

                                        // Custom shortcut pill (bottom-left)
                                        if let Some(sc) = &custom_shortcut {
                                            let w = ((sc.len() as f32) * 6.4 + 14.0)
                                                .min(rect.width() - 14.0);
                                            let sb = Rect::from_min_size(
                                                Pos2::new(rect.min.x + 7.0, rect.max.y - 25.0),
                                                Vec2::new(w, 18.0),
                                            );
                                            ui.painter().rect_filled(
                                                sb,
                                                CornerRadius::same(4),
                                                Color32::from_rgba_unmultiplied(15, 15, 18, 230),
                                            );
                                            ui.painter().rect_stroke(
                                                sb,
                                                CornerRadius::same(4),
                                                Stroke::new(1.0_f32, theme::BORDER_ACTIVE),
                                                egui::StrokeKind::Inside,
                                            );
                                            ui.painter().text(
                                                sb.center(),
                                                egui::Align2::CENTER_CENTER,
                                                sc,
                                                FontId::monospace(9.5),
                                                theme::TEXT_PRIMARY,
                                            );
                                        }

                                        let resp =
                                            resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                                        let clicked_checkbox = resp.clicked()
                                            && resp
                                                .interact_pointer_pos()
                                                .is_some_and(|pos| cb_rect.expand(4.0).contains(pos));

                                        if clicked_checkbox
                                            || (resp.clicked()
                                                && (any_selected || ctrl_down || shift_down))
                                        {
                                            toggle_select_idx = Some((item_idx, shift_down));
                                        } else if resp.clicked() {
                                            to_apply = Some(path.clone());
                                        }

                                        resp.context_menu(|ui| {
                                            if ui.button(s.apply()).clicked() {
                                                to_apply = Some(path.clone());
                                                ui.close_menu();
                                            }
                                            if ui.button(s.favorite()).clicked() {
                                                to_toggle_fav = Some(path.clone());
                                                ui.close_menu();
                                            }
                                            if ui.button(s.select_mode()).clicked() {
                                                toggle_select_idx = Some((item_idx, false));
                                                ui.close_menu();
                                            }
                                            ui.separator();
                                            ui.menu_button(s.add_to_playlist(), |ui| {
                                                if playlists_for_menu.is_empty() {
                                                    ui.label(s.no_playlists_yet());
                                                } else {
                                                    for pl in &playlists_for_menu {
                                                        let mut member = self
                                                            .config
                                                            .is_in_playlist(&pl.id, path);
                                                        if ui
                                                            .checkbox(&mut member, &pl.name)
                                                            .changed()
                                                        {
                                                            to_toggle_playlist =
                                                                Some((pl.id.clone(), path.clone()));
                                                        }
                                                    }
                                                }
                                            });
                                            if ui.button(s.set_shortcut()).clicked() {
                                                to_record_shortcut = Some(path.clone());
                                                ui.close_menu();
                                            }
                                            if custom_shortcut.is_some()
                                                && ui.button(s.clear_shortcut()).clicked()
                                            {
                                                to_clear_shortcut = Some(path.clone());
                                                ui.close_menu();
                                            }
                                            ui.separator();
                                            if let Some(vid) = &current_view_pl {
                                                if ui.button(s.remove_from_playlist()).clicked() {
                                                    to_toggle_playlist =
                                                        Some((vid.clone(), path.clone()));
                                                    ui.close_menu();
                                                }
                                            }
                                            if ui.button(s.remove()).clicked() {
                                                to_remove_library = Some(path.clone());
                                                ui.close_menu();
                                            }
                                        });

                                        // Card footer
                                        ui.horizontal(|ui| {
                                            let max_chars =
                                                ((thumb_w - 64.0) / 7.0).max(10.0) as usize;
                                            let display_name = if name.chars().count() > max_chars {
                                                format!(
                                                    "{}...",
                                                    name.chars()
                                                        .take(max_chars.saturating_sub(2))
                                                        .collect::<String>()
                                                )
                                            } else {
                                                name.clone()
                                            };
                                            let name_resp = ui
                                                .add(
                                                    egui::Label::new(
                                                        RichText::new(display_name)
                                                            .size(12.0)
                                                            .color(theme::TEXT_PRIMARY),
                                                    )
                                                    .sense(Sense::click()),
                                                )
                                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                .on_hover_text(path.display().to_string());
                                            if name_resp.clicked() {
                                                if any_selected || ctrl_down || shift_down {
                                                    toggle_select_idx = Some((item_idx, shift_down));
                                                } else {
                                                    to_apply = Some(path.clone());
                                                }
                                            }

                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    ui.spacing_mut().item_spacing.x = 2.0;
                                                    if icon_button(
                                                        ui,
                                                        if is_fav {
                                                            IconKind::StarFilled
                                                        } else {
                                                            IconKind::StarOutline
                                                        },
                                                        24.0,
                                                        13.0,
                                                        if is_fav {
                                                            theme::OCHRE
                                                        } else {
                                                            theme::TEXT_MUTED
                                                        },
                                                        theme::BG_CONTROL_HOVER,
                                                        s.favorite(),
                                                    )
                                                    .clicked()
                                                    {
                                                        to_toggle_fav = Some(path.clone());
                                                    }

                                                    let tip = custom_shortcut
                                                        .clone()
                                                        .unwrap_or_else(|| {
                                                            s.set_shortcut().to_string()
                                                        });
                                                    if icon_button(
                                                        ui,
                                                        IconKind::Keycap,
                                                        24.0,
                                                        13.0,
                                                        if custom_shortcut.is_some() {
                                                            theme::TEXT_PRIMARY
                                                        } else {
                                                            theme::TEXT_MUTED
                                                        },
                                                        theme::BG_CONTROL_HOVER,
                                                        &tip,
                                                    )
                                                    .clicked()
                                                    {
                                                        to_record_shortcut = Some(path.clone());
                                                    }
                                                },
                                            );
                                        });
                                    });
                                });
                        }
                    });
                    ui.add_space(12.0);
                }
            });

        if let Some((idx, is_shift)) = toggle_select_idx {
            if is_shift {
                if let Some(anchor) = self.last_selected_idx {
                    let lo = anchor.min(idx);
                    let hi = anchor.max(idx).min(items.len().saturating_sub(1));
                    for p in &items[lo..=hi] {
                        self.selected_keys.insert(normalize_key(p));
                    }
                } else if let Some(p) = items.get(idx) {
                    self.selected_keys.insert(normalize_key(p));
                }
            } else if let Some(p) = items.get(idx) {
                let key = normalize_key(p);
                if !self.selected_keys.remove(&key) {
                    self.selected_keys.insert(key);
                }
            }
            self.last_selected_idx = Some(idx);
            if !self.selected_keys.is_empty() {
                self.select_mode = true;
            }
        }

        if let Some(p) = to_apply {
            let mon = if self.config.display.multi_monitor_mode == MultiMonitorMode::PerMonitor {
                self.selected_monitor.clone()
            } else {
                None
            };
            self.send_cmd(IpcCommand::SetWallpaper {
                path: p,
                monitor_id: mon,
            });
        }
        if let Some(p) = to_toggle_fav {
            self.config.toggle_favorite(&p);
            self.push_config();
        }
        if let Some((pid, p)) = to_toggle_playlist {
            self.config.toggle_in_playlist(&pid, &p);
            self.push_config();
        }
        if let Some(p) = to_record_shortcut {
            self.recording_hotkey = None;
            self.recording_wallpaper_hotkey = Some(p);
        }
        if let Some(p) = to_clear_shortcut {
            self.config.set_wallpaper_shortcut(&p, None);
            self.push_config();
        }
        if let Some(p) = to_remove_library {
            self.config.remove_wallpaper(&p);
            self.push_config();
        }
    }

    // -----------------------------------------------------------------------
    // 5. Display Tab (Centered JustClock Cards + 30 GPU Transition Grid)
    // -----------------------------------------------------------------------

    fn render_display_tab(&mut self, ui: &mut Ui, s: Strings) {
        let mut changed = false;
        let mut preview_clicked = false;

        centered_settings_container(ui, |ui| {
            // Card 1: Layout & Scaling (fixed-axis setting_row + segmented_control!)
            section_card(ui, s.tab_display(), None, |ui| {
                setting_row(ui, s.scale_mode(), |ui| {
                    if let Some(m) = segmented_control(
                        ui,
                        self.config.display.scale_mode,
                        &[
                            (ScaleMode::Fill, "Fill"),
                            (ScaleMode::Fit, "Fit"),
                            (ScaleMode::Stretch, "Stretch"),
                            (ScaleMode::Center, "Center"),
                        ],
                        68.0,
                    ) {
                        self.config.display.scale_mode = m;
                        changed = true;
                    }
                });
                row_divider(ui);
                setting_row(ui, s.multi_monitor_mode(), |ui| {
                    if let Some(m) = segmented_control(
                        ui,
                        self.config.display.multi_monitor_mode,
                        &[
                            (MultiMonitorMode::Same, "Same"),
                            (MultiMonitorMode::PerMonitor, "Per-Monitor"),
                            (MultiMonitorMode::Span, "Span"),
                        ],
                        88.0,
                    ) {
                        self.config.display.multi_monitor_mode = m;
                        changed = true;
                    }
                });
                row_divider(ui);
                setting_row(ui, s.playback_order(), |ui| {
                    if let Some(o) = segmented_control(
                        ui,
                        self.config.display.playback_order,
                        &[
                            (
                                PlaybackOrder::Sequential,
                                s.order_name(PlaybackOrder::Sequential),
                            ),
                            (PlaybackOrder::Random, s.order_name(PlaybackOrder::Random)),
                        ],
                        108.0,
                    ) {
                        self.config.display.playback_order = o;
                        changed = true;
                    }
                });
            });

            ui.add_space(12.0);

            // Card 2: 30 GPU Transitions Categorized Picker
            section_card(ui, s.transition_type(), None, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for quick in [TransitionType::None, TransitionType::Random] {
                        let active = self.config.display.transition == quick;
                        if active_toggle_button(ui, None, s.transition_name(quick), active).clicked()
                        {
                            self.config.display.transition = quick;
                            changed = true;
                        }
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if self.is_previewing() {
                            let t = ui.input(|i| i.time);
                            render_busy_pill(ui, s.previewing_transition(), t);
                        } else if primary_button(ui, Some(IconKind::Play), s.preview_transition())
                            .clicked()
                        {
                            preview_clicked = true;
                        }
                    });
                });

                row_divider(ui);

                setting_row(ui, s.transition_duration(), |ui| {
                    if ui
                        .add(
                            egui::Slider::new(
                                &mut self.config.display.transition_duration_ms,
                                300..=2000,
                            )
                            .suffix(" ms"),
                        )
                        .changed()
                    {
                        changed = true;
                    }
                });

                if self.config.display.transition.supports_direction() {
                    ui.add_space(6.0);
                    setting_row(ui, s.transition_direction(), |ui| {
                        if let Some(d) = segmented_control(
                            ui,
                            self.config.display.transition_direction,
                            &[
                                (TransitionDirection::Left, s.direction_name(TransitionDirection::Left)),
                                (TransitionDirection::Right, s.direction_name(TransitionDirection::Right)),
                                (TransitionDirection::Up, s.direction_name(TransitionDirection::Up)),
                                (TransitionDirection::Down, s.direction_name(TransitionDirection::Down)),
                                (TransitionDirection::Random, s.direction_name(TransitionDirection::Random)),
                            ],
                            62.0,
                        ) {
                            self.config.display.transition_direction = d;
                            changed = true;
                        }
                    });
                }

                row_divider(ui);

                let categories: [(&str, &[TransitionType]); 5] = [
                    (
                        s.transition_cat_classic(),
                        &[
                            TransitionType::Fade,
                            TransitionType::Slide,
                            TransitionType::Zoom,
                            TransitionType::Wipe,
                            TransitionType::AngledWipe,
                        ],
                    ),
                    (
                        s.transition_cat_geometric(),
                        &[
                            TransitionType::CircleReveal,
                            TransitionType::OuterShrink,
                            TransitionType::ClockWipe,
                            TransitionType::DiamondReveal,
                            TransitionType::SplitCurtain,
                            TransitionType::Blinds,
                            TransitionType::GridFlip,
                            TransitionType::Hexagonalize,
                        ],
                    ),
                    (
                        s.transition_cat_fluid(),
                        &[
                            TransitionType::WaveWipe,
                            TransitionType::Ripple,
                            TransitionType::Swirl,
                            TransitionType::Morph,
                            TransitionType::Burn,
                            TransitionType::InkBleed,
                            TransitionType::LensBlur,
                            TransitionType::ZoomBlur,
                        ],
                    ),
                    (
                        s.transition_cat_3d(),
                        &[
                            TransitionType::CubeRotate,
                            TransitionType::PageCurl,
                            TransitionType::Doorway,
                            TransitionType::Pinwheel,
                        ],
                    ),
                    (
                        s.transition_cat_stylized(),
                        &[
                            TransitionType::Dissolve,
                            TransitionType::Glitch,
                            TransitionType::Pixelate,
                            TransitionType::DoomMelt,
                            TransitionType::Kaleidoscope,
                        ],
                    ),
                ];

                for (cat_idx, (cat_name, list)) in categories.iter().enumerate() {
                    if cat_idx > 0 {
                        ui.add_space(10.0);
                    }
                    ui.label(
                        RichText::new(cat_name.to_ascii_uppercase())
                            .monospace()
                            .size(10.0)
                            .extra_letter_spacing(1.1)
                            .color(theme::TEXT_MUTED),
                    );
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                        for &tr in *list {
                            let is_sel = self.config.display.transition == tr;
                            let resp = styled_button(
                                ui,
                                None,
                                s.transition_name(tr),
                                if is_sel {
                                    theme::ACCENT_FILL
                                } else {
                                    theme::BG_CONTROL
                                },
                                if is_sel {
                                    Color32::WHITE
                                } else {
                                    theme::BG_CONTROL_HOVER
                                },
                                if is_sel {
                                    theme::ACCENT_FILL
                                } else {
                                    theme::BORDER_HAIRLINE
                                },
                                if is_sel {
                                    Color32::WHITE
                                } else {
                                    Color32::from_rgb(92, 92, 102)
                                },
                                if is_sel {
                                    theme::ACCENT_INK
                                } else {
                                    theme::TEXT_PRIMARY
                                },
                                theme::TEXT_SECONDARY,
                                27.0,
                            );
                            if resp.clicked() {
                                self.config.display.transition = tr;
                                changed = true;
                            }
                        }
                    });
                }
            });
        });

        if changed {
            self.push_config();
        }
        if preview_clicked {
            self.send_cmd(IpcCommand::PreviewTransition);
        }
    }

    // -----------------------------------------------------------------------
    // 6. Video & Performance Tab
    // -----------------------------------------------------------------------

    fn render_video_tab(&mut self, ui: &mut Ui, s: Strings) {
        let mut changed = false;

        centered_settings_container(ui, |ui| {
            // Subtle status strip
            let (bg, border, dot_c, msg) = if self.ffmpeg_available {
                (
                    theme::BG_SURFACE,
                    theme::BORDER_HAIRLINE,
                    theme::STATUS_LIVE,
                    s.ffmpeg_available(),
                )
            } else {
                (
                    theme::OCHRE_BG,
                    theme::OCHRE,
                    theme::OCHRE,
                    s.ffmpeg_missing(),
                )
            };
            Frame::new()
                .fill(bg)
                .stroke(Stroke::new(1.0_f32, border))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(14, 10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let (dr, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                        ui.painter().circle_filled(dr.center(), 3.5, dot_c);
                        ui.label(RichText::new(msg).size(12.5).color(theme::TEXT_PRIMARY));
                    });
                });

            ui.add_space(12.0);

            section_card(ui, s.tab_video(), None, |ui| {
                if behavior_toggle_row(ui, s.mute_video(), None, &mut self.config.video.muted) {
                    changed = true;
                }
                if !self.config.video.muted {
                    ui.add_space(6.0);
                    setting_row(ui, s.volume(), |ui| {
                        let mut pct = (self.config.video.volume * 100.0).round() as u32;
                        let resp = ui.add(egui::Slider::new(&mut pct, 0..=100).suffix("%"));
                        if resp.changed() || resp.drag_stopped() {
                            self.send_volume_throttled((pct as f32) / 100.0, resp.drag_stopped());
                        }
                    });
                }
                row_divider(ui);
                setting_row(ui, s.fps_limit(), |ui| {
                    if let Some(fps) = segmented_control(
                        ui,
                        self.config.video.fps_limit,
                        &[(30, "30 FPS"), (60, "60 FPS")],
                        84.0,
                    ) {
                        self.config.video.fps_limit = fps;
                        changed = true;
                    }
                });
                row_divider(ui);
                if behavior_toggle_row(
                    ui,
                    s.hardware_decode(),
                    None,
                    &mut self.config.video.hardware_decode,
                ) {
                    changed = true;
                }
            });

            ui.add_space(12.0);

            section_card(ui, s.auto_pause_header(), None, |ui| {
                if behavior_toggle_row(
                    ui,
                    s.pause_fullscreen(),
                    None,
                    &mut self.config.video.pause_on_fullscreen,
                ) {
                    changed = true;
                }
                row_divider(ui);
                if behavior_toggle_row(
                    ui,
                    s.pause_lock(),
                    None,
                    &mut self.config.video.pause_on_lock,
                ) {
                    changed = true;
                }
                row_divider(ui);
                if behavior_toggle_row(
                    ui,
                    s.pause_battery(),
                    None,
                    &mut self.config.video.pause_on_battery,
                ) {
                    changed = true;
                }
            });
        });

        if changed {
            self.push_config();
        }
    }

    // -----------------------------------------------------------------------
    // 7. Shortcuts Tab
    // -----------------------------------------------------------------------

    fn render_shortcuts_tab(&mut self, ui: &mut Ui, ctx: &egui::Context, s: Strings) {
        if let Some(target_action) = self.recording_hotkey {
            let mut captured: Option<String> = None;
            let mut cancelled = false;
            ctx.input(|i| {
                for ev in &i.events {
                    if let egui::Event::Key {
                        key,
                        pressed: true,
                        modifiers,
                        ..
                    } = ev
                    {
                        if *key == egui::Key::Escape {
                            cancelled = true;
                            break;
                        }
                        if let Some(spec) = hotkey_spec::format_egui_hotkey(*modifiers, *key) {
                            captured = Some(spec);
                            break;
                        }
                    }
                }
            });
            if cancelled {
                self.recording_hotkey = None;
            } else if let Some(spec) = captured {
                target_action.set(&mut self.config.shortcuts, spec);
                self.recording_hotkey = None;
                self.push_config();
            }
        }

        centered_settings_container(ui, |ui| {
            let mut do_reset = false;
            section_card(ui, s.tab_shortcuts(), Some(s.shortcuts_desc()), |ui| {
                for (idx, action) in HotkeyAction::ALL.iter().enumerate() {
                    if idx > 0 {
                        row_divider(ui);
                    }
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(s.hotkey_action_name(*action))
                                .size(13.0)
                                .color(theme::TEXT_PRIMARY),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let is_rec = self.recording_hotkey == Some(*action);
                            if ghost_button(ui, None, s.record()).clicked() {
                                self.recording_wallpaper_hotkey = None;
                                self.recording_hotkey = if is_rec { None } else { Some(*action) };
                            }
                            ui.add_space(8.0);
                            if is_rec {
                                render_keycaps(ui, s.press_keys(), true);
                            } else {
                                render_keycaps(ui, action.get(&self.config.shortcuts), false);
                            }
                        });
                    });
                }

                row_divider(ui);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ghost_button(ui, None, s.reset_defaults()).clicked() {
                        do_reset = true;
                    }
                });
            });

            if do_reset {
                self.config.shortcuts = ShortcutsConfig::default();
                self.recording_hotkey = None;
                self.push_config();
            }

            if !self.hotkey_warnings.is_empty() || !self.wallpaper_hotkey_warnings.is_empty() {
                ui.add_space(12.0);
                Frame::new()
                    .fill(theme::CRIMSON_BG)
                    .stroke(Stroke::new(1.0_f32, theme::CRIMSON))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(14, 10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(
                            RichText::new(s.hotkey_conflict_header())
                                .strong()
                                .color(theme::CRIMSON),
                        );
                        for (action, msg) in &self.hotkey_warnings {
                            ui.label(
                                RichText::new(format!(
                                    "- {}: {msg}",
                                    s.hotkey_action_name(*action)
                                ))
                                .size(12.0)
                                .color(theme::TEXT_PRIMARY),
                            );
                        }
                        for (path, msg) in &self.wallpaper_hotkey_warnings {
                            let name = path
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or("Wallpaper");
                            ui.label(
                                RichText::new(format!("- {name}: {msg}"))
                                    .size(12.0)
                                    .color(theme::TEXT_PRIMARY),
                            );
                        }
                    });
            }

            ui.add_space(12.0);

            let shortcuts_snapshot = self.config.library.wallpaper_shortcuts.clone();
            let mut rec_target: Option<PathBuf> = None;
            let mut clear_target: Option<PathBuf> = None;

            section_card(
                ui,
                s.wallpaper_shortcuts_header(),
                Some(s.wallpaper_shortcuts_desc()),
                |ui| {
                    if shortcuts_snapshot.is_empty() {
                        ui.label(
                            RichText::new(s.no_wallpaper_shortcuts())
                                .size(12.5)
                                .color(theme::TEXT_MUTED),
                        );
                    } else {
                        for (idx, ws) in shortcuts_snapshot.iter().enumerate() {
                            if idx > 0 {
                                row_divider(ui);
                            }
                            let name = ws
                                .path
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or("Wallpaper");
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(name)
                                        .size(13.0)
                                        .color(theme::TEXT_PRIMARY),
                                )
                                .on_hover_text(ws.path.display().to_string());
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if icon_button(
                                            ui,
                                            IconKind::Trash,
                                            26.0,
                                            13.0,
                                            theme::CRIMSON,
                                            theme::CRIMSON_BG,
                                            s.clear_shortcut(),
                                        )
                                        .clicked()
                                        {
                                            clear_target = Some(ws.path.clone());
                                        }
                                        if ghost_button(ui, None, s.record()).clicked() {
                                            rec_target = Some(ws.path.clone());
                                        }
                                        ui.add_space(6.0);
                                        render_keycaps(ui, &ws.shortcut, true);
                                    },
                                );
                            });
                        }
                    }
                },
            );

            if let Some(p) = rec_target {
                self.recording_hotkey = None;
                self.recording_wallpaper_hotkey = Some(p);
            }
            if let Some(p) = clear_target {
                self.config.set_wallpaper_shortcut(&p, None);
                self.push_config();
            }
        });
    }

    // -----------------------------------------------------------------------
    // 8. General Tab
    // -----------------------------------------------------------------------

    fn render_general_tab(&mut self, ui: &mut Ui, s: Strings) {
        let mut changed = false;
        let mut add_folder_clicked = false;
        let mut rescan_clicked = false;
        let mut remove_idx: Option<usize> = None;

        centered_settings_container(ui, |ui| {
            section_card(ui, s.tab_general(), None, |ui| {
                if behavior_toggle_row(
                    ui,
                    s.start_with_windows(),
                    None,
                    &mut self.config.general.start_with_windows,
                ) {
                    changed = true;
                }
                row_divider(ui);
                setting_row(ui, s.language_label(), |ui| {
                    if let Some(lang) = segmented_control(
                        ui,
                        self.config.general.language,
                        &[
                            (Language::English, "English"),
                            (Language::Indonesian, "Bahasa Indonesia"),
                        ],
                        108.0,
                    ) {
                        self.config.general.language = lang;
                        changed = true;
                    }
                });
            });

            ui.add_space(12.0);

            let managed_dir = platform::wallpapers_dir();
            section_card(
                ui,
                s.managed_folder_label(),
                Some(s.managed_folder_desc()),
                |ui| {
                    ui.horizontal_wrapped(|ui| {
                        Frame::new()
                            .fill(theme::BG_WELL)
                            .stroke(Stroke::new(1.0_f32, theme::BORDER_HAIRLINE))
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(Margin::symmetric(10, 6))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(managed_dir.display().to_string())
                                        .monospace()
                                        .size(11.5)
                                        .color(theme::TEXT_PRIMARY),
                                );
                            });
                        if ghost_button(ui, Some(IconKind::Folder), s.open_config_folder()).clicked()
                        {
                            let _ = std::fs::create_dir_all(&managed_dir);
                            platform::open_folder(&managed_dir);
                        }
                    });
                },
            );

            ui.add_space(12.0);

            section_card(
                ui,
                s.watched_folders(),
                Some(s.watched_folders_desc()),
                |ui| {
                    ui.horizontal(|ui| {
                        if ghost_button(
                            ui,
                            Some(IconKind::Folder),
                            s.add_folder().trim_start_matches("+ "),
                        )
                        .clicked()
                        {
                            add_folder_clicked = true;
                        }
                        if self.is_rescanning() {
                            let t = ui.input(|i| i.time);
                            render_busy_pill(ui, s.rescanning_folders(), t);
                        } else if ghost_button(ui, None, s.rescan_folders()).clicked() {
                            rescan_clicked = true;
                        }
                    });
                    ui.add_space(8.0);
                    if self.config.general.watched_folders.is_empty() {
                        ui.label(
                            RichText::new(s.no_watched_folders())
                                .size(12.0)
                                .color(theme::TEXT_MUTED),
                        );
                    } else {
                        for (idx, folder) in self.config.general.watched_folders.iter().enumerate()
                        {
                            if idx > 0 {
                                row_divider(ui);
                            }
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(folder.display().to_string())
                                        .monospace()
                                        .size(11.5)
                                        .color(theme::TEXT_SECONDARY),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if icon_button(
                                            ui,
                                            IconKind::Trash,
                                            24.0,
                                            12.0,
                                            theme::CRIMSON,
                                            theme::CRIMSON_BG,
                                            s.remove(),
                                        )
                                        .clicked()
                                        {
                                            remove_idx = Some(idx);
                                        }
                                    },
                                );
                            });
                        }
                    }
                },
            );

            ui.add_space(10.0);
            ui.label(
                RichText::new(if self.portable_mode {
                    s.portable_mode_active()
                } else {
                    s.portable_mode_standard()
                })
                .size(11.5)
                .color(theme::TEXT_MUTED),
            );
        });

        if add_folder_clicked {
            if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                self.handle_add_paths(vec![dir], false);
            }
        }
        if rescan_clicked {
            self.send_cmd(IpcCommand::RescanFolders);
        }
        if let Some(idx) = remove_idx {
            self.config.general.watched_folders.remove(idx);
            changed = true;
        }
        if changed {
            self.push_config();
        }
    }

    // -----------------------------------------------------------------------
    // 9. About Tab
    // -----------------------------------------------------------------------

    fn render_about_tab(&mut self, ui: &mut Ui, s: Strings) {
        let cfg_path = Config::config_path();
        let wp_dir = platform::wallpapers_dir();

        centered_settings_container(ui, |ui| {
            section_card(ui, "Vellum", Some(s.about_tagline()), |ui| {
                setting_row(ui, s.version_label(), |ui| {
                    ui.label(
                        RichText::new(env!("CARGO_PKG_VERSION"))
                            .monospace()
                            .strong()
                            .color(theme::TEXT_PRIMARY),
                    );
                });
                row_divider(ui);
                setting_row(ui, s.config_location(), |ui| {
                    ui.label(
                        RichText::new(cfg_path.display().to_string())
                            .monospace()
                            .size(11.5)
                            .color(theme::TEXT_SECONDARY),
                    );
                    if ghost_button(ui, Some(IconKind::Folder), s.open_config_folder()).clicked() {
                        if let Some(dir) = cfg_path.parent() {
                            platform::open_folder(dir);
                        }
                    }
                });
                row_divider(ui);
                setting_row(ui, s.managed_folder_label(), |ui| {
                    ui.label(
                        RichText::new(wp_dir.display().to_string())
                            .monospace()
                            .size(11.5)
                            .color(theme::TEXT_SECONDARY),
                    );
                    if ghost_button(ui, Some(IconKind::Folder), s.open_config_folder()).clicked() {
                        let _ = std::fs::create_dir_all(&wp_dir);
                        platform::open_folder(&wp_dir);
                    }
                });
                row_divider(ui);
                setting_row(ui, s.displays_label(), |ui| {
                    ui.label(
                        RichText::new(s.displays_detected(self.monitors.len()))
                            .color(theme::TEXT_PRIMARY),
                    );
                });
            });

            ui.add_space(12.0);
            Frame::new()
                .fill(theme::BG_SURFACE)
                .stroke(Stroke::new(1.0_f32, theme::BORDER_HAIRLINE))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(14, 10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let (dr, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                        ui.painter()
                            .circle_filled(dr.center(), 3.5, theme::STATUS_LIVE);
                        ui.label(
                            RichText::new(s.privacy_note())
                                .size(12.5)
                                .color(theme::TEXT_SECONDARY),
                        );
                    });
                });
        });
    }
}

impl eframe::App for VellumUiApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.thumbs.poll(ctx);
        self.poll_async_events();

        if self.last_sync.elapsed() >= Duration::from_millis(1500) {
            self.sync_from_daemon();
        }
        if self.has_active_loading() {
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(Duration::from_millis(1500));
        }

        let is_hovering_files = ctx.input(|i| !i.raw.hovered_files.is_empty());
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if !dropped.is_empty() {
            self.handle_add_paths(dropped, true);
        }

        let s = Strings::new(self.config.general.language);

        // 1. Balanced 3-slot Top Navigation Bar (exact JustClock pattern)
        egui::TopBottomPanel::top("vellum_top_nav")
            .exact_height(56.0)
            .resizable(false)
            .frame(
                Frame::new()
                    .fill(theme::BG_HEADER)
                    .inner_margin(Margin::symmetric(20, 10)),
            )
            .show(ctx, |ui| {
                self.render_top_nav(ui, s);
            });

        // 2. Bottom Monochrome Playback Dock
        egui::TopBottomPanel::bottom("vellum_playback_bar")
            .exact_height(56.0)
            .resizable(false)
            .frame(
                Frame::new()
                    .fill(theme::BG_HEADER)
                    .inner_margin(Margin::symmetric(20, 8)),
            )
            .show(ctx, |ui| {
                self.render_bottom_bar(ui, s);
            });

        // 3. Playlists Left Rail ONLY when on Library tab (Settings tabs get full clean centered canvas!)
        if self.tab == Tab::Library {
            egui::SidePanel::left("vellum_playlists_rail")
                .resizable(false)
                .exact_width(204.0)
                .frame(
                    Frame::new()
                        .fill(theme::BG_HEADER)
                        .inner_margin(Margin::symmetric(12, 12))
                        .stroke(Stroke::new(1.0_f32, theme::BORDER_HAIRLINE)),
                )
                .show(ctx, |ui| {
                    self.render_playlists_rail(ui, s);
                });
        }

        // 4. Main Content Area
        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(theme::BG_WINDOW)
                    .inner_margin(Margin::symmetric(22, 18)),
            )
            .show(ctx, |ui| {
                if self.initial_sync_done && !self.daemon_online {
                    Frame::new()
                        .fill(theme::OCHRE_BG)
                        .stroke(Stroke::new(1.0_f32, theme::OCHRE))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(14, 8))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                let (dr, _) =
                                    ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                                ui.painter().circle_filled(dr.center(), 3.5, theme::OCHRE);
                                ui.label(
                                    RichText::new(s.daemon_offline_banner())
                                        .size(12.0)
                                        .color(theme::TEXT_PRIMARY),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if primary_button(
                                            ui,
                                            Some(IconKind::Play),
                                            s.start_daemon(),
                                        )
                                        .clicked()
                                        {
                                            self.start_background_daemon();
                                        }
                                    },
                                );
                            });
                        });
                    ui.add_space(12.0);
                }

                match self.tab {
                    Tab::Library => self.render_library_tab(ui, ctx, s),
                    Tab::Display => self.render_display_tab(ui, s),
                    Tab::Video => self.render_video_tab(ui, s),
                    Tab::Shortcuts => self.render_shortcuts_tab(ui, ctx, s),
                    Tab::General => self.render_general_tab(ui, s),
                    Tab::About => self.render_about_tab(ui, s),
                }
            });

        // Drag-and-drop overlay
        if is_hovering_files {
            let screen = ctx.screen_rect();
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::new("vellum_drop_overlay"),
            ));
            painter.rect_filled(
                screen,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(15, 15, 18, 224),
            );
            let inner = screen.shrink(28.0);
            painter.rect_stroke(
                inner,
                CornerRadius::same(14),
                Stroke::new(1.5_f32, theme::BORDER_ACTIVE),
                egui::StrokeKind::Inside,
            );
            painter.text(
                inner.center(),
                egui::Align2::CENTER_CENTER,
                s.drop_overlay_hint(),
                FontId::proportional(17.0),
                theme::TEXT_PRIMARY,
            );
        }

        // Floating modal for recording custom per-wallpaper shortcut
        if let Some(target_path) = self.recording_wallpaper_hotkey.clone() {
            let mut captured: Option<String> = None;
            let mut cancelled = false;
            ctx.input(|i| {
                for ev in &i.events {
                    if let egui::Event::Key {
                        key,
                        pressed: true,
                        modifiers,
                        ..
                    } = ev
                    {
                        if *key == egui::Key::Escape {
                            cancelled = true;
                            break;
                        }
                        if let Some(spec) = hotkey_spec::format_egui_hotkey(*modifiers, *key) {
                            captured = Some(spec);
                            break;
                        }
                    }
                }
            });

            if cancelled {
                self.recording_wallpaper_hotkey = None;
            } else if let Some(spec) = captured {
                self.config
                    .set_wallpaper_shortcut(&target_path, Some(spec.clone()));
                self.recording_wallpaper_hotkey = None;
                self.push_config();
                self.set_toast(format!("Shortcut assigned: {spec}"));
            } else {
                let name = target_path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("Wallpaper")
                    .to_string();
                let current_sc = self
                    .config
                    .get_wallpaper_shortcut(&target_path)
                    .map(|v| v.to_string());

                egui::Window::new(s.set_shortcut())
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                    .show(ctx, |ui| {
                        ui.set_min_width(360.0);
                        ui.label(
                            RichText::new(&name)
                                .strong()
                                .size(14.0)
                                .color(theme::TEXT_PRIMARY),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(s.recording_wallpaper_shortcut())
                                .size(12.0)
                                .color(theme::TEXT_SECONDARY),
                        );
                        ui.add_space(10.0);
                        Frame::new()
                            .fill(theme::BG_WELL)
                            .stroke(Stroke::new(1.0_f32, theme::BORDER_ACTIVE))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::symmetric(14, 12))
                            .show(ui, |ui| {
                                ui.centered_and_justified(|ui| {
                                    ui.label(
                                        RichText::new(s.press_keys())
                                            .monospace()
                                            .strong()
                                            .color(theme::TEXT_PRIMARY),
                                    );
                                });
                            });
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            if current_sc.is_some()
                                && danger_button(ui, Some(IconKind::Trash), s.clear_shortcut())
                                    .clicked()
                            {
                                self.config.set_wallpaper_shortcut(&target_path, None);
                                self.recording_wallpaper_hotkey = None;
                                self.push_config();
                            }
                            if ghost_button(ui, None, s.cancel()).clicked() {
                                self.recording_wallpaper_hotkey = None;
                            }
                        });
                    });
            }
        }
    }
}
