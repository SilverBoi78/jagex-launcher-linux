//! The launcher's look: colours, spacing, type sizes, and a few styled building blocks.
//!
//! Both a dark and a light palette are installed, and egui follows the desktop's
//! preference between them. Anything painted by hand asks [`palette`] for the colours of
//! whichever theme is current, so it stays consistent with the widgets around it.

use egui::{
    Button, Color32, CornerRadius, FontFamily, FontId, Frame, Margin, RichText, Shadow, Stroke,
    Style, TextStyle, Theme, Visuals,
};

/// The named colours the UI is built from.
#[derive(Clone, Copy)]
pub struct Palette {
    /// Window background.
    pub bg: Color32,
    /// Cards and bars that sit on the background.
    pub surface: Color32,
    /// Recessed areas: text fields and the activity log.
    pub sunken: Color32,
    /// Resting fill of buttons and other controls.
    pub control: Color32,
    pub control_hover: Color32,
    pub control_active: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub text: Color32,
    pub muted: Color32,
    /// The single brand colour, kept for primary actions and selection.
    pub accent: Color32,
    /// Text drawn on top of `accent`.
    pub on_accent: Color32,
    pub danger: Color32,
    pub success: Color32,
    /// Badge colours for the three clients, in [`Badge`] order.
    pub badges: [Color32; 3],
}

pub const DARK: Palette = Palette {
    bg: Color32::from_rgb(0x10, 0x13, 0x18),
    surface: Color32::from_rgb(0x18, 0x1c, 0x23),
    sunken: Color32::from_rgb(0x0b, 0x0d, 0x11),
    control: Color32::from_rgb(0x23, 0x29, 0x32),
    control_hover: Color32::from_rgb(0x2c, 0x33, 0x3e),
    control_active: Color32::from_rgb(0x35, 0x3d, 0x4a),
    border: Color32::from_rgb(0x27, 0x2d, 0x37),
    border_strong: Color32::from_rgb(0x3a, 0x43, 0x50),
    text: Color32::from_rgb(0xe8, 0xeb, 0xf0),
    muted: Color32::from_rgb(0x8d, 0x96, 0xa5),
    accent: Color32::from_rgb(0xe9, 0xa8, 0x3f),
    on_accent: Color32::from_rgb(0x1d, 0x14, 0x05),
    danger: Color32::from_rgb(0xf0, 0x6b, 0x6b),
    success: Color32::from_rgb(0x4c, 0xc3, 0x8a),
    badges: [
        Color32::from_rgb(0x5b, 0xa4, 0xf5),
        Color32::from_rgb(0xe9, 0xa8, 0x3f),
        Color32::from_rgb(0x5f, 0xc4, 0x7a),
    ],
};

pub const LIGHT: Palette = Palette {
    bg: Color32::from_rgb(0xf3, 0xf4, 0xf7),
    surface: Color32::from_rgb(0xff, 0xff, 0xff),
    sunken: Color32::from_rgb(0xec, 0xee, 0xf2),
    control: Color32::from_rgb(0xe9, 0xec, 0xf0),
    control_hover: Color32::from_rgb(0xdf, 0xe3, 0xe9),
    control_active: Color32::from_rgb(0xd3, 0xd8, 0xe0),
    border: Color32::from_rgb(0xdd, 0xe1, 0xe7),
    border_strong: Color32::from_rgb(0xc4, 0xca, 0xd3),
    text: Color32::from_rgb(0x15, 0x19, 0x20),
    muted: Color32::from_rgb(0x5e, 0x67, 0x75),
    accent: Color32::from_rgb(0x9c, 0x5f, 0x05),
    on_accent: Color32::from_rgb(0xff, 0xff, 0xff),
    danger: Color32::from_rgb(0xc2, 0x33, 0x33),
    success: Color32::from_rgb(0x1d, 0x8a, 0x55),
    badges: [
        Color32::from_rgb(0x23, 0x6c, 0xc9),
        Color32::from_rgb(0xa8, 0x66, 0x05),
        Color32::from_rgb(0x2a, 0x8a, 0x45),
    ],
};

/// The palette for the theme the UI is currently drawn in.
pub fn palette(ui: &egui::Ui) -> &'static Palette {
    if ui.visuals().dark_mode {
        &DARK
    } else {
        &LIGHT
    }
}

/// Installs the styles for both themes. Call once, at startup.
pub fn install(ctx: &egui::Context) {
    ctx.set_style_of(Theme::Dark, style(&DARK, Visuals::dark()));
    ctx.set_style_of(Theme::Light, style(&LIGHT, Visuals::light()));
}

/// Text style for card titles, between body text and headings.
pub fn title_style() -> TextStyle {
    TextStyle::Name("title".into())
}

fn style(p: &Palette, base: Visuals) -> Style {
    let mut style = Style {
        visuals: visuals(p, base),
        ..Style::default()
    };

    use FontFamily::{Monospace, Proportional};
    style.text_styles = [
        (TextStyle::Heading, FontId::new(22.0, Proportional)),
        (title_style(), FontId::new(17.0, Proportional)),
        (TextStyle::Body, FontId::new(14.5, Proportional)),
        (TextStyle::Button, FontId::new(14.5, Proportional)),
        (TextStyle::Small, FontId::new(12.0, Proportional)),
        (TextStyle::Monospace, FontId::new(12.5, Monospace)),
    ]
    .into();

    let spacing = &mut style.spacing;
    spacing.item_spacing = egui::vec2(8.0, 8.0);
    spacing.button_padding = egui::vec2(12.0, 6.0);
    spacing.interact_size.y = 30.0;
    spacing.combo_width = 220.0;
    spacing.menu_margin = Margin::same(6);

    // Labels are read, not copied: no text cursor on hover, no accidental selection.
    style.interaction.selectable_labels = false;
    style
}

fn visuals(p: &Palette, mut v: Visuals) -> Visuals {
    let radius = CornerRadius::same(8);

    v.panel_fill = p.bg;
    v.window_fill = p.surface;
    v.window_stroke = Stroke::new(1.0, p.border);
    v.window_corner_radius = CornerRadius::same(12);
    v.menu_corner_radius = CornerRadius::same(10);
    let shadow = Shadow {
        offset: [0, 6],
        blur: 20,
        spread: 0,
        color: Color32::from_black_alpha(if v.dark_mode { 110 } else { 40 }),
    };
    v.window_shadow = shadow;
    v.popup_shadow = shadow;

    v.faint_bg_color = p.surface;
    v.extreme_bg_color = p.sunken;
    v.text_edit_bg_color = Some(p.sunken);
    v.code_bg_color = p.sunken;
    v.weak_text_color = Some(p.muted);
    v.hyperlink_color = p.accent;
    v.error_fg_color = p.danger;
    v.warn_fg_color = p.accent;
    v.selection.bg_fill = p.accent.gamma_multiply(0.28);
    // Text on a selected item (a toggled button, the picked character) stays the normal
    // text colour: gold on gold is hard to read.
    v.selection.stroke = Stroke::new(1.0, p.text);
    v.interact_cursor = Some(egui::CursorIcon::PointingHand);

    let w = &mut v.widgets;
    w.noninteractive.bg_fill = p.surface;
    w.noninteractive.weak_bg_fill = p.surface;
    w.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    w.noninteractive.fg_stroke = Stroke::new(1.0, p.text);
    w.noninteractive.corner_radius = radius;

    for (state, fill, stroke) in [
        (&mut w.inactive, p.control, p.border),
        (&mut w.hovered, p.control_hover, p.border_strong),
        (&mut w.active, p.control_active, p.accent),
        (&mut w.open, p.control_hover, p.border_strong),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.bg_stroke = Stroke::new(1.0, stroke);
        state.fg_stroke = Stroke::new(1.0, p.text);
        state.corner_radius = radius;
        state.expansion = 0.0;
    }
    v
}

/// A raised, rounded card.
pub fn card(p: &Palette) -> Frame {
    Frame::new()
        .fill(p.surface)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(12)
        .inner_margin(Margin::symmetric(16, 14))
}

/// The filled, accent-coloured button for the main action in a view.
pub fn primary_button(p: &Palette, text: &str) -> Button<'static> {
    Button::new(RichText::new(text.to_owned()).color(p.on_accent).strong())
        .fill(p.accent)
        .stroke(Stroke::NONE)
        .corner_radius(8)
}

/// A small, spaced-out caption that introduces a group of controls.
pub fn section_label(ui: &mut egui::Ui, text: &str) {
    let p = palette(ui);
    ui.label(
        RichText::new(text.to_uppercase())
            .small()
            .strong()
            .color(p.muted)
            .extra_letter_spacing(1.2),
    );
}

/// Which of the three badge colours a client uses.
#[derive(Clone, Copy)]
pub enum Badge {
    Blue = 0,
    Gold = 1,
    Green = 2,
}

/// A rounded square with a short monogram, identifying a client at a glance.
pub fn badge(ui: &mut egui::Ui, badge: Badge, monogram: &str) {
    let p = palette(ui);
    let color = p.badges[badge as usize];
    let (rect, _) = ui.allocate_exact_size(egui::vec2(46.0, 46.0), egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 11, color.gamma_multiply(0.16));
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        monogram,
        FontId::proportional(15.0),
        color,
    );
}

/// A circle holding the first letter of a name, used for the signed-in account.
pub fn avatar(ui: &mut egui::Ui, name: &str) {
    let p = palette(ui);
    let initial = name
        .chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_default();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(28.0, 28.0), egui::Sense::hover());
    let painter = ui.painter();
    painter.circle_filled(rect.center(), 14.0, p.accent.gamma_multiply(0.22));
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        initial,
        FontId::proportional(13.0),
        p.accent,
    );
}
