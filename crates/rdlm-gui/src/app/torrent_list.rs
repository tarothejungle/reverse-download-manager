use super::*;

pub(super) fn review_preview(source: &str) -> String {
    if source.starts_with("https://") {
        let host = url::Url::parse(source).ok()
            .and_then(|url| url.host_str().map(str::to_owned));
        return host.map_or_else(|| "Sumber HTTPS".into(), |host| format!("Sumber HTTPS: {host}"));
    }
    if source.starts_with("magnet:") {
        return "Sumber magnet BitTorrent v1".into();
    }
    std::path::Path::new(source).file_name().and_then(|name| name.to_str())
        .map_or_else(|| "File .torrent lokal".into(), |name| format!("File lokal: {name}"))
}

impl App {
    pub(super) fn filter_count(&self, filter: usize) -> Option<usize> {
        if !self.rows_loaded || !self.torrent.rows_loaded() { return None; }
        Some(self.rows.iter().filter(|row| status_matches(row, filter)).count()
            + self.torrent.rows().iter().filter(|row| row.status.matches_filter(filter)).count())
    }

    pub(super) fn stored_counts(&self) -> Vec<String> {
        let mut counts = Vec::new();
        if self.rows_loaded {
            counts.push(format!("{} HTTP/HLS tersimpan", self.rows.len()));
        }
        if self.torrent.rows_loaded() {
            counts.push(format!("{} torrent tersimpan", self.torrent.rows().len()));
        }
        counts
    }

    pub(super) fn torrent_review_ui(&mut self, ui: &mut egui::Ui) {
        let Some(request) = self.bridge.torrent_reviews.pending() else { return; };
        egui::Frame::none().fill(Palette::of(ui).inset).inner_margin(12.0).show(ui, |ui| {
            ui.label(theme::title("Kiriman torrent menunggu pemeriksaan", 18.0));
            ui.add(egui::Label::new(review_preview(&request.source)).wrap());
            theme::hint(ui, "Belum mengambil metadata atau membuka jaringan untuk kiriman ini. Pakai hanya mengisi draf, bukan memulai unduhan.");
            let reason = self.torrent.review_block_reason();
            if let Some(reason) = reason { theme::hint(ui, reason); }
            ui.horizontal_wrapped(|ui| {
                if theme::button(ui, "torrent-review-use", "Pakai", reason.is_none(), Action::Primary).clicked() {
                    self.torrent.use_review(&mut self.bridge.torrent_reviews);
                }
                if theme::button(ui, "torrent-review-discard", "Buang", true, Action::Danger).clicked()
                    && self.bridge.torrent_reviews.take().is_some()
                {
                    self.notice = Some("Kiriman torrent dibuang, tanpa memproses sumbernya.".into());
                }
            });
        });
        ui.add_space(16.0);
    }

    pub(super) fn filtered_torrents(&self) -> Vec<crate::torrent::Row> {
        let mut rows: Vec<_> = self.torrent.rows().iter()
            .filter(|row| row.matches_filter(self.filter, &self.search)).cloned().collect();
        match self.sort {
            0 => rows.sort_by_key(|row| std::cmp::Reverse(row.id)),
            1 => rows.sort_by_key(|row| row.id),
            2 => rows.sort_by_cached_key(|row| (row.name.to_lowercase(), row.id)),
            _ => rows.sort_by_key(|row| (std::cmp::Reverse(row.total), row.id)),
        }
        rows
    }

    pub(super) fn filtered_torrent_count(&self) -> usize {
        self.torrent.rows().iter().filter(|row| row.matches_filter(self.filter, &self.search)).count()
    }

    pub(super) fn torrent_rows_ui(&mut self, ui: &mut egui::Ui, jump: bool) {
        if self.torrent.error().is_some() {
            ui.add(egui::Label::new(RichText::new("Operasi torrent gagal. Buka panel torrent untuk melihat alasan dan mencoba lagi.")
                .color(Palette::of(ui).danger)).wrap());
        }
        if !self.torrent.rows_loaded() {
            if self.torrent.error().is_none() {
                theme::hint(ui, "Memuat catatan torrent lokal, tanpa membuka sesi jaringan…");
            }
            return;
        }
        if self.torrent.rows().is_empty() {
            return;
        }
        let heading = ui.label(theme::title("Torrent", 18.0));
        let rows = self.filtered_torrents();
        if rows.is_empty() {
            theme::hint(ui, "Tidak ada torrent yang cocok dengan pencarian dan filter ini.");
            if jump {
                heading.scroll_to_me_animation(Some(egui::Align::Min), egui::style::ScrollAnimation::none());
            }
        }
        for (index, row) in rows.iter().enumerate() {
            let focus = jump && index == 0;
            ui.push_id(("torrent-download-row", row.id), |ui| self.torrent_list_row(ui, row, focus));
        }
    }

    fn torrent_list_row(&mut self, ui: &mut egui::Ui, row: &crate::torrent::Row, focus: bool) {
        let p = Palette::of(ui);
        let wide = ui.available_width() >= 720.0;
        egui::Frame::none().inner_margin(8.0).show(ui, |ui| {
            let name_width = (ui.available_width() - if wide { 108.0 } else { 0.0 }).max(100.0);
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(name_width);
                    let display = theme::fit_filename(ui, &row.name, name_width, 17.0);
                    let name = ui.add(egui::Label::new(theme::title(display, 17.0)).wrap()).on_hover_text(&row.name);
                    theme::track(ui.ctx(), ("torrent-list-name", row.id), &name);
                    let color = match row.status {
                        crate::torrent::Status::Error => p.danger,
                        crate::torrent::Status::Completed | crate::torrent::Status::Seeding => p.accent_text,
                        _ => p.text,
                    };
                    let text = if row.state == "Menyiapkan file selesai" { row.state.as_str() } else { row.status.label() };
                    let status = ui.label(RichText::new(text).color(color));
                    theme::track(ui.ctx(), ("torrent-list-status", row.id), &status);
                    if let Some(percent) = row.percent() {
                        super::views::progress_bar(ui, ui.available_width(), percent / 100.0, &p, p.inset);
                        ui.horizontal_wrapped(|ui| {
                            theme::hint(ui, format!("{} / {} ({percent:.1}%)", fmt_bytes(row.progress), fmt_bytes(row.total)));
                            theme::hint(ui, format!("Unduh {} · Unggah {}", row.download_speed, row.upload_speed));
                        });
                    } else {
                        let total = if row.total == 0 { "Ukuran belum tersedia".into() }
                            else { format!("File terpilih: {}", fmt_bytes(row.total)) };
                        theme::hint(ui, total);
                        theme::hint(ui, match row.status {
                            crate::torrent::Status::Saved => "Data lama belum diverifikasi ulang. Buka Kelola untuk memeriksa tanpa jaringan.",
                            crate::torrent::Status::Initializing => "Verifikasi data berlangsung; progres unduhan belum tersedia.",
                            crate::torrent::Status::VerifyingOffline => "Memeriksa file dari disk tanpa koneksi peer.",
                            crate::torrent::Status::Error => "Buka Kelola untuk memeriksa alasan torrent terhenti.",
                            _ => "Progres unduhan belum tersedia.",
                        });
                    }
                    if !wide { self.torrent_manage_button(ui, row.id, focus); }
                });
                if wide { self.torrent_manage_button(ui, row.id, focus); }
            });
        });
        ui.separator();
    }

    fn torrent_manage_button(&mut self, ui: &mut egui::Ui, id: u64, focus: bool) {
        let button = theme::button(ui, ("torrent-manage", id), "Kelola", true, Action::Normal);
        if focus {
            theme::focus_and_reveal(ui.ctx(), button.id);
            button.scroll_to_me_animation(None, egui::style::ScrollAnimation::none());
        }
        if button.clicked() {
            self.torrent.open_row(id);
        }
    }
}
