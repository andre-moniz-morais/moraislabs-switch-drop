//! Visual theme and small reusable widgets for SwitchDrop.

use eframe::egui::{
    self, Color32, FontData, FontDefinitions, FontFamily, FontId, Rect, RichText, Rounding, Sense,
    Shape, Stroke, TextStyle, Vec2,
};

// ───────────────────────────── Palette ─────────────────────────────

pub const BG: Color32 = Color32::from_rgb(0x0D, 0x0F, 0x14);
pub const SURFACE: Color32 = Color32::from_rgb(0x13, 0x16, 0x1D);
pub const CARD: Color32 = Color32::from_rgb(0x1A, 0x1E, 0x27);
pub const CARD_HOVER: Color32 = Color32::from_rgb(0x22, 0x27, 0x32);
pub const CARD_ACTIVE: Color32 = Color32::from_rgb(0x2A, 0x1C, 0x24);
pub const BORDER: Color32 = Color32::from_rgb(0x27, 0x2C, 0x37);
pub const TRACK: Color32 = Color32::from_rgb(0x0A, 0x0C, 0x10);
pub const TEXT: Color32 = Color32::from_rgb(0xEC, 0xEE, 0xF3);
pub const MUTED: Color32 = Color32::from_rgb(0x8B, 0x92, 0xA2);
pub const MUTED_STRONG: Color32 = Color32::from_rgb(0x4A, 0x51, 0x60);
pub const ACCENT: Color32 = Color32::from_rgb(0xFF, 0x4F, 0x62);
pub const ACCENT_HOVER: Color32 = Color32::from_rgb(0xFF, 0x6B, 0x7B);
pub const SUCCESS: Color32 = Color32::from_rgb(0x3D, 0xD6, 0x8C);
pub const DANGER: Color32 = Color32::from_rgb(0xFF, 0x5C, 0x5C);

pub fn semibold() -> FontFamily {
    FontFamily::Name("semibold".into())
}

pub fn bold() -> FontFamily {
    FontFamily::Name("bold".into())
}

// ───────────────────────────── Setup ─────────────────────────────

/// Installs the Inter font and the dark theme.
pub fn apply(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    for (name, bytes) in [
        (
            "inter",
            &include_bytes!("../assets/fonts/Inter-Regular.ttf")[..],
        ),
        (
            "inter-semibold",
            &include_bytes!("../assets/fonts/Inter-SemiBold.ttf")[..],
        ),
        (
            "inter-bold",
            &include_bytes!("../assets/fonts/Inter-Bold.ttf")[..],
        ),
    ] {
        fonts
            .font_data
            .insert(name.into(), FontData::from_static(bytes));
    }
    // egui's built-in fonts stay as fallbacks (symbols, emoji).
    let fallback = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    fonts
        .families
        .get_mut(&FontFamily::Proportional)
        .unwrap()
        .insert(0, "inter".into());
    for (family, font) in [("semibold", "inter-semibold"), ("bold", "inter-bold")] {
        let mut list = vec![font.to_string()];
        list.extend(fallback.iter().cloned());
        fonts.families.insert(FontFamily::Name(family.into()), list);
    }
    ctx.set_fonts(fonts);

    ctx.style_mut(|s| {
        s.text_styles = [
            (TextStyle::Heading, FontId::new(22.0, bold())),
            (TextStyle::Body, FontId::new(14.0, FontFamily::Proportional)),
            (TextStyle::Button, FontId::new(13.5, semibold())),
            (
                TextStyle::Small,
                FontId::new(12.0, FontFamily::Proportional),
            ),
            (
                TextStyle::Monospace,
                FontId::new(13.0, FontFamily::Monospace),
            ),
        ]
        .into();

        s.spacing.item_spacing = Vec2::new(8.0, 6.0);
        s.spacing.button_padding = Vec2::new(14.0, 7.0);
        s.spacing.interact_size.y = 32.0;
        s.spacing.combo_height = 260.0;

        let v = &mut s.visuals;
        *v = egui::Visuals::dark();
        v.panel_fill = BG;
        v.window_fill = SURFACE;
        v.window_stroke = Stroke::new(1.0_f32, BORDER);
        v.window_rounding = Rounding::same(12.0);
        v.menu_rounding = Rounding::same(10.0);
        v.extreme_bg_color = TRACK;
        v.faint_bg_color = CARD;
        v.override_text_color = None;
        v.selection.bg_fill = ACCENT.gamma_multiply(0.35);
        v.selection.stroke = Stroke::new(1.0_f32, ACCENT);
        v.hyperlink_color = ACCENT;
        v.popup_shadow = egui::epaint::Shadow {
            offset: Vec2::new(0.0, 8.0),
            blur: 24.0,
            spread: 0.0,
            color: Color32::from_black_alpha(140),
        };

        let r = Rounding::same(8.0);
        let w = &mut v.widgets;
        w.noninteractive.bg_fill = CARD;
        w.noninteractive.weak_bg_fill = CARD;
        w.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER);
        w.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT);
        w.noninteractive.rounding = r;

        w.inactive.bg_fill = CARD;
        w.inactive.weak_bg_fill = CARD;
        w.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER);
        w.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT);
        w.inactive.rounding = r;

        w.hovered.bg_fill = CARD_HOVER;
        w.hovered.weak_bg_fill = CARD_HOVER;
        w.hovered.bg_stroke = Stroke::new(1.0_f32, MUTED_STRONG);
        w.hovered.fg_stroke = Stroke::new(1.5_f32, TEXT);
        w.hovered.rounding = r;
        w.hovered.expansion = 0.0;

        w.active.bg_fill = CARD_HOVER;
        w.active.weak_bg_fill = CARD_HOVER;
        w.active.bg_stroke = Stroke::new(1.0_f32, ACCENT);
        w.active.fg_stroke = Stroke::new(1.5_f32, TEXT);
        w.active.rounding = r;
        w.active.expansion = 0.0;

        w.open.bg_fill = CARD_HOVER;
        w.open.weak_bg_fill = CARD_HOVER;
        w.open.bg_stroke = Stroke::new(1.0_f32, ACCENT);
        w.open.rounding = r;
    });
}

// ───────────────────────────── Building blocks ─────────────────────────────

pub fn card_frame() -> egui::Frame {
    egui::Frame::none()
        .fill(CARD)
        .rounding(12.0)
        .stroke(Stroke::new(1.0_f32, BORDER))
}

pub fn primary_button(
    ui: &mut egui::Ui,
    text: &str,
    enabled: bool,
    full_width: bool,
) -> egui::Response {
    let fill = if enabled {
        ACCENT
    } else {
        ACCENT.gamma_multiply(0.35)
    };
    let b = egui::Button::new(RichText::new(text).color(Color32::WHITE).family(semibold()))
        .fill(fill)
        .stroke(Stroke::NONE)
        .rounding(8.0);
    let resp = if full_width {
        let b = b.min_size(Vec2::new(ui.available_width(), 38.0));
        centered(ui, |ui| ui.add_enabled(enabled, b))
    } else {
        ui.add_enabled(enabled, b)
    };
    if enabled && resp.hovered() {
        ui.painter()
            .rect_filled(resp.rect, 8.0, ACCENT_HOVER.gamma_multiply(0.25));
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

pub fn secondary_button(ui: &mut egui::Ui, text: &str, enabled: bool) -> egui::Response {
    let color = if enabled { TEXT } else { MUTED_STRONG };
    let resp = ui.add_enabled(
        enabled,
        egui::Button::new(RichText::new(text).color(color).family(semibold())).rounding(8.0),
    );
    if enabled && resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

pub fn secondary_button_wide(ui: &mut egui::Ui, text: &str, enabled: bool) -> egui::Response {
    let color = if enabled { TEXT } else { MUTED_STRONG };
    let b = egui::Button::new(RichText::new(text).color(color).family(semibold()))
        .rounding(8.0)
        .min_size(Vec2::new(ui.available_width(), 38.0));
    centered(ui, |ui| ui.add_enabled(enabled, b))
}

/// Runs `f` in a layout that centres button text.
fn centered(ui: &mut egui::Ui, f: impl FnOnce(&mut egui::Ui) -> egui::Response) -> egui::Response {
    ui.with_layout(egui::Layout::top_down_justified(egui::Align::Center), f).inner
}

/// Rounded pill with a coloured status dot.
pub fn status_pill(ui: &mut egui::Ui, dot: Color32, text: &str) {
    let galley = ui.painter().layout_no_wrap(text.to_string(), FontId::proportional(13.0), TEXT);
    let size = Vec2::new(galley.size().x + 44.0, 32.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 16.0, CARD);
    p.rect_stroke(rect, 16.0, Stroke::new(1.0_f32, BORDER));
    let c = egui::pos2(rect.left() + 18.0, rect.center().y);
    if dot == SUCCESS {
        p.circle_filled(c, 7.0, dot.gamma_multiply(0.2));
    }
    p.circle_filled(c, 4.0, dot);
    p.galley(egui::pos2(rect.left() + 30.0, rect.center().y - galley.size().y / 2.0), galley, TEXT);
}

pub fn chip(ui: &mut egui::Ui, text: &str) {
    egui::Frame::none()
        .fill(CARD)
        .rounding(999.0)
        .inner_margin(egui::Margin::symmetric(10.0, 3.0))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(12.0).color(MUTED));
        });
}

pub fn section_title(ui: &mut egui::Ui, text: &str) {
    ui.label(
        RichText::new(text)
            .size(11.0)
            .family(semibold())
            .color(MUTED)
            .extra_letter_spacing(1.2),
    );
}

/// Numbered onboarding step.
pub fn step(ui: &mut egui::Ui, n: u32, title: &str, subtitle: &str) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::hover());
        ui.painter()
            .circle_filled(r.center(), 14.0, ACCENT.gamma_multiply(0.18));
        ui.painter().text(
            r.center(),
            egui::Align2::CENTER_CENTER,
            n.to_string(),
            FontId::new(13.0, bold()),
            ACCENT,
        );
        ui.add_space(4.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.label(RichText::new(title).family(semibold()).color(TEXT));
            ui.label(RichText::new(subtitle).size(12.5).color(MUTED));
        });
    });
    ui.add_space(8.0);
}

pub fn error_box(ui: &mut egui::Ui, text: &str) {
    egui::Frame::none()
        .fill(DANGER.gamma_multiply(0.12))
        .stroke(Stroke::new(1.0_f32, DANGER.gamma_multiply(0.6)))
        .rounding(10.0)
        .inner_margin(egui::Margin::symmetric(12.0, 10.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(text)
                    .size(13.0)
                    .color(Color32::from_rgb(0xFF, 0xB4, 0xB4)),
            );
        });
}

/// Rounded progress bar.
pub fn bar(ui: &mut egui::Ui, frac: f32, height: f32, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, height / 2.0, TRACK);
    let f = frac.clamp(0.0, 1.0);
    if f > 0.0 {
        let mut fill = rect;
        fill.set_width((rect.width() * f).max(height));
        p.rect_filled(fill, height / 2.0, color);
    }
}

/// Breadcrumb segment. Returns true when clicked.
pub fn crumb(ui: &mut egui::Ui, text: &str, current: bool) -> bool {
    let rt = RichText::new(text)
        .size(16.0)
        .family(if current { bold() } else { semibold() });
    let rt = if current {
        rt.color(TEXT)
    } else {
        rt.color(MUTED)
    };
    let resp = ui.add(egui::Label::new(rt).sense(Sense::click()));
    if !current && resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    !current && resp.clicked()
}

/// Dashed hint box that reminds where dropped files go.
pub fn drop_hint(ui: &mut egui::Ui, dest: &str) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 56.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 12.0, ACCENT.gamma_multiply(0.05));
    dashed_rect(
        p,
        rect.shrink(0.5),
        Stroke::new(1.2_f32, ACCENT.gamma_multiply(0.55)),
    );
    let icon = Rect::from_center_size(
        egui::pos2(rect.left() + 30.0, rect.center().y),
        Vec2::splat(20.0),
    );
    paint_drop_arrow(p, icon, ACCENT);
    p.text(
        egui::pos2(rect.left() + 54.0, rect.center().y - 8.0),
        egui::Align2::LEFT_CENTER,
        "Drop files or folders anywhere in this window",
        FontId::new(14.0, semibold()),
        TEXT,
    );
    p.text(
        egui::pos2(rect.left() + 54.0, rect.center().y + 10.0),
        egui::Align2::LEFT_CENTER,
        format!("They will be sent to {dest}"),
        FontId::proportional(12.0),
        MUTED,
    );
}

/// Full-window overlay shown while files are dragged over the app.
pub fn drop_overlay(ctx: &egui::Context, text: String) {
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        egui::Id::new("drop"),
    ));
    let screen = ctx.screen_rect();
    painter.rect_filled(screen, 0.0, Color32::from_black_alpha(170));
    let r = screen.shrink(18.0);
    painter.rect_filled(r, 18.0, ACCENT.gamma_multiply(0.10));
    dashed_rect(&painter, r, Stroke::new(2.0_f32, ACCENT));
    let icon = Rect::from_center_size(r.center() - Vec2::new(0.0, 34.0), Vec2::splat(48.0));
    paint_drop_arrow(&painter, icon, ACCENT);
    painter.text(
        r.center() + Vec2::new(0.0, 22.0),
        egui::Align2::CENTER_CENTER,
        text,
        FontId::new(22.0, bold()),
        TEXT,
    );
}

fn dashed_rect(p: &egui::Painter, r: Rect, stroke: Stroke) {
    let pts = [
        r.left_top(),
        r.right_top(),
        r.right_bottom(),
        r.left_bottom(),
        r.left_top(),
    ];
    p.extend(Shape::dashed_line(&pts, stroke, 8.0, 6.0));
}

// ───────────────────────────── Hand-drawn icons ─────────────────────────────

pub fn status_icon(ui: &mut egui::Ui, status: &crate::Status) {
    let (r, _) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::hover());
    let c = r.center();
    let p = ui.painter();
    match status {
        crate::Status::Pending => {
            p.circle_stroke(c, 8.0, Stroke::new(1.6_f32, MUTED_STRONG));
        }
        crate::Status::Running => {
            // Rotating arc
            let t = ui.input(|i| i.time) as f32;
            let start = t * 5.0;
            let pts: Vec<egui::Pos2> = (0..=24)
                .map(|i| {
                    let a = start + i as f32 / 24.0 * std::f32::consts::PI * 1.4;
                    c + 8.0 * Vec2::angled(a)
                })
                .collect();
            p.circle_stroke(c, 8.0, Stroke::new(1.6_f32, ACCENT.gamma_multiply(0.2)));
            p.add(Shape::line(pts, Stroke::new(2.0_f32, ACCENT)));
            ui.ctx().request_repaint();
        }
        crate::Status::Done => {
            p.circle_filled(c, 9.0, SUCCESS);
            let s = Stroke::new(2.0_f32, BG);
            p.line_segment([c + Vec2::new(-4.0, 0.0), c + Vec2::new(-1.0, 3.0)], s);
            p.line_segment([c + Vec2::new(-1.0, 3.0), c + Vec2::new(4.5, -3.0)], s);
        }
        crate::Status::Failed(_) => {
            p.circle_filled(c, 9.0, DANGER);
            let s = Stroke::new(2.0_f32, BG);
            p.line_segment([c + Vec2::new(-3.5, -3.5), c + Vec2::new(3.5, 3.5)], s);
            p.line_segment([c + Vec2::new(3.5, -3.5), c + Vec2::new(-3.5, 3.5)], s);
        }
    }
}

pub fn paint_folder(p: &egui::Painter, r: Rect) {
    let tab = Rect::from_min_size(r.left_top(), Vec2::new(r.width() * 0.45, r.height() * 0.3));
    p.rect_filled(tab, 2.0, ACCENT.gamma_multiply(0.75));
    let body = Rect::from_min_max(
        r.left_top() + Vec2::new(0.0, r.height() * 0.18),
        r.right_bottom(),
    );
    p.rect_filled(body, 3.0, ACCENT);
}

pub fn paint_file(p: &egui::Painter, r: Rect) {
    let r = Rect::from_center_size(r.center(), Vec2::new(r.height() * 0.8, r.height() + 2.0));
    p.rect_stroke(r, 2.5, Stroke::new(1.4_f32, MUTED));
    let s = Stroke::new(1.2_f32, MUTED_STRONG);
    for i in 0..3 {
        let y = r.top() + 5.0 + i as f32 * 3.5;
        p.line_segment(
            [
                egui::pos2(r.left() + 3.0, y),
                egui::pos2(r.right() - 3.0, y),
            ],
            s,
        );
    }
}

pub fn paint_drop_arrow(p: &egui::Painter, r: Rect, color: Color32) {
    let s = Stroke::new(r.width() * 0.11, color);
    let c = r.center();
    let w = r.width();
    // Arrow
    p.line_segment(
        [c + Vec2::new(0.0, -w * 0.45), c + Vec2::new(0.0, w * 0.12)],
        s,
    );
    p.line_segment(
        [
            c + Vec2::new(-w * 0.22, -w * 0.08),
            c + Vec2::new(0.0, w * 0.14),
        ],
        s,
    );
    p.line_segment(
        [
            c + Vec2::new(w * 0.22, -w * 0.08),
            c + Vec2::new(0.0, w * 0.14),
        ],
        s,
    );
    // Tray
    let pts = vec![
        c + Vec2::new(-w * 0.42, w * 0.05),
        c + Vec2::new(-w * 0.42, w * 0.42),
        c + Vec2::new(w * 0.42, w * 0.42),
        c + Vec2::new(w * 0.42, w * 0.05),
    ];
    p.add(Shape::line(pts, s));
}
