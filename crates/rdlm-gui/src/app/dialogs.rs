use super::*;
use std::path::PathBuf;

pub(super) fn show_dialog(
    ctx: &egui::Context,
    key: &str,
    title: &str,
    max_width: f32,
    content: impl FnOnce(&mut egui::Ui),
) {
    let screen = ctx.screen_rect();
    let width = (screen.width() - 64.0).min(max_width).max(100.0);
    let response = egui::Area::new(egui::Id::new(("rdlm-dialog", key)))
        .kind(egui::UiKind::Window)
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .constrain_to(screen.shrink(12.0))
        .movable(false)
        .fade_in(false)
        .sense(egui::Sense {
            click: true,
            drag: false,
            focusable: false,
        })
        .show(ctx, |ui| {
            egui::Frame::window(ui.style())
                .inner_margin(16.0)
                .show(ui, |ui| {
                    ui.set_width(width);
                    ui.set_max_height((screen.height() - 64.0).max(80.0));
                    egui::ScrollArea::vertical()
                        .id_salt(("dialog-scroll", key))
                        .max_height((screen.height() - 64.0).max(80.0))
                        .auto_shrink([false, true])
                        .drag_to_scroll(false)
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.add(egui::Label::new(theme::title(title, 22.0)).wrap());
                            ui.add_space(8.0);
                            content(ui);
                            ui.add_space(4.0);
                        });
                });
        });
    ctx.move_to_top(response.response.layer_id);
    theme::track(ctx, ("dialog", key), &response.response);
}

fn error_text(ui: &mut egui::Ui, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).color(Palette::of(ui).danger)).wrap());
}

fn dialog_notice(ui: &mut egui::Ui, notice: &Option<String>) {
    if let Some(text) = notice {
        ui.separator();
        theme::hint(ui, redact_urls(text));
    }
}

impl App {
    pub(super) fn modal_backdrop(&self, ctx: &egui::Context) {
        let screen = ctx.screen_rect();
        egui::Area::new(egui::Id::new("modal-backdrop"))
            .order(egui::Order::Middle)
            .fixed_pos(screen.min)
            .movable(false)
            .fade_in(false)
            .show(ctx, |ui| {
                ui.allocate_rect(
                    screen,
                    egui::Sense {
                        click: true,
                        drag: true,
                        focusable: false,
                    },
                );
                ui.painter()
                    .rect_filled(screen, 0.0, egui::Color32::from_black_alpha(70));
            });
    }

    fn new_downloads(&self) -> Result<Vec<rdlm_core::NewDownload>, String> {
        let urls = download_urls(&self.add_url).map_err(str::to_owned)?;
        let folder = self.add_folder.trim();
        if folder.is_empty() {
            return Err("Masukkan folder tujuan atau gunakan folder bawaan.".into());
        }
        let folder = PathBuf::from(folder);
        if !folder.is_absolute() {
            return Err("Gunakan lokasi folder lengkap, bukan lokasi relatif.".into());
        }
        let name = (urls.len() == 1 && !self.add_name.trim().is_empty())
            .then(|| self.add_name.trim().to_owned());
        Ok(urls
            .into_iter()
            .map(|url| rdlm_core::NewDownload {
                kind: rdlm_core::DownloadKind::infer(&url),
                url,
                folder: folder.clone(),
                name: name.clone(),
                headers: Default::default(),
                start: self.add_start_now,
            })
            .collect())
    }

    pub(super) fn add_dialog(&mut self, ctx: &egui::Context) {
        show_dialog(ctx, "add", "Tambah unduhan", 600.0, |ui| {
            ui.horizontal(|ui| {
                let response = ui.selectable_label(!self.add_video_tab, "HTTP/HLS");
                theme::track(ui.ctx(), "add-tab-http", &response);
                if response.clicked() && self.add_video_tab {
                    self.add_video_tab = false;
                    self.video.invalidate();
                }
                let response = ui.selectable_label(self.add_video_tab, "Video");
                theme::track(ui.ctx(), "add-tab-video", &response);
                if response.clicked() {
                    self.add_video_tab = true;
                }
                let response = ui.selectable_label(false, "Torrent");
                theme::track(ui.ctx(), "add-tab-torrent", &response);
                if response.clicked() {
                    self.add_open = false;
                    self.video.invalidate();
                    self.torrent.open();
                }
            });
            ui.separator();
            if self.add_video_tab {
                self.video_probe_dialog(ui);
                return;
            }
            theme::hint(ui, "Satu URL HTTP/HTTPS per baris, maksimum 100 URL. Semua alamat diperiksa sebelum dikirim.");
            let label = ui.label("URL unduhan");
            let response = ui
                .add_sized(
                    [ui.available_width(), 112.0],
                    egui::TextEdit::multiline(&mut self.add_url)
                        .margin(egui::Margin::symmetric(12.0, 9.0))
                        .id_source("add-url-input")
                        .hint_text(RichText::new("Tempel URL file atau playlist .m3u8").color(Palette::of(ui).muted))
                        .lock_focus(false),
                )
                .labelled_by(label.id);
            theme::track(ui.ctx(), "add-url-input", &response);
            if self.dialog_just_opened {
                response.request_focus();
                response.scroll_to_me_animation(None, egui::style::ScrollAnimation::none());
            }
            if response.changed() {
                self.add_error = None;
            }
            let count = self
                .add_url
                .lines()
                .filter(|line| !line.trim().is_empty())
                .count();
            if count > 0 {
                theme::hint(ui, format!("{count} URL diisi"));
            }
            let label = ui.label("Nama file (opsional, hanya untuk satu URL)");
            let response = ui
                .add_enabled_ui(count <= 1, |ui| {
                    ui.add_sized(
                        [ui.available_width(), 44.0],
                        theme::field(&mut self.add_name)
                            .id_source("add-name-input")
                            .hint_text(RichText::new("Kosongkan untuk memakai nama dari URL").color(Palette::of(ui).muted)),
                    )
                })
                .inner
                .labelled_by(label.id);
            theme::track(ui.ctx(), "add-name-input", &response);
            if response.changed() {
                self.add_error = None;
            }
            if count > 1 {
                theme::hint(ui, "Nama ditentukan per URL. Nama yang diisi di atas tidak dipakai untuk kiriman massal.");
            }
            theme::hint(ui, "Karakter yang tidak diizinkan Windows diganti oleh engine. Untuk HLS, gunakan nama berakhiran .ts.");
            let label = ui.label("Folder tujuan");
            let response = ui
                .add_sized(
                    [ui.available_width(), 44.0],
                    theme::field(&mut self.add_folder).id_source("add-folder-input"),
                )
                .labelled_by(label.id);
            theme::track(ui.ctx(), "add-folder-input", &response);
            if response.changed() {
                self.add_error = None;
            }
            if theme::button(
                ui,
                "add-default-folder",
                "Gunakan folder bawaan",
                true,
                Action::Normal,
            )
            .clicked()
            {
                self.add_folder = self.bridge.default_folder.display().to_string();
                self.add_error = None;
            }
            let response = theme::checkbox(ui, true, egui::Checkbox::new(
                &mut self.add_start_now,
                "Masukkan ke antrean setelah ditambah",
            ));
            theme::track(ui.ctx(), "add-start", &response);
            theme::hint(ui, "Batas aktif menentukan kapan unduhan mulai. Jika antrean dijeda, lanjutkan dulu antreannya.");
            theme::hint(ui, "HLS hanya mendukung media playlist .ts tanpa enkripsi. Sesi browser HTTPS dikirim lewat ekstensi dengan izin host tujuan dan tidak disimpan di disk.");
            if let Some(error) = &self.add_error {
                error_text(ui, error);
            }
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                if theme::button(ui, "add-cancel", "Batal", true, Action::Normal).clicked() {
                    self.add_open = false;
                }
                let label = if self.add_start_now { "Tambahkan ke antrean" } else { "Simpan dijeda" };
                if theme::button(ui, "add-submit", label, true, Action::Primary).clicked() {
                    match self.new_downloads() {
                        Err(error) => self.add_error = Some(error),
                        Ok(downloads) => {
                            let count = downloads.len();
                            for new in downloads { self.bridge.send(Command::Add(new)); }
                            self.add_open = false;
                            self.add_url.clear();
                            self.add_name.clear();
                            self.add_error = None;
                            self.notice = Some(format!("Permintaan menambah {count} unduhan dikirim. Konflik tujuan akan meminta persetujuan."));
                        }
                    }
                }
            });
        });
    }

    fn video_probe_dialog(&mut self, ui: &mut egui::Ui) {
        use rdlm_core::video_metadata::MP3;
        theme::hint(ui, "Periksa satu video, lalu pilih kualitas video atau audio saja. Playlist dan DRM tidak didukung.");
        let label = ui.label("URL halaman video");
        let response = ui.add_sized(
            [ui.available_width(), 44.0],
            theme::field(&mut self.video_url)
                .id_source("video-url-input")
                .hint_text(RichText::new("https://").color(Palette::of(ui).muted)),
        ).labelled_by(label.id);
        theme::track(ui.ctx(), "video-url-input", &response);
        if response.changed() {
            self.video.invalidate();
        }
        if theme::button(ui, "video-probe", "Periksa video", self.video.pending.is_none(), Action::Primary).clicked() {
            let url = self.video_url.trim();
            match rdlm_core::video_metadata::validate_page_url(url) {
                Err(error) => self.video.result = Some(Err(error.into())),
                Ok(()) => {
                    let url = url.to_owned();
                    let request = self.video.begin();
                    if let Err(error) = self.bridge.send_checked(Command::VideoProbe { request, url }) {
                        self.video.finish(request, Err(error));
                    }
                }
            }
        }
        let has_choices = matches!(self.video.result, Some(Ok(_)));
        if has_choices && theme::button(ui, "video-close", "Tutup", true, Action::Normal).clicked() {
            self.add_open = false;
            self.video.invalidate();
            return;
        }
        if self.video.pending.is_some() {
            ui.label("Memeriksa video...");
        } else if let Some(result) = &self.video.result {
            match result {
                Err(error) => error_text(ui, &redact_urls(error)),
                Ok(metadata) => {
                    ui.add(egui::Label::new(theme::title(redact_urls(&metadata.title), 17.0)).wrap());
                    ui.label("Pilih format unduhan:");
                    let mut submit = None;
                    egui::ScrollArea::vertical().max_height(170.0).show(ui, |ui| {
                    if metadata.mp3_source().is_some() {
                        let choice = ui.radio(self.video.selected.as_deref() == Some(MP3), "Audio saja · MP3 · kualitas tinggi");
                        theme::track(ui.ctx(), ("video-quality", MP3), &choice);
                        if choice.clicked() { self.video.selected = Some(MP3.into()); }
                    }
                    for format in &metadata.formats {
                        let quality = format.height.map(|height| format!("{height}p"))
                            .unwrap_or_else(|| "Resolusi tidak diketahui".into());
                        let audio = if format.has_audio { "dengan audio" } else { "gabung audio ke MKV" };
                        let enabled = rdlm_core::video_metadata::select_format(metadata, &format.id, true).is_ok();
                        let label = if format.audio_only {
                            let rate = format.kbps.map(|n| format!(" · {n} kbps")).unwrap_or_default();
                            format!("Audio saja · {}{rate} · ID {}", format.extension, format.id)
                        } else {
                            format!("{quality} · {} · {audio} · ID {}", format.extension, format.id)
                        };
                        let choice = ui.add_enabled(enabled, egui::RadioButton::new(self.video.selected.as_ref() == Some(&format.id), label));
                        theme::track(ui.ctx(), ("video-quality", format.id.as_str()), &choice);
                        if choice.clicked() {
                            self.video.selected = Some(format.id.clone());
                        }
                    }
                    });
                    let selected = self.video.selected.as_deref();
                    let ext = match selected {
                        Some(MP3) if metadata.mp3_source().is_some() => Some("mp3"),
                        _ => metadata.formats.iter().find(|f| Some(f.id.as_str()) == selected)
                            .map(|f| if f.has_audio { f.extension.as_str() } else { "mkv" }),
                    };
                    if let (Some(id), Some(ext)) = (selected, ext) {
                        let label = ui.label(format!("Nama tanpa ekstensi (.{ext})"));
                        let name = ui.add(theme::field(&mut self.video.filename).hint_text(RichText::new("video").color(Palette::of(ui).muted))).labelled_by(label.id);
                        theme::track(ui.ctx(), "video-name", &name);
                        let label = ui.label("Folder tujuan");
                        let folder = ui.add(theme::field(&mut self.add_folder)).labelled_by(label.id);
                        theme::track(ui.ctx(), "video-folder", &folder);
                        let start = theme::checkbox(ui, true, egui::Checkbox::new(&mut self.add_start_now, "Masukkan ke antrean setelah ditambah"));
                        theme::track(ui.ctx(), "video-start", &start);
                        theme::hint(ui, "Nama sama diberi nomor. Setelah dijeda, unduhan dimulai ulang dari awal.");
                        let action = if self.add_start_now { "Tambahkan ke antrean" } else { "Simpan dijeda" };
                        if theme::button(ui, "video-submit", action, !self.add_folder.trim().is_empty(), Action::Primary).clicked() {
                            let base = self.video.filename.trim();
                            let fallback = rdlm_core::video_output::suggested_stem(&redact_urls(&metadata.title));
                            let base = if base.is_empty() { &fallback } else { base };
                            submit = Some(Command::AddVideo(rdlm_core::NewDownload {
                                kind: rdlm_core::DownloadKind::Video, url: self.video_url.trim().into(),
                                name: Some(format!("{base}.{ext}")), folder: self.add_folder.trim().into(),
                                headers: Default::default(), start: self.add_start_now,
                            }, id.to_owned()));
                        }
                    }
                    if let Some(cmd) = submit {
                        match self.bridge.send_checked(cmd) {
                            Ok(()) => { self.add_open = false; self.video.invalidate(); }
                            Err(error) => error_text(ui, &error),
                        }
                    }
                }
            }
        }
        ui.add_space(8.0);
        if !has_choices && theme::button(ui, "video-close", "Tutup", true, Action::Normal).clicked() {
            self.add_open = false;
            self.video.invalidate();
        }
    }

    pub(super) fn settings_window(&mut self, ctx: &egui::Context) {
        show_dialog(ctx, "settings", "Pengaturan RDM", 600.0, |ui| {
            ui.label(theme::title("Folder bawaan", 17.0));
            let label = ui.label("Folder untuk unduhan baru");
            let response = ui
                .add_sized(
                    [ui.available_width(), 44.0],
                    theme::field(&mut self.settings_edit.download_dir)
                        .id_source("settings-folder-input"),
                )
                .labelled_by(label.id);
            theme::track(ui.ctx(), "settings-folder-input", &response);
            if self.dialog_just_opened {
                response.request_focus();
                response.scroll_to_me_animation(None, egui::style::ScrollAnimation::none());
            }
            if response.changed() {
                self.settings_error = None;
            }
            if theme::button(
                ui,
                "settings-default-folder",
                "Pulihkan folder bawaan",
                true,
                Action::Normal,
            )
            .clicked()
            {
                self.settings_edit.download_dir = self.fallback_dir().display().to_string();
                self.settings_error = None;
            }
            theme::hint(ui, "Perubahan folder bawaan berlaku setelah aplikasi dibuka ulang. Lokasi unduhan yang sudah ada tidak dipindahkan.");
            ui.add_space(12.0);
            if theme::button(ui, "settings-torrent", "Buka torrent", true, Action::Normal).clicked() {
                self.settings_open = false;
                self.torrent.open();
            }
            ui.label(theme::title("Antrean unduhan", 17.0));
            if theme::button(ui, "queue-limits", "Atur batas antrean", self.queue.as_ref().is_some_and(|queue| !queue.shutting_down), Action::Normal).clicked() {
                self.settings_open = false;
                self.queue_limits_open = true;
            }
            ui.label(theme::title("API integrasi", 17.0));
            let response = theme::checkbox(ui, true, egui::Checkbox::new(
                &mut self.settings_edit.api_enabled,
                "Aktifkan API di loopback perangkat ini",
            ));
            theme::track(ui.ctx(), "settings-api", &response);
            let label = ui.label("Port pilihan (0 untuk dipilih sistem)");
            let response = ui
                .add(egui::DragValue::new(&mut self.settings_edit.port).range(0..=u16::MAX))
                .labelled_by(label.id);
            theme::track(ui.ctx(), "settings-port", &response);
            theme::hint(ui, "RDM memakai 15152. Port 15151 dicadangkan untuk aplikasi lain. Jika port pilihan sibuk, sistem memilih port lain.");
            theme::hint(ui, self.integration_display());
            let response = theme::checkbox(ui, true, egui::Checkbox::new(
                &mut self.settings_edit.api_auth_enabled,
                "Wajibkan kunci API untuk integrasi HTTP",
            ));
            theme::track(ui.ctx(), "settings-auth", &response);
            let label = ui.label("Kunci API RDM");
            let response = ui
                .add_sized(
                    [ui.available_width(), 44.0],
                    theme::field(&mut self.settings_edit.api_key)
                        .id_source("settings-key-input")
                        .password(!self.reveal_key),
                )
                .labelled_by(label.id);
            theme::track(ui.ctx(), "settings-key-input", &response);
            let response = theme::checkbox(ui, true, egui::Checkbox::new(&mut self.reveal_key, "Tampilkan kunci API"));
            theme::track(ui.ctx(), "settings-key-reveal", &response);
            ui.horizontal_wrapped(|ui| {
                if theme::button(
                    ui,
                    "settings-key-generate",
                    "Buat kunci baru",
                    true,
                    Action::Normal,
                )
                .clicked()
                {
                    self.settings_edit.api_key = rdlm_server::config::generate_api_key();
                }
                if theme::button(
                    ui,
                    "settings-key-copy",
                    "Salin kunci",
                    !self.settings_edit.api_key.trim().is_empty(),
                    Action::Normal,
                )
                .clicked()
                {
                    ui.ctx().copy_text(self.settings_edit.api_key.trim().into());
                }
            });
            theme::hint(ui, "Kunci API tersimpan di settings.json saat Anda menyimpan. Jangan bagikan kunci atau isi clipboard. Ini bukan cookie sesi Drive.");
            ui.add_space(12.0);
            ui.label(theme::title("Lokasi konfigurasi RDM", 17.0));
            ui.add(egui::Label::new(&self.config_dir_str).wrap());
            ui.horizontal_wrapped(|ui| {
                if theme::button(
                    ui,
                    "settings-config-copy",
                    "Salin lokasi konfigurasi",
                    true,
                    Action::Normal,
                )
                .clicked()
                {
                    ui.ctx().copy_text(self.config_dir_str.clone());
                }
                if theme::button(
                    ui,
                    "settings-config-folder",
                    "Buka konfigurasi",
                    true,
                    Action::Normal,
                )
                .clicked()
                {
                    self.bridge
                        .send(Command::OpenFolder(PathBuf::from(&self.config_dir_str)));
                }
            });
            if let Some(error) = &self.settings_error {
                error_text(ui, error);
            }
            dialog_notice(ui, &self.notice);
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                if theme::button(ui, "settings-close", "Tutup", true, Action::Normal).clicked() {
                    self.cancel_dialog(Dialog::Settings);
                }
                if theme::button(
                    ui,
                    "settings-save",
                    "Simpan pengaturan",
                    true,
                    Action::Primary,
                )
                .clicked()
                {
                    let folder = self.settings_edit.download_dir.trim();
                    self.settings_error =
                        if !folder.is_empty() && !PathBuf::from(folder).is_absolute() {
                            Some(
                            "Gunakan lokasi folder lengkap, atau kosongkan untuk folder bawaan."
                                .into(),
                        )
                        } else if self.settings_edit.port == 15151 {
                            Some("Port 15151 dicadangkan untuk aplikasi lain. Pilih 15152 atau port lain.".into())
                        } else if self.settings_edit.api_enabled
                            && self.settings_edit.api_auth_enabled
                            && self.settings_edit.api_key.trim().is_empty()
                        {
                            Some("Isi kunci API sebelum mewajibkan autentikasi.".into())
                        } else {
                            None
                        };
                    if self.settings_error.is_none() {
                        let settings = self
                            .settings_edit
                            .clone()
                            .into_settings(&self.fallback_dir());
                        self.bridge.send(Command::ApplySettings(Box::new(settings)));
                        self.notice = Some("Menyimpan pengaturan RDM…".into());
                    }
                }
            });
        });
    }

    pub(super) fn conflict_window(&mut self, ctx: &egui::Context) {
        let Some(pending) = self.conflicts.front().cloned() else {
            return;
        };
        show_dialog(ctx, "conflict", "Tujuan sudah dipakai", 580.0, |ui| {
            ui.label("Lokasi yang dilaporkan engine:");
            ui.add(egui::Label::new(&pending.path).wrap());
            theme::hint(ui, "Beri nomor membuat nama baru tanpa mengganti file lama. Batal melewatkan kiriman ini.");
            ui.add_space(8.0);
            error_text(ui, "Ganti file menghapus file tujuan dan progres unduhan lama. Tindakan ini tidak dapat dibatalkan.");
            theme::hint(ui, "Jika unduhan lama masih aktif, jeda dahulu. Engine tetap memeriksa konflik saat tindakan diterapkan.");
            let response = theme::checkbox(ui, true, egui::Checkbox::new(
                &mut self.replace_confirmed,
                "Saya mengizinkan file lama dan progresnya dihapus",
            ));
            theme::track(ui.ctx(), "conflict-consent", &response);
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                let cancel = theme::button(ui, "conflict-cancel", "Batal", true, Action::Normal);
                if self.dialog_just_opened {
                    cancel.request_focus();
                    cancel.scroll_to_me_animation(None, egui::style::ScrollAnimation::none());
                }
                if cancel.clicked() {
                    self.finish_conflict(None);
                }
                if theme::button(ui, "conflict-numbered", "Beri nomor", true, Action::Primary)
                    .clicked()
                {
                    self.finish_conflict(Some(rdlm_core::ConflictPolicy::Numbered));
                }
                if theme::button(
                    ui,
                    "conflict-replace",
                    "Ganti file",
                    self.replace_confirmed,
                    Action::Danger,
                )
                .clicked()
                {
                    self.finish_conflict(Some(rdlm_core::ConflictPolicy::Replace));
                }
            });
        });
    }

    pub(super) fn confirm_window(&mut self, ctx: &egui::Context) {
        let Some(confirm) = &self.confirm_remove else {
            return;
        };
        let items = confirm.items.clone();
        let mut delete_file = confirm.delete_file;
        let mut cancel = false;
        let mut remove = false;
        show_dialog(ctx, "remove", "Hapus unduhan?", 580.0, |ui| {
            ui.label(format!("{} unduhan dalam konfirmasi ini:", items.len()));
            for (id, name) in &items {
                ui.add(egui::Label::new(format!("ID {id}: {name}")).wrap());
            }
            ui.add_space(8.0);
            theme::hint(ui, "Daftar ini tetap sama walaupun filter atau snapshot berubah. Unduhan aktif akan dihentikan sebelum dihapus.");
            let response = theme::checkbox(ui, true, egui::Checkbox::new(
                &mut delete_file,
                "Hapus juga file hasil, termasuk file belum lengkap",
            ));
            theme::track(ui.ctx(), "remove-files", &response);
            if delete_file {
                error_text(
                    ui,
                    "File hasil akan dihapus dari disk. Tindakan ini tidak dapat dibatalkan.",
                );
            } else {
                theme::hint(ui, "File hasil tetap ada di disk. Entri, progres internal, dan segmen sementara HLS dihapus dari RDM.");
            }
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                let response = theme::button(ui, "remove-cancel", "Batal", true, Action::Normal);
                if self.dialog_just_opened {
                    response.request_focus();
                    response.scroll_to_me_animation(None, egui::style::ScrollAnimation::none());
                }
                cancel = response.clicked();
                let label = if delete_file {
                    "Hapus daftar dan file"
                } else {
                    "Hapus dari daftar"
                };
                remove = theme::button(
                    ui,
                    "remove-confirm",
                    label,
                    !items.is_empty(),
                    Action::Danger,
                )
                .clicked();
            });
        });
        if remove {
            if self
                .details_id
                .is_some_and(|id| items.iter().any(|(item, _)| *item == id))
            {
                self.details_id = None;
                self.connections_edit = None;
            }
            for (id, _) in items {
                self.bridge.send(Command::Remove(id, delete_file));
            }
            self.confirm_remove = None;
            self.notice = Some(
                "Permintaan penghapusan dikirim. Daftar berubah setelah engine menghapus entri."
                    .into(),
            );
        } else if cancel {
            self.confirm_remove = None;
        } else if let Some(confirm) = &mut self.confirm_remove {
            confirm.delete_file = delete_file;
        }
    }

    pub(super) fn details_window(&mut self, ctx: &egui::Context, id: u64) {
        let Some(row) = self.rows.iter().find(|row| row.id == id).cloned() else {
            self.details_id = None;
            self.connections_edit = None;
            return;
        };
        let default = self
            .queue
            .as_ref()
            .map_or(8, |q| q.settings.default_threads);
        if self
            .connections_edit
            .as_ref()
            .is_none_or(|edit| edit.id != id)
        {
            self.connections_edit = Some(ConnectionsEdit::from(&row, default));
        }
        self.connections_edit.as_mut().unwrap().sync(&row, default);
        show_dialog(ctx, "details", "Detail unduhan", 640.0, |ui| {
            ui.add(egui::Label::new(theme::title(&row.name, 18.0)).wrap());
            let status = match row.status {
                DownloadStatus::Downloading => "Mengunduh",
                DownloadStatus::Paused => "Dijeda",
                DownloadStatus::Queued => "Menunggu antrean",
                DownloadStatus::Completed => "Selesai",
                DownloadStatus::Error => "Gagal",
            };
            ui.label(format!("ID {} · {status}", row.id));
            theme::hint(
                ui,
                format!(
                    "{} / {}",
                    fmt_bytes(row.downloaded),
                    row.total
                        .map(fmt_bytes)
                        .unwrap_or_else(|| "ukuran belum diketahui".into())
                ),
            );
            if row.status == DownloadStatus::Downloading {
                theme::hint(
                    ui,
                    format!(
                        "{}/s · sisa {}",
                        fmt_bytes(row.speed_bps.max(0.0) as u64),
                        fmt_eta(row.eta)
                    ),
                );
            }
            if let Some(error) = &row.last_error {
                ui.label(theme::title("Alasan unduhan terhenti", 17.0));
                error_text(ui, error);
            }
            ui.add_space(8.0);
            ui.label(theme::title("URL sumber", 17.0));
            theme::hint(
                ui,
                "URL dapat memuat token akses. Jangan bagikan tanpa memeriksanya.",
            );
            ui.add(egui::Label::new(RichText::new(&row.url).monospace()).wrap());
            if theme::button(ui, "details-url-copy", "Salin URL", true, Action::Normal).clicked() {
                ui.ctx().copy_text(row.url.clone());
            }
            ui.label(theme::title("Lokasi file", 17.0));
            let path = PathBuf::from(&row.folder).join(&row.name);
            ui.add(egui::Label::new(path.display().to_string()).wrap());
            ui.horizontal_wrapped(|ui| {
                if theme::button(ui, "details-folder", "Buka folder", true, Action::Normal)
                    .clicked()
                {
                    self.bridge
                        .send(Command::OpenFolder(PathBuf::from(&row.folder)));
                }
                if theme::button(
                    ui,
                    "details-path-copy",
                    "Salin lokasi file",
                    true,
                    Action::Normal,
                )
                .clicked()
                {
                    ui.ctx().copy_text(path.display().to_string());
                }
            });
            ui.add_space(12.0);
            self.connections_ui(ui, &row, default);
            self.order_ui(ui, id);
            dialog_notice(ui, &self.notice);
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                let close =
                    theme::button(ui, "details-close", "Tutup detail", true, Action::Normal);
                if self.dialog_just_opened {
                    close.request_focus();
                    close.scroll_to_me_animation(None, egui::style::ScrollAnimation::none());
                }
                if close.clicked() {
                    self.cancel_dialog(Dialog::Details(id));
                }
                if startable(&row)
                    && theme::button(
                        ui,
                        "details-start",
                        if row.status == DownloadStatus::Error {
                            "Coba ulang"
                        } else {
                            "Mulai"
                        },
                        true,
                        Action::Normal,
                    )
                    .clicked()
                {
                    self.bridge.send(Command::Start(id));
                }
                if pausable(&row)
                    && theme::button(ui, "details-pause", "Jeda", true, Action::Normal).clicked()
                {
                    self.bridge.send(Command::Pause(id));
                }
                if theme::button(ui, "details-remove", "Hapus unduhan…", true, Action::Danger)
                    .clicked()
                {
                    self.confirm_remove = Some(ConfirmRemove {
                        items: vec![(id, row.name.clone())],
                        delete_file: false,
                    });
                }
            });
        });
    }

    fn connections_ui(&mut self, ui: &mut egui::Ui, row: &Row, default: u32) {
        ui.label(theme::title("Koneksi per unduhan", 17.0));
        let can_edit = row.status != DownloadStatus::Downloading
            && self
                .queue
                .as_ref()
                .is_some_and(|queue| !queue.shutting_down && !queue.active.contains(&row.id));
        theme::hint(
            ui,
            match row.threads {
                Some(value) => format!("Tersimpan: {value} koneksi."),
                None => format!(
                    "Tersimpan: memakai bawaan antrean ({default} koneksi untuk job berikutnya)."
                ),
            },
        );
        let edit = self.connections_edit.as_mut().unwrap();
        let mut save = false;
        ui.add_enabled_ui(can_edit, |ui| {
            let response = theme::checkbox(ui, true, egui::Checkbox::new(&mut edit.use_default, "Gunakan batas bawaan antrean"));
            theme::track(ui.ctx(), "connections-default", &response);
            ui.horizontal_wrapped(|ui| {
                let label = ui.label("Jumlah koneksi (1-32)");
                let response = ui
                    .add_enabled(
                        !edit.use_default,
                        egui::DragValue::new(&mut edit.threads).range(1..=32),
                    )
                    .labelled_by(label.id);
                theme::track(ui.ctx(), "connections-input", &response);
                let dirty = edit.value() != edit.saved;
                save = theme::button(
                    ui,
                    "connections-save",
                    "Simpan koneksi",
                    dirty,
                    Action::Normal,
                )
                .clicked();
                if theme::button(
                    ui,
                    "connections-reset",
                    "Batalkan perubahan koneksi",
                    dirty,
                    Action::Normal,
                )
                .clicked()
                {
                    *edit = ConnectionsEdit::from(row, default);
                }
            });
        });
        if save {
            self.bridge
                .send(Command::SetConnections(row.id, edit.value()));
        }
        if !can_edit {
            theme::hint(
                ui,
                "Jeda unduhan dan tunggu worker berhenti sebelum mengubah koneksi.",
            );
        } else {
            theme::hint(ui, "Koneksi dikunci saat job mendapat slot aktif dan tetap sama selama retry. Perubahan berlaku untuk job berikutnya.");
        }
    }

    fn order_ui(&self, ui: &mut egui::Ui, id: u64) {
        let Some(queue) = &self.queue else {
            return;
        };
        let waiting: Vec<usize> = queue
            .settings
            .order
            .iter()
            .enumerate()
            .filter(|(_, item)| !queue.active.contains(item))
            .map(|(index, _)| index)
            .collect();
        let Some(position) = waiting
            .iter()
            .position(|index| queue.settings.order[*index] == id)
        else {
            return;
        };
        ui.add_space(12.0);
        ui.label(theme::title("Urutan antrean", 17.0));
        theme::hint(
            ui,
            format!(
                "Posisi {} dari {} unduhan menunggu. Mengubah urutan tidak memutus job aktif.",
                position + 1,
                waiting.len()
            ),
        );
        ui.horizontal_wrapped(|ui| {
            for (key, label, next) in [
                ("order-up", "Naik urutan", position.checked_sub(1)),
                (
                    "order-down",
                    "Turun urutan",
                    (position + 1 < waiting.len()).then_some(position + 1),
                ),
            ] {
                if theme::button(
                    ui,
                    key,
                    label,
                    next.is_some() && !queue.shutting_down,
                    Action::Normal,
                )
                .clicked()
                {
                    let mut order = queue.settings.order.clone();
                    order.swap(waiting[position], waiting[next.unwrap()]);
                    self.bridge.send(Command::ReorderQueue(order));
                }
            }
        });
    }
}
