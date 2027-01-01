use super::*;

pub(super) fn review_preview(source: &str) -> String {
    if source.starts_with("https://") {
        let host = url::Url::parse(source).ok()
            .and_then(|url| url.host_str().map(str::to_owned));
        return host.map_or_else(|| tr("Sumber HTTPS", "HTTPS source").into(), |host| tr_format!("Sumber HTTPS: {host}", "HTTPS source: {host}"));
    }
    if source.starts_with("magnet:") {
        return tr("Sumber magnet BitTorrent v1", "BitTorrent v1 magnet link").into();
    }
    std::path::Path::new(source).file_name().and_then(|name| name.to_str())
        .map_or_else(|| tr("File .torrent lokal", "Local .torrent file").into(), |name| tr_format!("File lokal: {name}", "Local file: {name}"))
}

impl App {
    pub(super) fn filter_count(&self, filter: usize) -> Option<usize> {
        if !self.rows_loaded || !self.torrent.rows_loaded() { return None; }
        Some(self.rows.iter().filter(|row| status_matches(row, filter)).count()
            + self.torrent.rows().iter().filter(|row| row.status.matches_filter(filter)).count())
    }

    pub(super) fn torrent_review_ui(&mut self, ui: &mut egui::Ui) {
        let Some(request) = self.bridge.torrent_reviews.pending() else { return; };
        egui::Frame::none().fill(Palette::of(ui).tint).rounding(8.0).inner_margin(12.0).show(ui, |ui| {
            ui.label(theme::title(tr("Kiriman torrent menunggu pemeriksaan", "Torrent awaiting review"), 18.0));
            ui.add(egui::Label::new(review_preview(&request.source)).wrap());
            theme::hint(ui, tr("Belum mengambil metadata atau membuka jaringan untuk kiriman ini. Pakai hanya mengisi draf, bukan memulai unduhan.", "RDM hasn’t fetched metadata or connected to the network. Use fills in the draft without starting a download."));
            let reason = self.torrent.review_block_reason();
            if let Some(reason) = reason { theme::hint(ui, reason); }
            ui.horizontal_wrapped(|ui| {
                if theme::button(ui, "torrent-review-use", tr("Pakai", "Use"), reason.is_none(), Action::Primary).clicked() {
                    self.torrent.use_review(&mut self.bridge.torrent_reviews);
                }
                if theme::button(ui, "torrent-review-discard", tr("Buang", "Discard"), true, Action::Danger).clicked()
                    && self.bridge.torrent_reviews.take().is_some()
                {
                    self.notice = Some(tr("Kiriman torrent dibuang, tanpa memproses sumbernya.", "Torrent request discarded without processing the source.").into());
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

    /// Feedback under the list that belongs to no single torrent.
    pub(super) fn torrent_messages_ui(&mut self, ui: &mut egui::Ui) {
        let failed = self.torrent.error().is_some();
        if !failed && self.torrent.rows_loaded() {
            return;
        }
        ui.add_space(12.0);
        if failed {
            ui.add(egui::Label::new(RichText::new(tr("Operasi torrent gagal. Buka panel torrent untuk melihat alasan dan mencoba lagi.", "Torrent operation failed. Open the torrent panel for details and try again."))
                .color(Palette::of(ui).danger)).wrap());
        } else {
            theme::hint(ui, tr("Memuat catatan torrent lokal, tanpa membuka sesi jaringan…", "Loading local torrent records offline…"));
        }
    }
}
