use egui::{Color32, FontFamily, FontId, RichText, Stroke, TextStyle};

mod focus;
pub use focus::{filter_input, finish as finish_frame, focus_and_reveal};

#[derive(Clone, Copy)]
pub struct Palette {
    /// Sidebar and window background; the work area sits on `surface`.
    pub canvas: Color32,
    pub surface: Color32,
    /// Progress tracks and quiet insets.
    pub inset: Color32,
    pub hover: Color32,
    /// Selected rows, the current category and file-type tiles.
    pub tint: Color32,
    pub text: Color32,
    pub muted: Color32,
    /// Outline of fields and checkboxes, at least 3:1 on every background.
    pub border: Color32,
    /// Hairlines and the outline of labelled buttons.
    pub rule: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_pressed: Color32,
    pub on_accent: Color32,
    /// Deeper orange for progress fills and focus strokes where the pale
    /// accent would not reach 3:1 against light surfaces.
    pub progress: Color32,
    /// Orange readable as text on every background in both themes.
    pub accent_text: Color32,
    pub danger: Color32,
}

impl Palette {
    pub fn new(dark: bool) -> Self {
        let rgb = Color32::from_rgb;
        let accent = rgb(252, 176, 126);
        let accent_hover = rgb(255, 197, 158);
        let accent_pressed = rgb(232, 155, 98);
        let on_accent = rgb(47, 28, 7);
        if dark {
            Self {
                canvas: rgb(21, 18, 16),
                surface: rgb(30, 26, 23),
                inset: rgb(64, 53, 45),
                hover: rgb(46, 39, 34),
                tint: rgb(64, 41, 26),
                text: rgb(243, 236, 230),
                muted: rgb(181, 165, 152),
                border: rgb(147, 129, 116),
                rule: rgb(54, 46, 40),
                accent,
                accent_hover,
                accent_pressed,
                on_accent,
                progress: accent,
                accent_text: accent,
                danger: rgb(255, 159, 174),
            }
        } else {
            Self {
                canvas: rgb(247, 245, 243),
                surface: rgb(255, 255, 255),
                inset: rgb(238, 226, 216),
                hover: rgb(239, 233, 228),
                tint: rgb(255, 233, 218),
                text: rgb(35, 26, 19),
                muted: rgb(107, 92, 80),
                border: rgb(140, 123, 107),
                rule: rgb(229, 221, 214),
                accent,
                accent_hover,
                accent_pressed,
                on_accent,
                progress: rgb(208, 88, 6),
                accent_text: rgb(149, 69, 10),
                danger: rgb(173, 31, 58),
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
    v.extreme_bg_color = p.surface;
    v.faint_bg_color = p.inset;
    v.code_bg_color = p.inset;
    v.hyperlink_color = p.accent_text;
    v.warn_fg_color = p.text;
    v.error_fg_color = p.danger;
    v.window_stroke = Stroke::new(1.0_f32, p.rule);
    v.window_rounding = 14.0.into();
    v.menu_rounding = 10.0.into();
    v.window_shadow = dialog_shadow(dark);
    v.popup_shadow = dialog_shadow(dark);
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
        widget.bg_fill = p.surface;
        widget.weak_bg_fill = p.surface;
        widget.bg_stroke = Stroke::new(1.0_f32, p.border);
        widget.fg_stroke = Stroke::new(1.5_f32, p.text);
        widget.rounding = 8.0.into();
        widget.expansion = 0.0;
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.rule);
    v.widgets.hovered.bg_fill = p.hover;
    v.widgets.hovered.weak_bg_fill = p.hover;
    v.widgets.hovered.bg_stroke = Stroke::new(1.5_f32, p.border);
    v.widgets.active.weak_bg_fill = p.tint;
    v.widgets.active.bg_stroke = Stroke::new(2.0_f32, p.progress);
    v.widgets.open.bg_stroke = Stroke::new(2.0_f32, p.progress);
    ctx.set_visuals(v);
    ctx.style_mut(|style| {
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.button_padding = egui::vec2(14.0, 8.0);
        style.spacing.interact_size = egui::vec2(38.0, 38.0);
        style.spacing.combo_width = 150.0;
        style.spacing.icon_width = 18.0;
        style.spacing.icon_width_inner = 10.0;
        style.spacing.icon_spacing = 8.0;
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

fn dialog_shadow(dark: bool) -> egui::epaint::Shadow {
    egui::epaint::Shadow {
        offset: egui::vec2(0.0, 10.0),
        blur: 32.0,
        spread: 0.0,
        color: Color32::from_black_alpha(if dark { 130 } else { 55 }),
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

/// Shortest side of a text button or field.
pub const CONTROL: f32 = 38.0;

fn style_action(ui: &mut egui::Ui, action: Action) {
    let p = Palette::of(ui);
    let widgets = &mut ui.visuals_mut().widgets;
    if matches!(action, Action::Primary) {
        for (widget, fill) in [
            (&mut widgets.inactive, p.accent),
            (&mut widgets.hovered, p.accent_hover),
            (&mut widgets.active, p.accent_pressed),
        ] {
            widget.weak_bg_fill = fill;
            widget.bg_stroke = Stroke::NONE;
            widget.fg_stroke = Stroke::new(1.5_f32, p.on_accent);
        }
        widgets.active.bg_stroke = Stroke::new(2.0_f32, p.on_accent);
    } else {
        // The label identifies the button, so its outline can stay quiet.
        widgets.inactive.bg_stroke = Stroke::new(1.0_f32, p.rule);
        widgets.hovered.bg_stroke = Stroke::new(1.0_f32, p.rule);
    }
}

fn action_color(p: &Palette, action: Action) -> Color32 {
    match action {
        Action::Primary => p.on_accent,
        Action::Danger => p.danger,
        Action::Normal => p.text,
    }
}

pub fn button(
    ui: &mut egui::Ui,
    key: impl std::hash::Hash,
    text: &str,
    enabled: bool,
    action: Action,
) -> egui::Response {
    action_button(ui, key, None, text, enabled, action)
}

/// Text button with a leading glyph tinted to match its label.
pub fn icon_text_button(
    ui: &mut egui::Ui,
    key: impl std::hash::Hash,
    texture: &egui::TextureHandle,
    text: &str,
    enabled: bool,
    action: Action,
) -> egui::Response {
    action_button(ui, key, Some(texture), text, enabled, action)
}

fn action_button(
    ui: &mut egui::Ui,
    key: impl std::hash::Hash,
    texture: Option<&egui::TextureHandle>,
    text: &str,
    enabled: bool,
    action: Action,
) -> egui::Response {
    let p = Palette::of(ui);
    let color = action_color(&p, action);
    let previous_visuals = ui.visuals().clone();
    style_action(ui, action);
    let image = texture.map(|texture| {
        egui::Image::new(texture)
            .fit_to_exact_size(egui::vec2(16.0, 16.0))
            .tint(color)
    });
    let response = ui.add_enabled(
        enabled,
        egui::Button::opt_image_and_text(image, Some(title(text, 14.0).color(color).into()))
            .sense(action_sense(ui.is_enabled() && enabled))
            .wrap_mode(egui::TextWrapMode::Extend)
            .min_size(egui::vec2(CONTROL, CONTROL)),
    );
    *ui.visuals_mut() = previous_visuals;
    if matches!(action, Action::Primary) {
        paint_primary_focus(ui, &response, &p);
    }
    track(ui.ctx(), key, &response);
    response
}

pub fn paint_icon(
    ui: &egui::Ui,
    texture: &egui::TextureHandle,
    center: egui::Pos2,
    size: f32,
    tint: Color32,
) {
    ui.painter().image(
        texture.id(),
        egui::Rect::from_center_size(center, egui::Vec2::splat(size)),
        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
        tint,
    );
}

fn pointer_feedback(ui: &egui::Ui, response: egui::Response) -> egui::Response {
    if response.enabled() {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        if response.contains_pointer() {
            ui.output_mut(|output| output.cursor_icon = egui::CursorIcon::NotAllowed);
        }
        response
    }
}

/// 34 px icon-only target. Custom painting keeps the glyph still through
/// hover, press and focus; `name` is both its accessible name and tooltip.
pub fn icon_button(
    ui: &mut egui::Ui,
    key: impl std::hash::Hash,
    texture: &egui::TextureHandle,
    name: &str,
    enabled: bool,
    action: Action,
) -> egui::Response {
    let p = Palette::of(ui);
    let response = ui
        .add_enabled_ui(enabled, |ui| {
            let (rect, response) =
                ui.allocate_exact_size(egui::vec2(34.0, 34.0), action_sense(ui.is_enabled()));
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, response.enabled(), name)
            });
            let live = response.enabled() && response.hovered();
            if response.enabled() && response.is_pointer_button_down_on() {
                ui.painter().rect_filled(rect, 8.0, p.tint);
            } else if live {
                ui.painter().rect_filled(rect, 8.0, p.hover);
            }
            if response.enabled() && response.has_focus() {
                ui.painter().rect_stroke(rect, 8.0, Stroke::new(2.0_f32, p.progress));
            }
            let tint = if live { action_color(&p, action) } else { p.muted };
            paint_icon(ui, texture, rect.center(), 16.0, tint);
            pointer_feedback(ui, response)
                .on_hover_text(name)
                .on_disabled_hover_text(name)
        })
        .inner;
    track(ui.ctx(), key, &response);
    response
}

/// Sidebar entry: glyph, label and an optional count. `selected` is `None`
/// for plain actions and marks the current view otherwise. A `width` of
/// `None` hugs the content for the horizontal strip on narrow windows.
pub fn nav_item(
    ui: &mut egui::Ui,
    key: impl std::hash::Hash,
    texture: &egui::TextureHandle,
    label: &str,
    count: Option<usize>,
    selected: Option<bool>,
    width: Option<f32>,
) -> egui::Response {
    let p = Palette::of(ui);
    let current = selected == Some(true);
    let (color, quiet) = match ui.visuals().override_text_color {
        _ if current => (p.accent_text, p.accent_text),
        Some(color) => (color, color),
        None => (p.text, p.muted),
    };
    let label_galley =
        ui.fonts(|fonts| fonts.layout_no_wrap(label.to_owned(), heading_font(14.0), color));
    let count_galley = count.map(|count| {
        ui.fonts(|fonts| fonts.layout_no_wrap(count.to_string(), FontId::proportional(14.0), quiet))
    });
    let count_width = count_galley.as_ref().map_or(0.0, |galley| galley.size().x + 8.0);
    let width = width.unwrap_or(10.0 + 16.0 + 10.0 + label_galley.size().x + count_width + 10.0);
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(width, 36.0), action_sense(ui.is_enabled()));
    let name = count.map_or_else(|| label.to_owned(), |count| format!("{label}, {count}"));
    response.widget_info(|| match selected {
        Some(selected) => egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            response.enabled(),
            selected,
            &name,
        ),
        None => egui::WidgetInfo::labeled(egui::WidgetType::Button, response.enabled(), &name),
    });
    if current {
        ui.painter().rect_filled(rect, 8.0, p.tint);
    } else if response.enabled() && response.hovered() {
        ui.painter().rect_filled(rect, 8.0, p.hover);
    }
    if response.enabled() && response.has_focus() {
        ui.painter().rect_stroke(rect, 8.0, Stroke::new(2.0_f32, p.progress));
    }
    let middle = rect.center().y;
    paint_icon(ui, texture, egui::pos2(rect.left() + 18.0, middle), 16.0, quiet);
    let text_top = middle - label_galley.size().y / 2.0;
    ui.painter().galley(egui::pos2(rect.left() + 36.0, text_top), label_galley, color);
    if let Some(galley) = count_galley {
        let position = egui::pos2(rect.right() - 10.0 - galley.size().x, middle - galley.size().y / 2.0);
        ui.painter().galley(position, galley, quiet);
    }
    let response = pointer_feedback(ui, response);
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
        // The inner on-accent edge contrasts with the fill; the outer stroke
        // contrasts with the page surface in either theme.
        ui.painter().rect_stroke(
            response.rect.expand(3.0),
            egui::Rounding::same(11.0),
            Stroke::new(2.0_f32, p.progress),
        );
    }
}

/// Single-line text field with the shared padding.
pub fn field(value: &mut dyn egui::TextBuffer) -> egui::TextEdit<'_> {
    egui::TextEdit::singleline(value)
        .margin(egui::Margin::symmetric(12.0, 9.0))
        .vertical_align(egui::Align::Center)
}

/// Checkbox with square-ish corners, so it never reads as a radio button.
pub fn checkbox(ui: &mut egui::Ui, enabled: bool, widget: egui::Checkbox) -> egui::Response {
    let previous = ui.visuals().widgets.clone();
    let widgets = &mut ui.visuals_mut().widgets;
    for state in [&mut widgets.noninteractive, &mut widgets.inactive, &mut widgets.hovered, &mut widgets.active] {
        state.rounding = 4.0.into();
    }
    let response = ui.add_enabled(enabled, widget);
    ui.visuals_mut().widgets = previous;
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
            for bg in [p.canvas, p.surface, p.inset, p.hover, p.tint] {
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
            for bg in [p.canvas, p.surface, p.hover, p.tint] {
                assert!(
                    contrast(p.accent_text, bg) >= 4.5,
                    "accent text, dark={dark}"
                );
            }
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
