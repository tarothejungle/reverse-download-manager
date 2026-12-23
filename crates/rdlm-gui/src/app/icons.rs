//! Icon textures for the header buttons and toolbar buttons, drawn as white
//! RGBA rasters (branding/ui-icons; toolbar generator included there) and
//! tinted with the theme text color at draw time.

#[derive(Clone)]
pub(super) struct Icons {
    pub gear: egui::TextureHandle,
    pub sun: egui::TextureHandle,
    pub moon: egui::TextureHandle,
    pub funnel: egui::TextureHandle,
    pub sort: egui::TextureHandle,
    pub bulk: egui::TextureHandle,
    pub plus: egui::TextureHandle,
}

impl Icons {
    pub fn load(ctx: &egui::Context) -> Self {
        let load = |name: &str, bytes: &'static [u8]| {
            ctx.load_texture(
                name,
                egui::ColorImage::from_rgba_unmultiplied([64, 64], bytes),
                egui::TextureOptions::LINEAR,
            )
        };
        Self {
            gear: load(
                "rdlm-icon-gear",
                include_bytes!("../../../../branding/ui-icons/gear-64.rgba"),
            ),
            sun: load(
                "rdlm-icon-sun",
                include_bytes!("../../../../branding/ui-icons/sun-64.rgba"),
            ),
            moon: load(
                "rdlm-icon-moon",
                include_bytes!("../../../../branding/ui-icons/moon-64.rgba"),
            ),
            funnel: load(
                "rdlm-icon-funnel",
                include_bytes!("../../../../branding/ui-icons/funnel-64.rgba"),
            ),
            plus: load(
                "rdlm-icon-plus",
                include_bytes!("../../../../branding/ui-icons/plus-64.rgba"),
            ),
            sort: load(
                "rdlm-icon-sort",
                include_bytes!("../../../../branding/ui-icons/sort-64.rgba"),
            ),
            bulk: load(
                "rdlm-icon-bulk",
                include_bytes!("../../../../branding/ui-icons/bulk-64.rgba"),
            ),
        }
    }
}
