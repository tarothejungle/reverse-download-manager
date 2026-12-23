//! White 32 px glyphs from branding/ui-icons (generate.py), drawn at 14 to
//! 20 px and tinted with the theme colors at draw time.

macro_rules! icons {
    ($($name:ident),+ $(,)?) => {
        #[derive(Clone)]
        pub(super) struct Icons {
            $(pub $name: egui::TextureHandle),+
        }

        impl Icons {
            pub fn load(ctx: &egui::Context) -> Self {
                Self {
                    $($name: ctx.load_texture(
                        concat!("rdlm-icon-", stringify!($name)),
                        egui::ColorImage::from_rgba_unmultiplied([32, 32], raster(stringify!($name))),
                        egui::TextureOptions::LINEAR,
                    )),+
                }
            }
        }

        pub(super) fn raster(name: &str) -> &'static [u8] {
            match name {
                $(stringify!($name) => include_bytes!(concat!(
                    "../../../../branding/ui-icons/", stringify!($name), "-32.rgba"
                )),)+
                _ => unreachable!("unknown icon {name}"),
            }
        }

        #[cfg(test)]
        pub(super) const NAMES: &[&str] = &[$(stringify!($name)),+];
    };
}

icons!(
    all, down, pause, play, clock, check, warn, torrent, retry, open, find, sort, plus, close,
    folder, trash, copy, browser, settings, moon, sun, archive, video, audio, disc, document, image,
    program, file,
);

impl Icons {
    /// Shared copy; texture handles are reference counted.
    pub fn of(ctx: &egui::Context) -> Self {
        let id = egui::Id::new("rdlm-icons");
        if let Some(icons) = ctx.data(|data| data.get_temp::<Self>(id)) {
            return icons;
        }
        let icons = Self::load(ctx);
        ctx.data_mut(|data| data.insert_temp(id, icons.clone()));
        icons
    }

    pub fn for_file(&self, name: &str) -> &egui::TextureHandle {
        let extension = name.rsplit_once('.').map(|(_, ext)| ext.to_ascii_lowercase());
        match extension.as_deref().unwrap_or_default() {
            "zip" | "7z" | "rar" | "gz" | "tar" | "xz" | "bz2" | "zst" | "tgz" | "cab" => &self.archive,
            "mp4" | "mkv" | "webm" | "mov" | "avi" | "m4v" | "ts" | "flv" | "wmv" => &self.video,
            "mp3" | "flac" | "m4a" | "wav" | "ogg" | "opus" | "aac" | "wma" => &self.audio,
            "iso" | "img" | "vhd" | "vhdx" | "dmg" => &self.disc,
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "bmp" | "avif" | "psd" => &self.image,
            "exe" | "msi" | "msix" | "apk" | "bat" | "deb" | "rpm" | "jar" => &self.program,
            "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "txt" | "md" | "csv" | "epub"
            | "odt" | "rtf" => &self.document,
            _ => &self.file,
        }
    }
}
