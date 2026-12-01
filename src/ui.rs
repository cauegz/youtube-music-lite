//! Interface `egui` moderna e integração com o backend.

use std::time::Duration;

use eframe::egui::{
    self, Color32, CornerRadius, FontFamily, FontId, Margin, Pos2, Rect, Sense, Stroke, StrokeKind,
    Vec2,
};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};

use crate::models::{
    AppCache, AppCommand, AppConfig, Playlist, RepeatMode, Track, UiEvent, format_duration,
};

// Paleta visual inspirada no YouTube Music (Dark Modern)
const BG_DEEP: Color32 = Color32::from_rgb(13, 13, 18);
const BG_PANEL: Color32 = Color32::from_rgb(20, 20, 27);
const BG_SURFACE: Color32 = Color32::from_rgb(27, 27, 37);
const BG_INPUT: Color32 = Color32::from_rgb(16, 16, 22);
const BG_HOVER: Color32 = Color32::from_rgb(36, 36, 50);
const BG_ACTIVE: Color32 = Color32::from_rgb(46, 46, 64);
const BORDER_SUBTLE: Color32 = Color32::from_rgb(42, 42, 58);

const ACCENT: Color32 = Color32::from_rgb(255, 46, 85);
const ACCENT_HOVER: Color32 = Color32::from_rgb(255, 74, 108);
const ACCENT_SOFT: Color32 = Color32::from_rgba_premultiplied(44, 12, 20, 255);
const ACCENT_BORDER: Color32 = Color32::from_rgb(130, 32, 54);

const TEXT_PRIMARY: Color32 = Color32::from_rgb(244, 245, 250);
const TEXT_SECONDARY: Color32 = Color32::from_rgb(158, 162, 180);
const TEXT_MUTED: Color32 = Color32::from_rgb(104, 108, 126);

const COLOR_SUCCESS: Color32 = Color32::from_rgb(72, 214, 138);
const COLOR_WARNING: Color32 = Color32::from_rgb(242, 186, 78);
const COLOR_ERROR: Color32 = Color32::from_rgb(255, 96, 112);

/// Configura o tema escuro moderno da aplicação no contexto `egui`.
pub fn configure_theme(ctx: &egui::Context) {
    ctx.set_visuals(egui::Visuals::dark());
    let mut style = (*ctx.style_of(egui::Theme::Dark)).clone();

    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(10.0, 6.0);
    style.spacing.slider_rail_height = 5.0;
    style.spacing.scroll.bar_width = 6.0;
    style.spacing.scroll.bar_inner_margin = 2.0;
    style.spacing.scroll.bar_outer_margin = 2.0;

    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BG_DEEP;
    visuals.window_fill = BG_PANEL;
    visuals.extreme_bg_color = BG_INPUT;
    visuals.faint_bg_color = BG_SURFACE;
    visuals.override_text_color = None;

    visuals.selection.bg_fill = ACCENT;
    visuals.selection.stroke = Stroke::new(1.0, Color32::WHITE);

    visuals.widgets.noninteractive.bg_fill = BG_SURFACE;
    visuals.widgets.noninteractive.weak_bg_fill = BG_SURFACE;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER_SUBTLE);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT_SECONDARY);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(8);

    visuals.widgets.inactive.bg_fill = BG_SURFACE;
    visuals.widgets.inactive.weak_bg_fill = BG_SURFACE;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER_SUBTLE);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT_PRIMARY);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(8);

    visuals.widgets.hovered.bg_fill = BG_HOVER;
    visuals.widgets.hovered.weak_bg_fill = BG_HOVER;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, Color32::from_rgb(68, 68, 92));
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.2, Color32::WHITE);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(8);

    visuals.widgets.active.bg_fill = BG_ACTIVE;
    visuals.widgets.active.weak_bg_fill = BG_ACTIVE;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, ACCENT);
    visuals.widgets.active.fg_stroke = Stroke::new(1.5, Color32::WHITE);
    visuals.widgets.active.corner_radius = CornerRadius::same(8);

    visuals.widgets.open.bg_fill = BG_ACTIVE;
    visuals.widgets.open.weak_bg_fill = BG_ACTIVE;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0, ACCENT);
    visuals.widgets.open.fg_stroke = Stroke::new(1.2, Color32::WHITE);
    visuals.widgets.open.corner_radius = CornerRadius::same(8);

    style.visuals = visuals;
    ctx.set_style_of(egui::Theme::Dark, style.clone());
    ctx.set_style_of(egui::Theme::Light, style);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveTab {
    Playlists,
    Tracks,
    Downloads,
    Search,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PlayerIcon {
    Prev,
    Play,
    Pause,
    Next,
}

fn paint_brand_logo(painter: &egui::Painter, center: Pos2, radius: f32) {
    painter.circle_filled(center, radius, ACCENT);
    painter.circle_stroke(
        center,
        radius * 0.62,
        Stroke::new(1.3, Color32::from_rgba_unmultiplied(255, 255, 255, 210)),
    );
    let r = radius * 0.34;
    let pts = vec![
        Pos2::new(center.x - r * 0.65, center.y - r),
        Pos2::new(center.x + r * 1.05, center.y),
        Pos2::new(center.x - r * 0.65, center.y + r),
    ];
    painter.add(egui::Shape::convex_polygon(
        pts,
        Color32::WHITE,
        Stroke::NONE,
    ));
}

fn paint_search_icon(painter: &egui::Painter, center: Pos2, color: Color32) {
    let r = 4.8;
    let circle_c = Pos2::new(center.x - 1.2, center.y - 1.2);
    painter.circle_stroke(circle_c, r, Stroke::new(1.6, color));
    painter.line_segment(
        [
            Pos2::new(circle_c.x + r * 0.72, circle_c.y + r * 0.72),
            Pos2::new(center.x + 5.6, center.y + 5.6),
        ],
        Stroke::new(1.8, color),
    );
}

fn paint_music_note(painter: &egui::Painter, center: Pos2, color: Color32) {
    let left_head = Pos2::new(center.x - 3.8, center.y + 3.8);
    let right_head = Pos2::new(center.x + 2.8, center.y + 2.4);
    painter.circle_filled(left_head, 2.5, color);
    painter.circle_filled(right_head, 2.5, color);
    let stroke = Stroke::new(1.6, color);
    painter.line_segment(
        [
            Pos2::new(left_head.x + 1.8, left_head.y),
            Pos2::new(left_head.x + 1.8, center.y - 4.8),
        ],
        stroke,
    );
    painter.line_segment(
        [
            Pos2::new(right_head.x + 1.8, right_head.y),
            Pos2::new(right_head.x + 1.8, center.y - 6.0),
        ],
        stroke,
    );
    painter.line_segment(
        [
            Pos2::new(left_head.x + 1.8, center.y - 4.8),
            Pos2::new(right_head.x + 1.8, center.y - 6.0),
        ],
        Stroke::new(2.2, color),
    );
}

fn paint_playlist_glyph(painter: &egui::Painter, center: Pos2, color: Color32) {
    let stroke = Stroke::new(1.6, color);
    painter.line_segment(
        [
            Pos2::new(center.x - 6.0, center.y - 4.5),
            Pos2::new(center.x + 5.5, center.y - 4.5),
        ],
        stroke,
    );
    painter.line_segment(
        [
            Pos2::new(center.x - 6.0, center.y),
            Pos2::new(center.x + 2.5, center.y),
        ],
        stroke,
    );
    painter.line_segment(
        [
            Pos2::new(center.x - 6.0, center.y + 4.5),
            Pos2::new(center.x + 0.5, center.y + 4.5),
        ],
        stroke,
    );
    let pts = vec![
        Pos2::new(center.x + 2.8, center.y + 1.2),
        Pos2::new(center.x + 7.0, center.y + 3.8),
        Pos2::new(center.x + 2.8, center.y + 6.4),
    ];
    painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
}

fn paint_folder_glyph(painter: &egui::Painter, center: Pos2, color: Color32) {
    let body = Rect::from_min_max(
        Pos2::new(center.x - 6.5, center.y - 3.0),
        Pos2::new(center.x + 6.5, center.y + 5.5),
    );
    let tab = Rect::from_min_max(
        Pos2::new(center.x - 6.5, center.y - 5.5),
        Pos2::new(center.x - 0.5, center.y - 2.5),
    );
    painter.rect_filled(tab, 2.0, color);
    painter.rect_stroke(body, 2.0, Stroke::new(1.6, color), StrokeKind::Inside);
}

fn paint_chevron_right(painter: &egui::Painter, center: Pos2, color: Color32) {
    let stroke = Stroke::new(1.7, color);
    painter.line_segment(
        [
            Pos2::new(center.x - 2.5, center.y - 4.5),
            Pos2::new(center.x + 2.5, center.y),
        ],
        stroke,
    );
    painter.line_segment(
        [
            Pos2::new(center.x + 2.5, center.y),
            Pos2::new(center.x - 2.5, center.y + 4.5),
        ],
        stroke,
    );
}

fn close_icon_button(ui: &mut egui::Ui, color: Color32, tooltip: &str) -> egui::Response {
    let size = Vec2::splat(20.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    if ui.is_rect_visible(rect) {
        if response.hovered() {
            ui.painter().circle_filled(rect.center(), 9.0, BG_HOVER);
        }
        let c = rect.center();
        let d = 3.8;
        let stroke = Stroke::new(
            1.6,
            if response.hovered() {
                Color32::WHITE
            } else {
                color
            },
        );
        ui.painter().line_segment(
            [Pos2::new(c.x - d, c.y - d), Pos2::new(c.x + d, c.y + d)],
            stroke,
        );
        ui.painter().line_segment(
            [Pos2::new(c.x + d, c.y - d), Pos2::new(c.x - d, c.y + d)],
            stroke,
        );
    }
    response.on_hover_text(tooltip)
}

fn back_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    let resp = ui.button(format!("   {label}"));
    if ui.is_rect_visible(resp.rect) {
        let c = Pos2::new(resp.rect.left() + 14.0, resp.rect.center().y);
        let color = if resp.hovered() {
            Color32::WHITE
        } else {
            TEXT_PRIMARY
        };
        let stroke = Stroke::new(1.6, color);
        ui.painter().line_segment(
            [Pos2::new(c.x - 4.5, c.y), Pos2::new(c.x + 4.5, c.y)],
            stroke,
        );
        ui.painter().line_segment(
            [Pos2::new(c.x - 4.5, c.y), Pos2::new(c.x - 0.5, c.y - 3.8)],
            stroke,
        );
        ui.painter().line_segment(
            [Pos2::new(c.x - 4.5, c.y), Pos2::new(c.x - 0.5, c.y + 3.8)],
            stroke,
        );
    }
    resp
}

fn paint_equalizer(painter: &egui::Painter, center: Pos2, paused: bool, color: Color32) {
    let bar_w = 2.4;
    let heights = if paused {
        [5.0, 5.0, 5.0]
    } else {
        [7.5, 12.0, 9.0]
    };
    let offsets = [-4.2, 0.0, 4.2];
    let bottom = center.y + 6.0;
    for (dx, h) in offsets.into_iter().zip(heights) {
        let rect = Rect::from_min_max(
            Pos2::new(center.x + dx - bar_w * 0.5, bottom - h),
            Pos2::new(center.x + dx + bar_w * 0.5, bottom),
        );
        painter.rect_filled(rect, 1.2, color);
    }
}

fn paint_volume_icon(painter: &egui::Painter, center: Pos2, volume: f32, color: Color32) {
    let body = Rect::from_min_max(
        Pos2::new(center.x - 6.5, center.y - 2.5),
        Pos2::new(center.x - 3.5, center.y + 2.5),
    );
    painter.rect_filled(body, 1.0, color);
    let cone = vec![
        Pos2::new(center.x - 4.0, center.y - 2.5),
        Pos2::new(center.x - 0.2, center.y - 5.8),
        Pos2::new(center.x - 0.2, center.y + 5.8),
        Pos2::new(center.x - 4.0, center.y + 2.5),
    ];
    painter.add(egui::Shape::convex_polygon(cone, color, Stroke::NONE));

    let stroke = Stroke::new(1.5, color);
    if volume <= 0.5 {
        painter.line_segment(
            [
                Pos2::new(center.x + 2.0, center.y - 2.8),
                Pos2::new(center.x + 6.5, center.y + 2.8),
            ],
            stroke,
        );
        painter.line_segment(
            [
                Pos2::new(center.x + 6.5, center.y - 2.8),
                Pos2::new(center.x + 2.0, center.y + 2.8),
            ],
            stroke,
        );
    } else {
        painter.line_segment(
            [
                Pos2::new(center.x + 2.4, center.y - 2.6),
                Pos2::new(center.x + 2.4, center.y + 2.6),
            ],
            stroke,
        );
        if volume >= 50.0 {
            painter.line_segment(
                [
                    Pos2::new(center.x + 5.2, center.y - 4.6),
                    Pos2::new(center.x + 5.2, center.y + 4.6),
                ],
                stroke,
            );
        }
    }
}

fn transport_button(
    ui: &mut egui::Ui,
    icon: PlayerIcon,
    hero: bool,
    enabled: bool,
    tooltip: &str,
) -> egui::Response {
    let side = if hero { 38.0 } else { 32.0 };
    let size = Vec2::splat(side);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);

    if ui.is_rect_visible(rect) {
        let c = rect.center();
        let radius = side * 0.5;

        let (bg_fill, fg_color) = if hero {
            if !enabled {
                (BG_SURFACE, TEXT_MUTED)
            } else if response.is_pointer_button_down_on() {
                (Color32::from_rgb(220, 34, 70), Color32::WHITE)
            } else if response.hovered() {
                (ACCENT_HOVER, Color32::WHITE)
            } else {
                (ACCENT, Color32::WHITE)
            }
        } else if !enabled {
            (Color32::TRANSPARENT, TEXT_MUTED)
        } else if response.is_pointer_button_down_on() {
            (BG_ACTIVE, Color32::WHITE)
        } else if response.hovered() {
            (BG_HOVER, Color32::WHITE)
        } else {
            (Color32::TRANSPARENT, TEXT_PRIMARY)
        };

        if bg_fill != Color32::TRANSPARENT {
            ui.painter().circle_filled(c, radius, bg_fill);
        }
        if hero && !enabled {
            ui.painter()
                .circle_stroke(c, radius, Stroke::new(1.0, BORDER_SUBTLE));
        }

        let half = if hero { 6.5 } else { 5.5 };
        match icon {
            PlayerIcon::Play => {
                let pts = vec![
                    Pos2::new(c.x - half * 0.65, c.y - half),
                    Pos2::new(c.x + half * 0.95, c.y),
                    Pos2::new(c.x - half * 0.65, c.y + half),
                ];
                ui.painter()
                    .add(egui::Shape::convex_polygon(pts, fg_color, Stroke::NONE));
            }
            PlayerIcon::Pause => {
                let bar_w = if hero { 3.4 } else { 3.0 };
                let gap = 2.2;
                let left = Rect::from_min_max(
                    Pos2::new(c.x - gap - bar_w, c.y - half),
                    Pos2::new(c.x - gap, c.y + half),
                );
                let right = Rect::from_min_max(
                    Pos2::new(c.x + gap, c.y - half),
                    Pos2::new(c.x + gap + bar_w, c.y + half),
                );
                ui.painter().rect_filled(left, 1.2, fg_color);
                ui.painter().rect_filled(right, 1.2, fg_color);
            }
            PlayerIcon::Prev => {
                let bar = Rect::from_min_max(
                    Pos2::new(c.x - 6.2, c.y - half),
                    Pos2::new(c.x - 4.0, c.y + half),
                );
                ui.painter().rect_filled(bar, 1.0, fg_color);
                let pts = vec![
                    Pos2::new(c.x + 5.5, c.y - half),
                    Pos2::new(c.x - 2.6, c.y),
                    Pos2::new(c.x + 5.5, c.y + half),
                ];
                ui.painter()
                    .add(egui::Shape::convex_polygon(pts, fg_color, Stroke::NONE));
            }
            PlayerIcon::Next => {
                let pts = vec![
                    Pos2::new(c.x - 5.5, c.y - half),
                    Pos2::new(c.x + 2.6, c.y),
                    Pos2::new(c.x - 5.5, c.y + half),
                ];
                ui.painter()
                    .add(egui::Shape::convex_polygon(pts, fg_color, Stroke::NONE));
                let bar = Rect::from_min_max(
                    Pos2::new(c.x + 4.0, c.y - half),
                    Pos2::new(c.x + 6.2, c.y + half),
                );
                ui.painter().rect_filled(bar, 1.0, fg_color);
            }
        }
    }

    response.on_hover_text(tooltip)
}

fn shuffle_toggle_button(ui: &mut egui::Ui, active: bool) -> egui::Response {
    let size = Vec2::new(32.0, 28.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    if ui.is_rect_visible(rect) {
        let c = rect.center();
        let bg = if active {
            ACCENT_SOFT
        } else if response.hovered() {
            BG_HOVER
        } else {
            Color32::TRANSPARENT
        };
        if bg != Color32::TRANSPARENT {
            ui.painter().rect_filled(rect, 7.0, bg);
        }
        if active {
            ui.painter().rect_stroke(
                rect,
                7.0,
                Stroke::new(1.0, ACCENT_BORDER),
                StrokeKind::Inside,
            );
        }

        let color = if active {
            ACCENT
        } else if response.hovered() {
            TEXT_PRIMARY
        } else {
            TEXT_SECONDARY
        };
        let stroke = Stroke::new(1.6, color);
        ui.painter().line_segment(
            [
                Pos2::new(c.x - 6.5, c.y - 4.0),
                Pos2::new(c.x + 5.5, c.y + 4.0),
            ],
            stroke,
        );
        ui.painter().line_segment(
            [
                Pos2::new(c.x - 6.5, c.y + 4.0),
                Pos2::new(c.x + 5.5, c.y - 4.0),
            ],
            stroke,
        );
        // Pontas de seta
        ui.painter().line_segment(
            [
                Pos2::new(c.x + 3.0, c.y - 4.5),
                Pos2::new(c.x + 6.0, c.y - 4.0),
            ],
            stroke,
        );
        ui.painter().line_segment(
            [
                Pos2::new(c.x + 3.0, c.y + 4.5),
                Pos2::new(c.x + 6.0, c.y + 4.0),
            ],
            stroke,
        );
    }
    let tip = if active {
        "Modo aleatório: Ativado"
    } else {
        "Modo aleatório: Desativado"
    };
    response.on_hover_text(tip)
}

fn repeat_toggle_button(ui: &mut egui::Ui, mode: RepeatMode) -> egui::Response {
    let active = mode != RepeatMode::Off;
    let size = Vec2::new(36.0, 28.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    if ui.is_rect_visible(rect) {
        let c = rect.center();
        let bg = if active {
            ACCENT_SOFT
        } else if response.hovered() {
            BG_HOVER
        } else {
            Color32::TRANSPARENT
        };
        if bg != Color32::TRANSPARENT {
            ui.painter().rect_filled(rect, 7.0, bg);
        }
        if active {
            ui.painter().rect_stroke(
                rect,
                7.0,
                Stroke::new(1.0, ACCENT_BORDER),
                StrokeKind::Inside,
            );
        }

        let color = if active {
            ACCENT
        } else if response.hovered() {
            TEXT_PRIMARY
        } else {
            TEXT_SECONDARY
        };
        let loop_rect = Rect::from_center_size(c, Vec2::new(14.0, 9.0));
        ui.painter()
            .rect_stroke(loop_rect, 3.5, Stroke::new(1.5, color), StrokeKind::Inside);

        if mode == RepeatMode::One {
            ui.painter().text(
                c,
                egui::Align2::CENTER_CENTER,
                "1",
                FontId::new(9.5, FontFamily::Proportional),
                color,
            );
        }
    }

    let tip = match mode {
        RepeatMode::Off => "Repetição: Desativada",
        RepeatMode::All => "Repetição: Todas as faixas",
        RepeatMode::One => "Repetição: Faixa atual (1)",
    };
    response.on_hover_text(tip)
}

fn accent_button(ui: &mut egui::Ui, label: &str, enabled: bool) -> egui::Response {
    let text = egui::RichText::new(label)
        .color(if enabled { Color32::WHITE } else { TEXT_MUTED })
        .strong();
    let fill = if enabled { ACCENT } else { BG_SURFACE };
    ui.add_enabled(
        enabled,
        egui::Button::new(text)
            .fill(fill)
            .stroke(Stroke::new(
                1.0,
                if enabled { ACCENT } else { BORDER_SUBTLE },
            ))
            .corner_radius(CornerRadius::same(8)),
    )
}

fn pill_toggle_button(
    ui: &mut egui::Ui,
    label: &str,
    is_open: bool,
    dot_color: Option<Color32>,
) -> egui::Response {
    let fill = if is_open { BG_ACTIVE } else { BG_SURFACE };
    let stroke = if is_open {
        Stroke::new(1.0, ACCENT)
    } else {
        Stroke::new(1.0, BORDER_SUBTLE)
    };
    let text_color = if is_open {
        Color32::WHITE
    } else {
        TEXT_SECONDARY
    };
    let display = if dot_color.is_some() {
        format!("  {label}")
    } else {
        label.to_string()
    };

    let resp = ui.add(
        egui::Button::new(egui::RichText::new(display).size(12.0).color(text_color))
            .fill(fill)
            .stroke(stroke)
            .corner_radius(CornerRadius::same(14)),
    );

    if let Some(dot) = dot_color
        && ui.is_rect_visible(resp.rect)
    {
        let dot_pos = Pos2::new(resp.rect.left() + 10.0, resp.rect.center().y);
        ui.painter().circle_filled(dot_pos, 3.2, dot);
    }

    resp
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let count = text.chars().count();
    if count <= max_chars {
        text.to_string()
    } else {
        let kept: String = text.chars().take(max_chars.saturating_sub(3)).collect();
        format!("{kept}...")
    }
}

/// Estado completo da interface gráfica `YTM-Lite`.
pub struct YtmLiteApp {
    cmd_tx: UnboundedSender<AppCommand>,
    ui_rx: UnboundedReceiver<UiEvent>,

    // Configuração e entradas editáveis
    cookies_input: String,
    search_input: String,
    manual_url_input: String,
    show_cookies_drawer: bool,
    show_url_drawer: bool,

    // Dados carregados
    playlists: Vec<Playlist>,
    selected_playlist_idx: Option<usize>,
    downloaded_tracks: Vec<Track>,
    selected_download_folder: Option<String>,
    search_results: Vec<Track>,
    active_tab: ActiveTab,

    // Estado do player
    current_track: Option<Track>,
    is_paused: bool,
    position_secs: f64,
    duration_secs: f64,
    seek_preview: Option<f64>,
    volume: f32,
    shuffle: bool,
    repeat_mode: RepeatMode,

    // Feedback não-bloqueante
    busy: bool,
    busy_message: Option<String>,
    status_notice: Option<String>,
    status_error: Option<String>,
    startup_notice: Option<String>,
    theme_applied: bool,
    shutdown_sent: bool,
}

impl YtmLiteApp {
    /// Cria a UI já populada com configuração e cache local.
    pub fn new(
        cmd_tx: UnboundedSender<AppCommand>,
        ui_rx: UnboundedReceiver<UiEvent>,
        config: &AppConfig,
        cache: &AppCache,
        downloaded_tracks: Vec<Track>,
        startup_notice: Option<String>,
    ) -> Self {
        let mut playlists = cache.library_playlists.clone();
        for manual in &config.manual_playlists {
            if !playlists.iter().any(|p| p.url == manual.url) {
                playlists.push(Playlist {
                    id: manual.id.clone(),
                    title: manual.title.clone(),
                    url: manual.url.clone(),
                    is_manual: true,
                    tracks: Vec::new(),
                });
            }
        }

        let selected_playlist_idx = config
            .last_playlist_id
            .as_ref()
            .and_then(|last_id| playlists.iter().position(|p| &p.id == last_id))
            .or(if playlists.is_empty() { None } else { Some(0) });

        let cookies_empty = config.cookies_source.trim().is_empty();

        Self {
            cmd_tx,
            ui_rx,
            cookies_input: config.cookies_source.clone(),
            search_input: String::new(),
            manual_url_input: String::new(),
            show_cookies_drawer: cookies_empty,
            show_url_drawer: false,
            playlists,
            selected_playlist_idx,
            downloaded_tracks,
            selected_download_folder: None,
            search_results: Vec::new(),
            active_tab: ActiveTab::Playlists,
            current_track: None,
            is_paused: true,
            position_secs: 0.0,
            duration_secs: 0.0,
            seek_preview: None,
            volume: config.volume.clamp(0.0, 100.0),
            shuffle: config.shuffle,
            repeat_mode: config.repeat_mode,
            busy: false,
            busy_message: None,
            status_notice: None,
            status_error: None,
            startup_notice,
            theme_applied: false,
            shutdown_sent: false,
        }
    }

    fn send_cmd(&mut self, cmd: AppCommand) {
        if self.cmd_tx.send(cmd).is_err() {
            self.status_error = Some("Canal de comunicação com o backend encerrado.".to_string());
        }
    }

    fn send_shutdown_once(&mut self) {
        if !self.shutdown_sent {
            self.shutdown_sent = true;
            let _ = self.cmd_tx.send(AppCommand::Shutdown);
        }
    }

    fn drain_events(&mut self) {
        while let Ok(event) = self.ui_rx.try_recv() {
            match event {
                UiEvent::LibraryLoaded(loaded) => {
                    let selected_id = self
                        .selected_playlist_idx
                        .and_then(|idx| self.playlists.get(idx))
                        .map(|p| p.id.clone());

                    let manual_existing: Vec<Playlist> = self
                        .playlists
                        .iter()
                        .filter(|p| p.is_manual)
                        .cloned()
                        .collect();

                    let mut merged = loaded;
                    for manual in manual_existing {
                        if !merged.iter().any(|p| p.url == manual.url) {
                            merged.push(manual);
                        }
                    }

                    // Preserva faixas já carregadas em memória quando o ID bate.
                    for item in &mut merged {
                        if item.tracks.is_empty()
                            && let Some(prev) = self.playlists.iter().find(|p| p.id == item.id)
                        {
                            item.tracks = prev.tracks.clone();
                        }
                    }

                    self.playlists = merged;
                    self.selected_playlist_idx = selected_id
                        .and_then(|id| self.playlists.iter().position(|p| p.id == id))
                        .or(if self.playlists.is_empty() {
                            None
                        } else {
                            Some(0)
                        });
                    self.status_error = None;
                }
                UiEvent::PlaylistLoaded(loaded) => {
                    if let Some(pos) = self
                        .playlists
                        .iter()
                        .position(|p| p.url == loaded.url || p.id == loaded.id)
                    {
                        self.playlists[pos] = loaded;
                        self.selected_playlist_idx = Some(pos);
                    } else {
                        self.playlists.push(loaded);
                        self.selected_playlist_idx = Some(self.playlists.len() - 1);
                    }
                    self.active_tab = ActiveTab::Tracks;
                    self.status_error = None;
                }
                UiEvent::SearchResults(tracks) => {
                    self.search_results = tracks;
                    self.active_tab = ActiveTab::Search;
                    self.status_error = None;
                }
                UiEvent::DownloadsLoaded(tracks) => {
                    self.downloaded_tracks = tracks;
                }
                UiEvent::PlaybackStarted { track } => {
                    self.duration_secs = track.duration_secs.unwrap_or(0.0);
                    self.position_secs = 0.0;
                    self.seek_preview = None;
                    self.current_track = Some(track);
                    self.is_paused = false;
                    self.status_error = None;
                }
                UiEvent::PlaybackStateChanged { paused } => {
                    self.is_paused = paused;
                }
                UiEvent::ProgressUpdated { position, duration } => {
                    if self.seek_preview.is_none() {
                        self.position_secs = position.max(0.0);
                    }
                    if duration > 0.0 {
                        self.duration_secs = duration;
                    }
                }
                UiEvent::PlaybackStopped => {
                    self.current_track = None;
                    self.is_paused = true;
                    self.position_secs = 0.0;
                    self.duration_secs = 0.0;
                    self.seek_preview = None;
                }
                UiEvent::BusyStateChanged { busy, message } => {
                    self.busy = busy;
                    self.busy_message = message;
                }
                UiEvent::Notice(msg) => {
                    self.status_notice = Some(msg);
                    self.status_error = None;
                }
                UiEvent::Error(err) => {
                    self.status_error = Some(err);
                }
            }
        }
    }

    fn render_top_panel(&mut self, ui: &mut egui::Ui) {
        let frame = egui::Frame::new()
            .fill(BG_PANEL)
            .inner_margin(Margin::symmetric(14, 10))
            .stroke(Stroke::new(1.0, BORDER_SUBTLE));

        egui::Panel::top("top_controls")
            .frame(frame)
            .show(ui, |ui| {
                // Linha 1: Marca + Ações rápidas (Cookies, + URL, Sync)
                ui.horizontal(|ui| {
                    let (logo_rect, _) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::hover());
                    if ui.is_rect_visible(logo_rect) {
                        paint_brand_logo(ui.painter(), logo_rect.center(), 10.5);
                    }
                    ui.label(
                        egui::RichText::new("YTM-Lite")
                            .size(16.0)
                            .strong()
                            .color(TEXT_PRIMARY),
                    );

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if accent_button(ui, "Sync", !self.busy)
                            .on_hover_text("Sincronizar biblioteca do YouTube Music")
                            .clicked()
                        {
                            self.send_cmd(AppCommand::SyncLibrary);
                        }

                        if pill_toggle_button(ui, "+ URL", self.show_url_drawer, None)
                            .on_hover_text(
                                "Adicionar ou carregar playlist pública/privada por link",
                            )
                            .clicked()
                        {
                            self.show_url_drawer = !self.show_url_drawer;
                        }

                        let cookie_dot = if self.cookies_input.trim().is_empty() {
                            COLOR_WARNING
                        } else {
                            COLOR_SUCCESS
                        };
                        if pill_toggle_button(
                            ui,
                            "Cookies",
                            self.show_cookies_drawer,
                            Some(cookie_dot),
                        )
                        .on_hover_text("Configurar cookies.txt ou navegador autenticado")
                        .clicked()
                        {
                            self.show_cookies_drawer = !self.show_cookies_drawer;
                        }
                    });
                });

                // Gaveta colapsável: Cookies
                if self.show_cookies_drawer {
                    ui.add_space(4.0);
                    egui::Frame::new()
                        .fill(BG_SURFACE)
                        .corner_radius(CornerRadius::same(8))
                        .stroke(Stroke::new(1.0, BORDER_SUBTLE))
                        .inner_margin(Margin::symmetric(10, 6))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new("Cookies")
                                        .size(12.0)
                                        .strong()
                                        .color(TEXT_SECONDARY),
                                );
                                let input_w = (ui.available_width() - 68.0).max(100.0);
                                let resp = ui.add(
                                    egui::TextEdit::singleline(&mut self.cookies_input)
                                        .desired_width(input_w)
                                        .hint_text("cookies.txt ou browser:firefox"),
                                );
                                let enter = resp.lost_focus()
                                    && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                if ui.button("Salvar").clicked() || enter {
                                    let value = self.cookies_input.trim().to_string();
                                    self.send_cmd(AppCommand::UpdateCookies(value));
                                    if !self.cookies_input.trim().is_empty() {
                                        self.show_cookies_drawer = false;
                                    }
                                }
                            });
                        });
                }

                // Gaveta colapsável: Adicionar Playlist URL
                if self.show_url_drawer {
                    ui.add_space(4.0);
                    egui::Frame::new()
                        .fill(BG_SURFACE)
                        .corner_radius(CornerRadius::same(8))
                        .stroke(Stroke::new(1.0, BORDER_SUBTLE))
                        .inner_margin(Margin::symmetric(10, 6))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new("URL")
                                        .size(12.0)
                                        .strong()
                                        .color(TEXT_SECONDARY),
                                );
                                let input_w = (ui.available_width() - 84.0).max(100.0);
                                let url_resp = ui.add(
                                    egui::TextEdit::singleline(&mut self.manual_url_input)
                                        .desired_width(input_w)
                                        .hint_text("https://music.youtube.com/playlist?list=..."),
                                );
                                let enter_url = url_resp.lost_focus()
                                    && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                let can_load =
                                    !self.busy && !self.manual_url_input.trim().is_empty();
                                if (accent_button(ui, "Carregar", can_load).clicked() || enter_url)
                                    && !self.manual_url_input.trim().is_empty()
                                {
                                    let url = self.manual_url_input.trim().to_string();
                                    self.manual_url_input.clear();
                                    self.show_url_drawer = false;
                                    self.send_cmd(AppCommand::LoadPlaylist {
                                        url,
                                        is_manual: true,
                                    });
                                }
                            });
                        });
                }

                ui.add_space(6.0);

                // Linha 2: Barra unificada de filtro local + Busca no YouTube Music
                egui::Frame::new()
                    .fill(BG_INPUT)
                    .corner_radius(CornerRadius::same(10))
                    .stroke(Stroke::new(1.0, BORDER_SUBTLE))
                    .inner_margin(Margin::symmetric(10, 5))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let (icon_rect, _) =
                                ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                            if ui.is_rect_visible(icon_rect) {
                                paint_search_icon(ui.painter(), icon_rect.center(), TEXT_MUTED);
                            }

                            let has_text = !self.search_input.is_empty();
                            let reserved_right = if has_text { 126.0 } else { 96.0 };
                            let edit_w = (ui.available_width() - reserved_right).max(80.0);

                            let search_resp = ui.add(
                                egui::TextEdit::singleline(&mut self.search_input)
                                    .frame(egui::Frame::NONE)
                                    .desired_width(edit_w)
                                    .hint_text("Filtrar faixas ou buscar no YouTube Music..."),
                            );
                            let enter_pressed = search_resp.lost_focus()
                                && ui.input(|i| i.key_pressed(egui::Key::Enter));

                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let can_search =
                                        !self.busy && !self.search_input.trim().is_empty();
                                    if (accent_button(ui, "Buscar YTM", can_search).clicked()
                                        || enter_pressed)
                                        && !self.search_input.trim().is_empty()
                                    {
                                        let query = self.search_input.trim().to_string();
                                        self.send_cmd(AppCommand::SearchYtm(query));
                                    }

                                    if has_text
                                        && close_icon_button(
                                            ui,
                                            TEXT_SECONDARY,
                                            "Limpar filtro/busca",
                                        )
                                        .clicked()
                                    {
                                        self.search_input.clear();
                                    }
                                },
                            );
                        });
                    });

                // Banners não-bloqueantes de progresso / avisos / erros
                if self.busy {
                    ui.add_space(4.0);
                    egui::Frame::new()
                        .fill(BG_SURFACE)
                        .corner_radius(CornerRadius::same(8))
                        .stroke(Stroke::new(1.0, BORDER_SUBTLE))
                        .inner_margin(Margin::symmetric(10, 5))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label(
                                    egui::RichText::new(
                                        self.busy_message.as_deref().unwrap_or("Processando..."),
                                    )
                                    .size(12.0)
                                    .color(TEXT_PRIMARY),
                                );
                            });
                        });
                }

                if let Some(err) = self.status_error.clone() {
                    ui.add_space(4.0);
                    if render_alert_banner(ui, &err, COLOR_ERROR) {
                        self.status_error = None;
                    }
                } else if let Some(notice) = self.status_notice.clone() {
                    ui.add_space(4.0);
                    if render_alert_banner(ui, &notice, COLOR_SUCCESS) {
                        self.status_notice = None;
                    }
                } else if let Some(notice) = self.startup_notice.clone() {
                    ui.add_space(4.0);
                    if render_alert_banner(ui, &notice, COLOR_WARNING) {
                        self.startup_notice = None;
                    }
                }
            });
    }

    fn render_bottom_player(&mut self, ui: &mut egui::Ui) {
        let frame = egui::Frame::new()
            .fill(BG_PANEL)
            .inner_margin(Margin::symmetric(14, 10))
            .stroke(Stroke::new(1.0, BORDER_SUBTLE));

        egui::Panel::bottom("bottom_player")
            .frame(frame)
            .show(ui, |ui| {
                // Linha 1: Card da música em reprodução
                ui.horizontal(|ui| {
                    let has_track = self.current_track.is_some();
                    let (tile_rect, _) = ui.allocate_exact_size(Vec2::splat(38.0), Sense::hover());
                    if ui.is_rect_visible(tile_rect) {
                        let tile_bg = if has_track { ACCENT_SOFT } else { BG_SURFACE };
                        let tile_stroke = if has_track {
                            Stroke::new(1.0, ACCENT_BORDER)
                        } else {
                            Stroke::new(1.0, BORDER_SUBTLE)
                        };
                        ui.painter().rect(
                            tile_rect,
                            CornerRadius::same(9),
                            tile_bg,
                            tile_stroke,
                            StrokeKind::Inside,
                        );
                        if has_track && !self.is_paused {
                            paint_equalizer(ui.painter(), tile_rect.center(), false, ACCENT);
                        } else {
                            paint_music_note(
                                ui.painter(),
                                tile_rect.center(),
                                if has_track { ACCENT } else { TEXT_MUTED },
                            );
                        }
                    }

                    ui.add_space(2.0);
                    let max_chars = ((ui.available_width() / 7.2) as usize).max(18);

                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        if let Some(track) = &self.current_track {
                            let short_title = truncate_chars(&track.title, max_chars);
                            ui.label(
                                egui::RichText::new(short_title)
                                    .size(13.5)
                                    .strong()
                                    .color(TEXT_PRIMARY),
                            )
                            .on_hover_text(&track.title);

                            let artist_name =
                                track.artist.as_deref().unwrap_or("Artista desconhecido");
                            let short_artist = truncate_chars(artist_name, max_chars + 6);
                            ui.label(
                                egui::RichText::new(short_artist)
                                    .size(11.5)
                                    .color(TEXT_SECONDARY),
                            );
                        } else {
                            ui.label(
                                egui::RichText::new("Nenhuma faixa em reprodução")
                                    .size(13.0)
                                    .strong()
                                    .color(TEXT_SECONDARY),
                            );
                            ui.label(
                                egui::RichText::new("Escolha uma playlist ou música para começar")
                                    .size(11.5)
                                    .color(TEXT_MUTED),
                            );
                        }
                    });
                });

                ui.add_space(4.0);

                // Linha 2: Barra de progresso ocupando toda a largura disponível
                let max_dur = self.duration_secs.max(1.0);
                let mut display_pos = self.seek_preview.unwrap_or(self.position_secs);
                display_pos = display_pos.clamp(0.0, max_dur);

                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(format_duration(Some(display_pos)))
                            .monospace()
                            .size(11.0)
                            .color(TEXT_SECONDARY),
                    );

                    let slider_w = (ui.available_width() - 48.0).max(80.0);
                    ui.spacing_mut().slider_width = slider_w;
                    let slider = ui.add_enabled(
                        self.current_track.is_some() && self.duration_secs > 0.0,
                        egui::Slider::new(&mut display_pos, 0.0..=max_dur)
                            .show_value(false)
                            .trailing_fill(true),
                    );
                    if slider.dragged() {
                        self.seek_preview = Some(display_pos);
                    } else if slider.drag_stopped() {
                        self.seek_preview = None;
                        self.position_secs = display_pos;
                        self.send_cmd(AppCommand::Seek(display_pos));
                    } else if slider.changed() {
                        self.position_secs = display_pos;
                        self.send_cmd(AppCommand::Seek(display_pos));
                    }

                    let total_txt = format_duration(if self.duration_secs > 0.0 {
                        Some(self.duration_secs)
                    } else {
                        None
                    });
                    ui.label(
                        egui::RichText::new(total_txt)
                            .monospace()
                            .size(11.0)
                            .color(TEXT_MUTED),
                    );
                });

                ui.add_space(2.0);

                // Linha 3: Modos (esquerda) | Transporte central | Volume (direita)
                let has_track = self.current_track.is_some();
                ui.columns(3, |cols| {
                    // Esquerda: Shuffle + Repeat
                    cols[0].horizontal(|ui| {
                        ui.add_space(2.0);
                        if shuffle_toggle_button(ui, self.shuffle).clicked() {
                            self.shuffle = !self.shuffle;
                            let enabled = self.shuffle;
                            self.send_cmd(AppCommand::SetShuffle(enabled));
                        }
                        if repeat_toggle_button(ui, self.repeat_mode).clicked() {
                            self.repeat_mode = match self.repeat_mode {
                                RepeatMode::Off => RepeatMode::All,
                                RepeatMode::All => RepeatMode::One,
                                RepeatMode::One => RepeatMode::Off,
                            };
                            let mode = self.repeat_mode;
                            self.send_cmd(AppCommand::SetRepeat(mode));
                        }
                    });

                    // Centro: Anterior | Play/Pause circular em destaque | Próxima
                    cols[1].vertical_centered(|ui| {
                        ui.horizontal(|ui| {
                            let cluster_w = 32.0 + 8.0 + 38.0 + 8.0 + 32.0;
                            let pad = ((ui.available_width() - cluster_w) * 0.5).max(0.0);
                            ui.add_space(pad);

                            if transport_button(ui, PlayerIcon::Prev, false, has_track, "Anterior")
                                .clicked()
                            {
                                self.send_cmd(AppCommand::Prev);
                            }

                            let (play_icon, play_tip) = if self.is_paused {
                                (PlayerIcon::Play, "Reproduzir")
                            } else {
                                (PlayerIcon::Pause, "Pausar")
                            };
                            if transport_button(ui, play_icon, true, has_track, play_tip).clicked()
                            {
                                self.send_cmd(AppCommand::TogglePause);
                            }

                            if transport_button(ui, PlayerIcon::Next, false, has_track, "Próxima")
                                .clicked()
                            {
                                self.send_cmd(AppCommand::Next);
                            }
                        });
                    });

                    // Direita: Ícone dinâmico de áudio + Slider compacto de volume
                    cols[2].with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let vol_w = (ui.available_width() - 26.0).clamp(52.0, 92.0);
                        ui.spacing_mut().slider_width = vol_w;
                        let vol_resp = ui
                            .add(
                                egui::Slider::new(&mut self.volume, 0.0..=100.0)
                                    .show_value(false)
                                    .trailing_fill(true)
                                    .fixed_decimals(0),
                            )
                            .on_hover_text(format!("Volume: {:.0}%", self.volume));
                        if vol_resp.changed() {
                            let vol = self.volume;
                            self.send_cmd(AppCommand::SetVolume(vol));
                        }

                        let (vol_rect, _) =
                            ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                        if ui.is_rect_visible(vol_rect) {
                            paint_volume_icon(
                                ui.painter(),
                                vol_rect.center(),
                                self.volume,
                                TEXT_SECONDARY,
                            );
                        }
                    });
                });
            });
    }

    fn render_central_panel(&mut self, ui: &mut egui::Ui) {
        let frame = egui::Frame::new()
            .fill(BG_DEEP)
            .inner_margin(Margin::symmetric(14, 10));

        egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            // Barra de abas segmentada moderna
            let tracks_count = self
                .selected_playlist_idx
                .and_then(|idx| self.playlists.get(idx))
                .map(|p| p.tracks.len())
                .unwrap_or(0);

            egui::Frame::new()
                .fill(BG_SURFACE)
                .corner_radius(CornerRadius::same(10))
                .stroke(Stroke::new(1.0, BORDER_SUBTLE))
                .inner_margin(Margin::same(4))
                .show(ui, |ui| {
                    ui.columns(4, |cols| {
                        let tabs = [
                            (ActiveTab::Playlists, "Playlists", self.playlists.len()),
                            (ActiveTab::Tracks, "Faixas", tracks_count),
                            (
                                ActiveTab::Downloads,
                                "Baixadas",
                                self.downloaded_tracks.len(),
                            ),
                            (ActiveTab::Search, "Busca", self.search_results.len()),
                        ];

                        for (col, (tab, title, count)) in cols.iter_mut().zip(tabs) {
                            let selected = self.active_tab == tab;
                            let label_str = format!("{title} ({count})");
                            let text =
                                egui::RichText::new(label_str)
                                    .size(12.0)
                                    .color(if selected {
                                        Color32::WHITE
                                    } else {
                                        TEXT_SECONDARY
                                    });
                            let text = if selected { text.strong() } else { text };

                            let btn = egui::Button::new(text)
                                .fill(if selected {
                                    BG_ACTIVE
                                } else {
                                    Color32::TRANSPARENT
                                })
                                .stroke(if selected {
                                    Stroke::new(1.0, ACCENT_BORDER)
                                } else {
                                    Stroke::NONE
                                })
                                .corner_radius(CornerRadius::same(7))
                                .min_size(Vec2::new(col.available_width(), 28.0));

                            if col.add(btn).clicked() {
                                self.active_tab = tab;
                            }
                        }
                    });
                });

            ui.add_space(8.0);

            match self.active_tab {
                ActiveTab::Playlists => self.render_playlists_tab(ui),
                ActiveTab::Tracks => self.render_tracks_tab(ui),
                ActiveTab::Downloads => self.render_downloads_tab(ui),
                ActiveTab::Search => self.render_search_tab(ui),
            }
        });
    }

    fn render_playlists_tab(&mut self, ui: &mut egui::Ui) {
        if self.playlists.is_empty() {
            render_empty_state(
                ui,
                "Nenhuma playlist carregada",
                "Configure seus cookies acima e clique em 'Sync', ou adicione um link pelo botão '+ URL'.",
            );
            return;
        }

        let query = self.search_input.trim().to_lowercase();
        let filtered_indices: Vec<usize> = self
            .playlists
            .iter()
            .enumerate()
            .filter(|(_, p)| query.is_empty() || p.title.to_lowercase().contains(&query))
            .map(|(i, _)| i)
            .collect();

        if filtered_indices.is_empty() {
            render_empty_state(
                ui,
                "Nenhuma playlist corresponde ao filtro",
                "Limpe o campo de busca acima para visualizar todas as playlists.",
            );
            return;
        }

        let row_height = 50.0;
        let mut clicked_playlist: Option<(usize, String, bool)> = None;

        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, row_height, filtered_indices.len(), |ui, range| {
                let avail_w = ui.available_width();
                let max_title_chars = ((avail_w - 86.0) / 7.2).max(16.0) as usize;

                for row in range {
                    let idx = filtered_indices[row];
                    let playlist = &self.playlists[idx];
                    let selected = self.selected_playlist_idx == Some(idx);

                    let (outer_rect, response) =
                        ui.allocate_exact_size(Vec2::new(avail_w, 46.0), Sense::click());

                    if ui.is_rect_visible(outer_rect) {
                        let bg = if selected {
                            ACCENT_SOFT
                        } else if response.hovered() {
                            BG_HOVER
                        } else {
                            BG_SURFACE
                        };
                        let border = if selected {
                            Stroke::new(1.0, ACCENT_BORDER)
                        } else if response.hovered() {
                            Stroke::new(1.0, Color32::from_rgb(58, 58, 80))
                        } else {
                            Stroke::new(1.0, BORDER_SUBTLE)
                        };
                        ui.painter().rect(
                            outer_rect,
                            CornerRadius::same(9),
                            bg,
                            border,
                            StrokeKind::Inside,
                        );

                        // Ícone quadrado à esquerda
                        let badge_rect = Rect::from_center_size(
                            Pos2::new(outer_rect.left() + 25.0, outer_rect.center().y),
                            Vec2::splat(30.0),
                        );
                        ui.painter().rect_filled(
                            badge_rect,
                            CornerRadius::same(7),
                            if selected { ACCENT } else { BG_ACTIVE },
                        );
                        paint_playlist_glyph(
                            ui.painter(),
                            badge_rect.center(),
                            if selected {
                                Color32::WHITE
                            } else {
                                TEXT_SECONDARY
                            },
                        );

                        // Título e subtítulo
                        let title_x = badge_rect.right() + 10.0;
                        let short_title = truncate_chars(&playlist.title, max_title_chars);
                        ui.painter().text(
                            Pos2::new(title_x, outer_rect.top() + 14.0),
                            egui::Align2::LEFT_CENTER,
                            short_title,
                            FontId::new(13.5, FontFamily::Proportional),
                            TEXT_PRIMARY,
                        );

                        let count_str = if playlist.tracks.is_empty() {
                            "Clique para carregar faixas".to_string()
                        } else {
                            format!("{} faixas", playlist.tracks.len())
                        };
                        let subtitle = if playlist.is_manual {
                            format!("{count_str}  |  Manual")
                        } else {
                            count_str
                        };
                        ui.painter().text(
                            Pos2::new(title_x, outer_rect.bottom() - 13.0),
                            egui::Align2::LEFT_CENTER,
                            subtitle,
                            FontId::new(11.5, FontFamily::Proportional),
                            TEXT_SECONDARY,
                        );

                        // Seta indicadora à direita
                        paint_chevron_right(
                            ui.painter(),
                            Pos2::new(outer_rect.right() - 15.0, outer_rect.center().y),
                            if response.hovered() || selected {
                                TEXT_PRIMARY
                            } else {
                                TEXT_MUTED
                            },
                        );
                    }

                    if response.clicked() {
                        clicked_playlist = Some((idx, playlist.url.clone(), playlist.is_manual));
                    }
                }
            });

        if let Some((idx, url, is_manual)) = clicked_playlist {
            self.selected_playlist_idx = Some(idx);
            let needs_fetch = self
                .playlists
                .get(idx)
                .map(|p| p.tracks.is_empty())
                .unwrap_or(true);
            if needs_fetch {
                self.send_cmd(AppCommand::LoadPlaylist { url, is_manual });
            } else {
                self.active_tab = ActiveTab::Tracks;
            }
        }
    }

    fn render_tracks_tab(&mut self, ui: &mut egui::Ui) {
        let Some(playlist_idx) = self.selected_playlist_idx else {
            render_empty_state(
                ui,
                "Nenhuma playlist selecionada",
                "Escolha uma playlist na aba 'Playlists' para visualizar suas músicas.",
            );
            return;
        };
        let Some(playlist) = self.playlists.get(playlist_idx) else {
            render_empty_state(ui, "Playlist não encontrada", "Selecione outra playlist.");
            return;
        };

        let playlist_title = playlist.title.clone();
        let playlist_url = playlist.url.clone();
        let playlist_is_manual = playlist.is_manual;
        let all_tracks = playlist.tracks.clone();

        // Cabeçalho moderno da Playlist selecionada
        egui::Frame::new()
            .fill(BG_SURFACE)
            .corner_radius(CornerRadius::same(10))
            .stroke(Stroke::new(1.0, BORDER_SUBTLE))
            .inner_margin(Margin::symmetric(12, 10))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        let max_chars = ((ui.available_width() - 190.0).max(110.0) / 7.5) as usize;
                        ui.label(
                            egui::RichText::new(truncate_chars(&playlist_title, max_chars))
                                .size(14.5)
                                .strong()
                                .color(TEXT_PRIMARY),
                        )
                        .on_hover_text(&playlist_title);

                        let meta = if playlist_is_manual {
                            format!("{} faixas | Manual", all_tracks.len())
                        } else {
                            format!("{} faixas", all_tracks.len())
                        };
                        ui.label(egui::RichText::new(meta).size(11.5).color(TEXT_SECONDARY));
                    });

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add_enabled(!self.busy, egui::Button::new("Baixar"))
                            .on_hover_text("Baixar faixas desta playlist para reprodução offline")
                            .clicked()
                        {
                            self.send_cmd(AppCommand::DownloadPlaylist {
                                url: playlist_url.clone(),
                                title: playlist_title.clone(),
                            });
                        }
                        if ui
                            .add_enabled(!self.busy, egui::Button::new("Recarregar"))
                            .on_hover_text("Atualizar faixas da playlist")
                            .clicked()
                        {
                            self.send_cmd(AppCommand::LoadPlaylist {
                                url: playlist_url,
                                is_manual: playlist_is_manual,
                            });
                        }
                        if accent_button(ui, "Tocar", !all_tracks.is_empty())
                            .on_hover_text("Iniciar reprodução desta playlist")
                            .clicked()
                        {
                            self.send_cmd(AppCommand::PlayTrack {
                                tracks: all_tracks.clone(),
                                index: 0,
                            });
                        }
                    });
                });
            });

        ui.add_space(6.0);

        if all_tracks.is_empty() {
            render_empty_state(
                ui,
                "Playlist sem faixas em cache",
                "Clique em 'Recarregar' acima para buscar as músicas desta playlist.",
            );
            return;
        }

        self.render_track_list(ui, &all_tracks);
    }

    fn render_downloads_tab(&mut self, ui: &mut egui::Ui) {
        if self.downloaded_tracks.is_empty() {
            egui::Frame::new()
                .fill(BG_SURFACE)
                .corner_radius(CornerRadius::same(10))
                .stroke(Stroke::new(1.0, BORDER_SUBTLE))
                .inner_margin(Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("Biblioteca Offline")
                                .size(14.0)
                                .strong()
                                .color(TEXT_PRIMARY),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("Atualizar").clicked() {
                                self.send_cmd(AppCommand::RefreshDownloads);
                            }
                        });
                    });
                });
            ui.add_space(6.0);
            render_empty_state(
                ui,
                "Nenhuma música baixada",
                "Abra uma playlist na aba 'Faixas' e clique em 'Baixar' para ouvir offline.",
            );
            return;
        }

        let groups = group_downloaded_tracks(&self.downloaded_tracks);
        if let Some(selected_folder) = self.selected_download_folder.clone() {
            if let Some((_, folder_tracks)) =
                groups.iter().find(|(name, _)| *name == selected_folder)
            {
                egui::Frame::new()
                    .fill(BG_SURFACE)
                    .corner_radius(CornerRadius::same(10))
                    .stroke(Stroke::new(1.0, BORDER_SUBTLE))
                    .inner_margin(Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            if back_button(ui, "Voltar").clicked() {
                                self.selected_download_folder = None;
                            }
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                ui.label(
                                    egui::RichText::new(&selected_folder)
                                        .size(14.0)
                                        .strong()
                                        .color(TEXT_PRIMARY),
                                );
                                ui.label(
                                    egui::RichText::new(format!(
                                        "{} faixas locais",
                                        folder_tracks.len()
                                    ))
                                    .size(11.5)
                                    .color(TEXT_SECONDARY),
                                );
                            });

                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui.button("Atualizar").clicked() {
                                        self.send_cmd(AppCommand::RefreshDownloads);
                                    }
                                    if accent_button(ui, "Tocar", !folder_tracks.is_empty())
                                        .clicked()
                                    {
                                        self.send_cmd(AppCommand::PlayTrack {
                                            tracks: folder_tracks.clone(),
                                            index: 0,
                                        });
                                    }
                                },
                            );
                        });
                    });
                ui.add_space(6.0);
                self.render_track_list(ui, folder_tracks);
                return;
            }
            self.selected_download_folder = None;
        }

        egui::Frame::new()
            .fill(BG_SURFACE)
            .corner_radius(CornerRadius::same(10))
            .stroke(Stroke::new(1.0, BORDER_SUBTLE))
            .inner_margin(Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.label(
                            egui::RichText::new("Playlists Baixadas")
                                .size(14.0)
                                .strong()
                                .color(TEXT_PRIMARY),
                        );
                        ui.label(
                            egui::RichText::new(format!(
                                "{} pastas | {} faixas no disco",
                                groups.len(),
                                self.downloaded_tracks.len()
                            ))
                            .size(11.5)
                            .color(TEXT_SECONDARY),
                        );
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Atualizar").clicked() {
                            self.send_cmd(AppCommand::RefreshDownloads);
                        }
                    });
                });
            });
        ui.add_space(6.0);

        let query = self.search_input.trim().to_lowercase();
        let filtered_groups: Vec<&(String, Vec<Track>)> = groups
            .iter()
            .filter(|(name, _)| query.is_empty() || name.to_lowercase().contains(&query))
            .collect();

        let row_height = 50.0;
        let mut clicked_folder: Option<String> = None;

        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, row_height, filtered_groups.len(), |ui, range| {
                let avail_w = ui.available_width();
                for row in range {
                    let (folder_name, tracks) = filtered_groups[row];
                    let (outer_rect, response) =
                        ui.allocate_exact_size(Vec2::new(avail_w, 46.0), Sense::click());

                    if ui.is_rect_visible(outer_rect) {
                        let bg = if response.hovered() {
                            BG_HOVER
                        } else {
                            BG_SURFACE
                        };
                        ui.painter().rect(
                            outer_rect,
                            CornerRadius::same(9),
                            bg,
                            Stroke::new(1.0, BORDER_SUBTLE),
                            StrokeKind::Inside,
                        );

                        let badge_rect = Rect::from_center_size(
                            Pos2::new(outer_rect.left() + 25.0, outer_rect.center().y),
                            Vec2::splat(30.0),
                        );
                        ui.painter()
                            .rect_filled(badge_rect, CornerRadius::same(7), BG_ACTIVE);
                        paint_folder_glyph(ui.painter(), badge_rect.center(), COLOR_SUCCESS);

                        let title_x = badge_rect.right() + 10.0;
                        ui.painter().text(
                            Pos2::new(title_x, outer_rect.top() + 14.0),
                            egui::Align2::LEFT_CENTER,
                            folder_name,
                            FontId::new(13.5, FontFamily::Proportional),
                            TEXT_PRIMARY,
                        );
                        ui.painter().text(
                            Pos2::new(title_x, outer_rect.bottom() - 13.0),
                            egui::Align2::LEFT_CENTER,
                            format!("{} faixas offline", tracks.len()),
                            FontId::new(11.5, FontFamily::Proportional),
                            TEXT_SECONDARY,
                        );
                        paint_chevron_right(
                            ui.painter(),
                            Pos2::new(outer_rect.right() - 15.0, outer_rect.center().y),
                            if response.hovered() {
                                TEXT_PRIMARY
                            } else {
                                TEXT_MUTED
                            },
                        );
                    }

                    if response.clicked() {
                        clicked_folder = Some(folder_name.clone());
                    }
                }
            });

        if let Some(folder_name) = clicked_folder {
            self.selected_download_folder = Some(folder_name);
        }
    }

    fn render_search_tab(&mut self, ui: &mut egui::Ui) {
        if self.search_results.is_empty() {
            render_empty_state(
                ui,
                "Busca no YouTube Music",
                "Digite uma música, álbum ou artista na barra superior e clique em 'Buscar YTM'.",
            );
            return;
        }

        let results = self.search_results.clone();
        self.render_track_list(ui, &results);
    }

    fn render_track_list(&mut self, ui: &mut egui::Ui, source_tracks: &[Track]) {
        let query = self.search_input.trim().to_lowercase();
        let filtered_indices: Vec<usize> = source_tracks
            .iter()
            .enumerate()
            .filter(|(_, track)| {
                if query.is_empty() {
                    return true;
                }
                track.title.to_lowercase().contains(&query)
                    || track
                        .artist
                        .as_deref()
                        .map(|a| a.to_lowercase().contains(&query))
                        .unwrap_or(false)
            })
            .map(|(idx, _)| idx)
            .collect();

        if filtered_indices.is_empty() {
            render_empty_state(
                ui,
                "Nenhuma faixa encontrada para o filtro atual",
                "Tente outro termo ou clique em 'Buscar YTM' para pesquisar online.",
            );
            return;
        }

        let current_track = self.current_track.as_ref();
        let is_paused = self.is_paused;
        let row_height = 46.0;
        let mut play_index: Option<usize> = None;

        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, row_height, filtered_indices.len(), |ui, range| {
                let avail_w = ui.available_width();
                let max_title_chars = ((avail_w - 102.0) / 7.2).max(16.0) as usize;
                let max_artist_chars = ((avail_w - 102.0) / 6.4).max(20.0) as usize;

                for row in range {
                    let original_idx = filtered_indices[row];
                    let track = &source_tracks[original_idx];
                    let is_current = current_track
                        .map(|cur| {
                            if !cur.id.is_empty() && !track.id.is_empty() {
                                cur.id == track.id
                            } else {
                                cur.title == track.title
                            }
                        })
                        .unwrap_or(false);

                    let (row_rect, response) =
                        ui.allocate_exact_size(Vec2::new(avail_w, 43.0), Sense::click());

                    if ui.is_rect_visible(row_rect) {
                        let bg = if is_current {
                            ACCENT_SOFT
                        } else if response.hovered() {
                            BG_HOVER
                        } else {
                            Color32::TRANSPARENT
                        };
                        if bg != Color32::TRANSPARENT {
                            ui.painter()
                                .rect_filled(row_rect, CornerRadius::same(8), bg);
                        }
                        if is_current {
                            ui.painter().rect_stroke(
                                row_rect,
                                CornerRadius::same(8),
                                Stroke::new(1.0, ACCENT_BORDER),
                                StrokeKind::Inside,
                            );
                        }

                        // Coluna esquerda: Equalizador (atual), Play (hover) ou Número da faixa
                        let num_center = Pos2::new(row_rect.left() + 20.0, row_rect.center().y);
                        if is_current {
                            paint_equalizer(ui.painter(), num_center, is_paused, ACCENT);
                        } else if response.hovered() {
                            let pts = vec![
                                Pos2::new(num_center.x - 3.5, num_center.y - 5.0),
                                Pos2::new(num_center.x + 5.0, num_center.y),
                                Pos2::new(num_center.x - 3.5, num_center.y + 5.0),
                            ];
                            ui.painter().add(egui::Shape::convex_polygon(
                                pts,
                                TEXT_PRIMARY,
                                Stroke::NONE,
                            ));
                        } else {
                            ui.painter().text(
                                num_center,
                                egui::Align2::CENTER_CENTER,
                                format!("{:02}", original_idx + 1),
                                FontId::new(11.5, FontFamily::Monospace),
                                TEXT_MUTED,
                            );
                        }

                        // Coluna central: Título + Artista
                        let text_x = row_rect.left() + 40.0;
                        let title_color = if is_current { ACCENT } else { TEXT_PRIMARY };
                        let short_title = truncate_chars(&track.title, max_title_chars);
                        ui.painter().text(
                            Pos2::new(text_x, row_rect.top() + 13.5),
                            egui::Align2::LEFT_CENTER,
                            short_title,
                            FontId::new(13.0, FontFamily::Proportional),
                            title_color,
                        );

                        let artist_text = track.artist.as_deref().unwrap_or("Desconhecido");
                        let short_artist = truncate_chars(artist_text, max_artist_chars);
                        ui.painter().text(
                            Pos2::new(text_x, row_rect.bottom() - 12.0),
                            egui::Align2::LEFT_CENTER,
                            short_artist,
                            FontId::new(11.2, FontFamily::Proportional),
                            TEXT_SECONDARY,
                        );

                        // Coluna direita: Duração
                        ui.painter().text(
                            Pos2::new(row_rect.right() - 12.0, row_rect.center().y),
                            egui::Align2::RIGHT_CENTER,
                            track.formatted_duration(),
                            FontId::new(11.5, FontFamily::Monospace),
                            if is_current { ACCENT } else { TEXT_MUTED },
                        );
                    }

                    if response.clicked() {
                        play_index = Some(original_idx);
                    }
                }
            });

        if let Some(index) = play_index {
            self.send_cmd(AppCommand::PlayTrack {
                tracks: source_tracks.to_vec(),
                index,
            });
        }
    }
}

fn render_alert_banner(ui: &mut egui::Ui, message: &str, tone: Color32) -> bool {
    let mut dismissed = false;
    let bg = Color32::from_rgba_unmultiplied(tone.r(), tone.g(), tone.b(), 24);
    let border = Color32::from_rgba_unmultiplied(tone.r(), tone.g(), tone.b(), 96);

    egui::Frame::new()
        .fill(bg)
        .corner_radius(CornerRadius::same(8))
        .stroke(Stroke::new(1.0, border))
        .inner_margin(Margin::symmetric(10, 5))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let text_w = (ui.available_width() - 28.0).max(80.0);
                ui.add_sized(
                    [text_w, 16.0],
                    egui::Label::new(egui::RichText::new(message).size(12.0).color(tone)).wrap(),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if close_icon_button(ui, tone, "Fechar aviso").clicked() {
                        dismissed = true;
                    }
                });
            });
        });

    dismissed
}

fn render_empty_state(ui: &mut egui::Ui, title: &str, subtitle: &str) {
    ui.vertical_centered(|ui| {
        let top_pad = (ui.available_height() * 0.24).clamp(18.0, 90.0);
        ui.add_space(top_pad);

        let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(46.0), Sense::hover());
        if ui.is_rect_visible(icon_rect) {
            ui.painter()
                .circle_filled(icon_rect.center(), 22.0, BG_SURFACE);
            ui.painter()
                .circle_stroke(icon_rect.center(), 22.0, Stroke::new(1.0, BORDER_SUBTLE));
            paint_music_note(ui.painter(), icon_rect.center(), TEXT_MUTED);
        }

        ui.add_space(8.0);
        ui.label(
            egui::RichText::new(title)
                .size(14.0)
                .strong()
                .color(TEXT_PRIMARY),
        );
        ui.add_space(2.0);
        ui.label(
            egui::RichText::new(subtitle)
                .size(12.0)
                .color(TEXT_SECONDARY),
        );
    });
}

impl eframe::App for YtmLiteApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if !self.theme_applied {
            configure_theme(ui.ctx());
            self.theme_applied = true;
        }

        self.drain_events();

        if ui.ctx().input(|i| i.viewport().close_requested()) {
            self.send_shutdown_once();
        }

        self.render_top_panel(ui);
        self.render_bottom_player(ui);
        self.render_central_panel(ui);

        if !self.is_paused && self.current_track.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(250));
        }
    }
}

impl Drop for YtmLiteApp {
    fn drop(&mut self) {
        self.send_shutdown_once();
    }
}

fn group_downloaded_tracks(tracks: &[Track]) -> Vec<(String, Vec<Track>)> {
    let mut groups: Vec<(String, Vec<Track>)> = Vec::new();
    for track in tracks {
        let folder = track
            .artist
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Local");
        if let Some((_, list)) = groups.iter_mut().find(|(name, _)| name == folder) {
            list.push(track.clone());
        } else {
            groups.push((folder.to_string(), vec![track.clone()]));
        }
    }
    groups
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_downloaded_tracks_by_playlist_folder() {
        let tracks = vec![
            Track {
                id: "a".to_string(),
                title: "Faixa 1".to_string(),
                artist: Some("legais".to_string()),
                duration_secs: None,
            },
            Track {
                id: "b".to_string(),
                title: "Faixa 2".to_string(),
                artist: Some("rock".to_string()),
                duration_secs: None,
            },
            Track {
                id: "c".to_string(),
                title: "Faixa 3".to_string(),
                artist: Some("legais".to_string()),
                duration_secs: None,
            },
            Track {
                id: "d".to_string(),
                title: "Avulsa".to_string(),
                artist: None,
                duration_secs: None,
            },
        ];

        let groups = group_downloaded_tracks(&tracks);
        assert_eq!(groups.len(), 3);
        assert_eq!(groups[0].0, "legais");
        assert_eq!(groups[0].1.len(), 2);
        assert_eq!(groups[1].0, "rock");
        assert_eq!(groups[1].1.len(), 1);
        assert_eq!(groups[2].0, "Local");
        assert_eq!(groups[2].1.len(), 1);
    }

    #[test]
    fn truncate_chars_handles_unicode_safely() {
        assert_eq!(truncate_chars("Curto", 10), "Curto");
        assert_eq!(
            truncate_chars("Música Brasileira Ao Vivo", 10),
            "Música ..."
        );
        assert_eq!(truncate_chars("Qualquer", 0), "");
    }

    #[test]
    fn configure_theme_applies_dark_palette_cleanly() {
        let ctx = egui::Context::default();
        configure_theme(&ctx);
        assert_eq!(ctx.style_of(egui::Theme::Dark).visuals.panel_fill, BG_DEEP);
    }
}
