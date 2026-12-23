use egui::{Color32, FontFamily, FontId, RichText, Stroke, TextStyle};

mod focus;
pub use focus::{filter_input, finish as finish_frame, focus_and_reveal};

#[derive(Clone, Copy)]
pub struct Palette {
    pub canvas: Color32,
    pub surface: Color32,
    pub inset: Color32,
    pub hover: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub border: Color32,
    pub rule: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_pressed: Color32,
    pub on_accent: Color32,
    /// Darker peach used for progress fills and focus strokes where the
    /// pale accent would not reach 3:1 against light surfaces.
    pub progress: Color32,
    /// Peach tone readable as text on canvas and surface in both themes.
    pub accent_text: Color32,
    pub danger: Color32,
    /// Header band colors. Identical in both themes: the band stays dark
    /// brown with cream text, as in the approved layout mockup.
    pub header_bg: Color32,
    pub header_text: Color32,
    pub header_muted: Color32,
    pub header_hover: Color32,
}

impl Palette {
    pub fn new(dark: bool) -> Self {
        let rgb = Color32::from_rgb;
        if dark {
            Self {
                canvas: rgb(42, 27, 15),
                surface: rgb(59, 40, 23),
                inset: rgb(32, 20, 9),
                hover: rgb(77, 54, 32),
                text: rgb(253, 246, 237),
                muted: rgb(226, 207, 185),
                border: rgb(180, 156, 130),
                rule: rgb(89, 66, 42),
                accent: rgb(252, 176, 126),
                accent_hover: rgb(255, 211, 168),
                accent_pressed: rgb(232, 155, 98),
                on_accent: rgb(47, 28, 7),
                progress: rgb(252, 176, 126),
                accent_text: rgb(252, 176, 126),
                danger: rgb(255, 179, 192),
                header_bg: rgb(59, 40, 23),
                header_text: rgb(253, 246, 237),
                header_muted: rgb(226, 207, 185),
                header_hover: rgb(77, 54, 32),
            }
        } else {
            Self {
                canvas: rgb(248, 239, 230),
                surface: rgb(253, 249, 243),
                inset: rgb(243, 231, 217),
                hover: rgb(238, 220, 202),
                text: rgb(59, 42, 24),
                muted: rgb(109, 89, 67),
                border: rgb(133, 112, 90),
                rule: rgb(230, 215, 196),
                accent: rgb(252, 176, 126),
                accent_hover: rgb(255, 211, 168),
                accent_pressed: rgb(232, 155, 98),
                on_accent: rgb(47, 28, 7),
                progress: rgb(158, 79, 8),
                accent_text: rgb(158, 79, 8),
                danger: rgb(156, 41, 61),
                header_bg: rgb(59, 40, 23),
                header_text: rgb(253, 246, 237),
                header_muted: rgb(226, 207, 185),
                header_hover: rgb(77, 54, 32),
            }
        }
    }

    pub fn of(ui: &egui::Ui) -> Self {
        Self::new(ui.visuals().dark_mode)
    }
}

pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    {
        let data = include_bytes!("../../../branding/fonts/NunitoSans.ttf").to_vec();
        fonts
            .font_data
            .insert("rdlm-body".into(), egui::FontData::from_owned(data));
        fonts
            .families
            .get_mut(&FontFamily::Proportional)
            .unwrap()
            .insert(0, "rdlm-body".into());
    }
    let mut heading = fonts.families[&FontFamily::Proportional].clone();
    {
        let data = include_bytes!("../../../branding/fonts/NunitoSans-SemiBold.ttf").to_vec();
        fonts
            .font_data
            .insert("rdlm-heading".into(), egui::FontData::from_owned(data));
        heading.insert(0, "rdlm-heading".into());
    }
    fonts
        .families
        .insert(FontFamily::Name("rdlm-heading".into()), heading);
    ctx.set_fonts(fonts);
}

pub fn apply(ctx: &egui::Context, dark: bool) {
    let p = Palette::new(dark);
    let mut v = if dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    v.panel_fill = p.canvas;
    v.window_fill = p.surface;
    v.extreme_bg_color = p.inset;
    v.faint_bg_color = p.inset;
    v.code_bg_color = p.inset;
    v.hyperlink_color = p.accent_text;
    v.warn_fg_color = p.text;
    v.error_fg_color = p.danger;
    v.window_stroke = Stroke::new(1.0_f32, p.border);
    v.window_rounding = 16.0.into();
    v.menu_rounding = 12.0.into();
    v.window_shadow = clay_shadow(dark);
    v.interact_cursor = Some(egui::CursorIcon::PointingHand);
    v.indent_has_left_vline = false;
    v.selection.bg_fill = p.accent;
    v.selection.stroke = Stroke::new(1.0_f32, p.on_accent);
    v.text_cursor.stroke = Stroke::new(2.0_f32, p.progress);
    for widget in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        widget.bg_fill = p.inset;
        widget.weak_bg_fill = p.surface;
        widget.bg_stroke = Stroke::new(1.0_f32, p.border);
        widget.fg_stroke = Stroke::new(1.5_f32, p.text);
        widget.rounding = 10.0.into();
        widget.expansion = 0.0;
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.rule);
    v.widgets.hovered.bg_fill = p.hover;
    v.widgets.hovered.weak_bg_fill = p.hover;
    v.widgets.hovered.bg_stroke = Stroke::new(1.5_f32, p.border);
    v.widgets.active.weak_bg_fill = p.inset;
    v.widgets.active.bg_stroke = Stroke::new(2.0_f32, p.progress);
    v.widgets.open.bg_stroke = Stroke::new(2.0_f32, p.progress);
    ctx.set_visuals(v);
    ctx.style_mut(|style| {
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.button_padding = egui::vec2(14.0, 10.0);
        style.spacing.interact_size = egui::vec2(44.0, 44.0);
        style.spacing.combo_width = 150.0;
        style.animation_time = 0.0;
        style.text_styles = [
            (TextStyle::Heading, heading_font(24.0)),
            (TextStyle::Body, FontId::proportional(15.0)),
            (TextStyle::Button, FontId::proportional(15.0)),
            (TextStyle::Small, FontId::proportional(13.0)),
            (TextStyle::Monospace, FontId::monospace(13.0)),
        ]
        .into();
    });
}

fn clay_shadow(dark: bool) -> egui::epaint::Shadow {
    egui::epaint::Shadow {
        offset: egui::vec2(4.0, 6.0),
        blur: 14.0,
        spread: 0.0,
        color: Color32::from_black_alpha(if dark { 65 } else { 28 }),
    }
}

pub fn heading_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("rdlm-heading".into()))
}

pub fn fit_filename(ui: &egui::Ui, name: &str, width: f32, size: f32) -> String {
    let fits = |text: &str| {
        ui.fonts(|fonts| {
            fonts
                .layout_no_wrap(text.to_owned(), heading_font(size), Palette::of(ui).text)
                .size()
                .x
                <= width
        })
    };
    if fits(name) {
        return name.to_owned();
    }
    let (stem, suffix) = match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && ext.chars().count() <= 16 => {
            (stem, format!(".{ext}"))
        }
        _ => (name, String::new()),
    };
    let chars: Vec<char> = stem.chars().collect();
    let mut low = 0;
    let mut high = chars.len();
    while low < high {
        let mid = (low + high + 1) / 2;
        let candidate = format!("{}…{suffix}", chars[..mid].iter().collect::<String>());
        if fits(&candidate) {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    format!("{}…{suffix}", chars[..low].iter().collect::<String>())
}

pub fn title(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(heading_font(size))
}

pub fn hint(ui: &mut egui::Ui, text: impl Into<String>) -> egui::Response {
    ui.add(egui::Label::new(RichText::new(text).color(Palette::of(ui).muted)).wrap())
}

#[derive(Clone, Copy)]
pub enum Action {
    Normal,
    Primary,
    Danger,
}

pub fn button(
    ui: &mut egui::Ui,
    key: impl std::hash::Hash,
    text: &str,
    enabled: bool,
    action: Action,
) -> egui::Response {
    let p = Palette::of(ui);
    let previous_visuals = ui.visuals().clone();
    if matches!(action, Action::Primary) {
        let widgets = &mut ui.visuals_mut().widgets;
        for (widget, fill) in [
            (&mut widgets.inactive, p.accent),
            (&mut widgets.hovered, p.accent_hover),
            (&mut widgets.active, p.accent_pressed),
        ] {
            widget.weak_bg_fill = fill;
            widget.bg_stroke = Stroke::new(1.0_f32, p.progress);
            widget.fg_stroke = Stroke::new(1.5_f32, p.on_accent);
        }
        widgets.active.bg_stroke = Stroke::new(2.0_f32, p.on_accent);
    }
    let text = if matches!(action, Action::Danger) {
        RichText::new(text).color(p.danger)
    } else {
        RichText::new(text)
    };
    let response = ui.add_enabled(
        enabled,
        egui::Button::new(text)
            .sense(action_sense(ui.is_enabled() && enabled))
            .wrap_mode(egui::TextWrapMode::Extend)
            .min_size(egui::vec2(44.0, 44.0)),
    );
    *ui.visuals_mut() = previous_visuals;
    if matches!(action, Action::Primary) {
        paint_primary_focus(ui, &response, &p);
    }
    track(ui.ctx(), key, &response);
    response
}

/// Fixed header target: custom painting keeps the 20px icon stationary
/// through hover, press and focus. Its name is available without a tooltip.
pub fn icon_button(
    ui: &mut egui::Ui,
    key: impl std::hash::Hash,
    texture: &egui::TextureHandle,
    tooltip: &str,
    enabled: bool,
) -> egui::Response {
    let p = Palette::of(ui);
    let response = ui
        .add_enabled_ui(enabled, |ui| {
            let (rect, response) =
                ui.allocate_exact_size(egui::vec2(44.0, 44.0), action_sense(ui.is_enabled()));
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, response.enabled(), tooltip)
            });
            let rounding = egui::Rounding::same(10.0);
            let painter = ui.painter();
            let pressed = response.enabled() && response.is_pointer_button_down_on();
            if pressed {
                painter.rect_filled(rect, rounding, p.on_accent);
                painter.rect_stroke(rect, rounding, Stroke::new(1.0_f32, p.header_muted));
            } else if response.hovered() {
                painter.rect_filled(rect, rounding, p.header_hover);
            }
            if response.enabled() && response.has_focus() {
                painter.rect_stroke(rect, rounding, Stroke::new(2.0_f32, p.accent));
            }
            let icon_rect =
                egui::Align2::CENTER_CENTER.align_size_within_rect(egui::vec2(20.0, 20.0), rect);
            painter.image(
                texture.id(),
                icon_rect,
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                if response.enabled() {
                    p.header_text
                } else {
                    p.header_muted
                },
            );
            if response.enabled() {
                response
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(tooltip)
            } else {
                if response.contains_pointer() {
                    ui.output_mut(|output| output.cursor_icon = egui::CursorIcon::NotAllowed);
                }
                response.on_disabled_hover_text(tooltip)
            }
        })
        .inner;
    track(ui.ctx(), key, &response);
    response
}

/// Leading icon plus dropdown chevron for [`egui::ComboBox`]. egui exposes
/// only the trailing icon slot, so this paints the leading icon against the
/// button rect and then re-draws the chevron that the custom painter
/// replaced. The selected text carries a matching prefix (see
/// [`COMBO_ICON_PREFIX`]) so the label clears the icon.
pub fn combo_leading_icon(
    ui: &egui::Ui,
    icon_rect: egui::Rect,
    texture: &egui::TextureHandle,
    tint: egui::Color32,
) {
    let button_rect = ui.min_rect().expand2(ui.spacing().button_padding);
    let leading = egui::Align2::LEFT_CENTER.align_size_within_rect(
        egui::vec2(16.0, 16.0),
        egui::Rect::from_min_max(
            egui::pos2(button_rect.left() + 11.0, button_rect.top()),
            egui::pos2(button_rect.right(), button_rect.bottom()),
        ),
    );
    ui.painter().image(
        texture.id(),
        leading,
        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
        tint,
    );
    // The custom painter replaces egui's chevron, so redraw it by hand.
    let center = icon_rect.center();
    let stroke = Stroke {
        width: 2.0_f32,
        color: tint,
    };
    ui.painter().line_segment(
        [
            egui::pos2(center.x - 4.5, center.y - 2.5),
            egui::pos2(center.x, center.y + 2.5),
        ],
        stroke,
    );
    ui.painter().line_segment(
        [
            egui::pos2(center.x, center.y + 2.5),
            egui::pos2(center.x + 4.5, center.y - 2.5),
        ],
        stroke,
    );
}

/// Label prefix that leaves room for [`combo_leading_icon`] inside the
/// ComboBox button.
pub const COMBO_ICON_PREFIX: &str = "      ";

/// egui 0.29 supplies an empty name and omits the selected value for
/// ComboBox::from_id_salt, even when a separate label is associated.
pub fn combo_metadata(response: &egui::Response, label: &str, selected: &str) {
    response.widget_info(|| egui::WidgetInfo {
        current_text_value: Some(selected.to_owned()),
        ..egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, response.enabled(), label)
    });
    let expanded = egui::ComboBox::is_open(&response.ctx, response.id);
    response
        .ctx
        .accesskit_node_builder(response.id, |builder| builder.set_expanded(expanded));
    if expanded {
        response
            .ctx
            .data_mut(|data| data.insert_temp(egui::Id::new("rdlm-open-combo"), response.id));
    }
}

fn paint_primary_focus(ui: &egui::Ui, response: &egui::Response, p: &Palette) {
    if response.enabled() && response.has_focus() {
        // The inner on-accent edge contrasts with peach; the outer stroke
        // contrasts with the page surface in either theme.
        ui.painter().rect_stroke(
            response.rect.expand(3.0),
            egui::Rounding::same(13.0),
            Stroke::new(2.0_f32, p.progress),
        );
    }
}

/// Text button with a leading hand-drawn icon, mirroring [`button`] visuals
/// per action. The icon texture is white, so it is tinted to match the text
/// color: dark brown on normal buttons, on-accent brown on primary buttons.
pub fn icon_text_button(
    ui: &mut egui::Ui,
    key: impl std::hash::Hash,
    texture: &egui::TextureHandle,
    text: &str,
    enabled: bool,
    action: Action,
) -> egui::Response {
    let p = Palette::of(ui);
    let previous_visuals = ui.visuals().clone();
    if matches!(action, Action::Primary) {
        let widgets = &mut ui.visuals_mut().widgets;
        for (widget, fill) in [
            (&mut widgets.inactive, p.accent),
            (&mut widgets.hovered, p.accent_hover),
            (&mut widgets.active, p.accent_pressed),
        ] {
            widget.weak_bg_fill = fill;
            widget.bg_stroke = Stroke::new(1.0_f32, p.progress);
            widget.fg_stroke = Stroke::new(1.5_f32, p.on_accent);
        }
        widgets.active.bg_stroke = Stroke::new(2.0_f32, p.on_accent);
    }
    let tint = match action {
        Action::Primary => p.on_accent,
        Action::Danger => p.danger,
        Action::Normal => p.text,
    };
    let text = RichText::new(text).color(tint);
    let image = egui::Image::new(texture)
        .fit_to_exact_size(egui::vec2(16.0, 16.0))
        .tint(tint);
    let response = ui.add_enabled(
        enabled,
        egui::Button::image_and_text(image, text)
            .sense(action_sense(ui.is_enabled() && enabled))
            .wrap_mode(egui::TextWrapMode::Extend)
            .min_size(egui::vec2(44.0, 44.0)),
    );
    *ui.visuals_mut() = previous_visuals;
    if matches!(action, Action::Primary) {
        paint_primary_focus(ui, &response, &p);
    }
    track(ui.ctx(), key, &response);
    response
}

fn action_sense(enabled: bool) -> egui::Sense {
    // egui 0.29 registers focus interest before it discards disabled focus.
    egui::Sense {
        focusable: enabled,
        ..egui::Sense::click()
    }
}

pub fn track(ctx: &egui::Context, key: impl std::hash::Hash, response: &egui::Response) {
    focus::track(ctx, response);
    if response.enabled() && response.clicked() {
        ctx.data_mut(|data| data.insert_temp(egui::Id::new("rdlm-activated-control"), response.id));
    }
    #[cfg(test)]
    ctx.data_mut(|data| {
        data.get_temp_mut_or_default::<Controls>(egui::Id::new("rdlm-controls"))
            .insert(
                egui::Id::new(key),
                Control {
                    id: response.id,
                    rect: response.rect,
                    interact_rect: response.interact_rect,
                    enabled: response.enabled(),
                },
            );
    });
    #[cfg(not(test))]
    let _ = (ctx, key, response);
}

pub fn begin_frame(ctx: &egui::Context) {
    focus::begin(ctx);
    ctx.data_mut(|data| data.remove::<egui::Id>(egui::Id::new("rdlm-activated-control")));
    #[cfg(test)]
    ctx.data_mut(|data| data.insert_temp(egui::Id::new("rdlm-controls"), Controls::new()));
    #[cfg(not(test))]
    let _ = ctx;
}

pub fn focus_group(ctx: &egui::Context, group: u8) {
    // Scroll content keeps its logical position before the fixed footer even
    // when unscrolled controls have coordinates beyond the viewport.
    ctx.data_mut(|data| data.insert_temp(egui::Id::new("rdlm-focus-group"), group));
}

#[cfg(test)]
pub type Controls = std::collections::HashMap<egui::Id, Control>;

#[cfg(test)]
#[derive(Clone, Copy)]
pub struct Control {
    pub id: egui::Id,
    pub rect: egui::Rect,
    pub interact_rect: egui::Rect,
    pub enabled: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(c: Color32) -> f64 {
        let channel = |v: u8| {
            let s = f64::from(v) / 255.0;
            if s <= 0.04045 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(c.r()) + 0.7152 * channel(c.g()) + 0.0722 * channel(c.b())
    }

    fn contrast(a: Color32, b: Color32) -> f64 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn both_palettes_meet_text_and_control_contrast() {
        for dark in [false, true] {
            let p = Palette::new(dark);
            for bg in [p.canvas, p.surface, p.inset, p.hover] {
                for fg in [p.text, p.muted, p.danger] {
                    assert!(contrast(fg, bg) >= 4.5, "dark={dark}: {fg:?} on {bg:?}");
                }
                assert!(contrast(p.border, bg) >= 3.0, "control border, dark={dark}");
                assert!(
                    contrast(p.progress, bg) >= 3.0,
                    "focus/progress, dark={dark}"
                );
            }
            for bg in [p.accent, p.accent_hover, p.accent_pressed] {
                assert!(contrast(p.on_accent, bg) >= 4.5, "primary, dark={dark}");
            }
            for bg in [p.canvas, p.surface] {
                assert!(
                    contrast(p.accent_text, bg) >= 4.5,
                    "accent text, dark={dark}"
                );
            }
            // Header band colors are identical in both themes.
            assert!(
                contrast(p.header_text, p.header_bg) >= 4.5,
                "header title, dark={dark}"
            );
            assert!(
                contrast(p.header_muted, p.header_bg) >= 4.5,
                "header hint, dark={dark}"
            );
        }
    }

    #[test]
    fn heading_font_renders_bolder_than_body() {
        let ctx = egui::Context::default();
        install_fonts(&ctx);
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let text = "Unduhan 0.2.10".to_owned();
                let body = ui.fonts(|f| {
                    f.layout_no_wrap(text.clone(), FontId::proportional(18.0), Color32::WHITE)
                        .size()
                        .x
                });
                let heading = ui.fonts(|f| {
                    f.layout_no_wrap(text, heading_font(18.0), Color32::WHITE)
                        .size()
                        .x
                });
                assert!(
                    heading > body,
                    "semibold heading must measure wider than regular body"
                );
            });
        });
    }
}
