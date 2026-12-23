//! Torrent panel keeps consent and source inspection distinct from payload start.

use crate::torrent::{Command, FileRow, Row, Update, Worker};
use eframe::egui;
use rdlm_torrent::transfer::TransferPolicy;
use rdlm_server::torrent_review::{TorrentReviewInbox, MAX_SOURCE_BYTES};
use std::{collections::BTreeMap, num::NonZeroU32, path::PathBuf, sync::mpsc};

#[cfg(test)]
mod tests;

#[derive(Clone, PartialEq, Eq)]
struct PolicyDraft {
    seed: bool,
    download: String,
    upload: String,
}

impl From<TransferPolicy> for PolicyDraft {
    fn from(policy: TransferPolicy) -> Self {
        let rate = |value: Option<NonZeroU32>| value.map_or(0, |value| value.get() / 1024).to_string();
        Self { seed: policy.seed_after_complete, download: rate(policy.download_bps), upload: rate(policy.upload_bps) }
    }
}

impl PolicyDraft {
    fn parse(&self) -> Result<TransferPolicy, String> {
        let rate = |value: &str| {
            let value = value.trim();
            if value.is_empty() || value.len() > 10 || !value.bytes().all(|byte| byte.is_ascii_digit()) {
                return Err("Isi batas kecepatan dengan angka bulat KiB/s; 0 untuk tanpa batas.".to_owned());
            }
            let kib = value.parse::<u32>().map_err(|_| "Batas kecepatan terlalu besar.".to_owned())?;
            let bps = kib.checked_mul(1024).ok_or_else(|| "Batas kecepatan maksimum 4.194.303 KiB/s.".to_owned())?;
            Ok(NonZeroU32::new(bps))
        };
        let policy = TransferPolicy {
            seed_after_complete: self.seed,
            download_bps: rate(&self.download)?,
            upload_bps: rate(&self.upload)?,
        };
        policy.validate().map_err(|error| error.to_string())?;
        Ok(policy)
    }

    fn show(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, id: Option<u64>, editable: bool, consent: bool) {
        let owner = id.map_or_else(|| "torrent baru".into(), |id| format!("torrent {id}"));
        let response = crate::theme::checkbox(ui, editable && (consent || self.seed),
            egui::Checkbox::new(&mut self.seed, format!("Lanjutkan seeding setelah selesai ({owner})")));
        crate::theme::track(ctx, ("torrent-seed", id), &response);
        ui.label("Seeding opt-in berjalan sampai Pause. Mengaktifkannya tidak membuka koneksi.");
        for (kind, title, value) in [("download", "unduh", &mut self.download), ("upload", "unggah", &mut self.upload)] {
            let label = ui.label(format!("Batas {title} {owner} (KiB/s)"));
            let response = ui.add_enabled(editable,
                crate::theme::field(value).desired_width(ui.available_width())
                    .min_size(egui::vec2(0.0, 44.0)).char_limit(10)).labelled_by(label.id);
            crate::theme::track(ctx, ("torrent-limit", id, kind), &response);
        }
        ui.label("0 = tanpa batas; nilai nonnol minimum 16 KiB/s. Batas payload mengizinkan burst awal; bukan batas trafik protokol.");
    }
}

#[derive(Clone, Copy)]
enum PickerKind { Source, Folder }

struct Picker {
    kind: PickerKind,
    result: mpsc::Receiver<Result<Option<PathBuf>, String>>,
}

struct SavedDraft {
    source: String,
    folder: String,
    peers: String,
    files: Vec<FileRow>,
    selected: Vec<bool>,
    policy: PolicyDraft,
}

#[cfg(test)]
mod picker_tests {
    use super::*;

    #[test]
    fn source_pick_clears_metadata_without_granting_consent() {
        let (worker, _commands, _updates) = Worker::test_channel();
        let mut view = TorrentView::with_worker(worker);
        view.source = "previous".into();
        view.selected = vec![true];
        view.apply_pick(PickerKind::Source, Some(PathBuf::from("fixture.torrent")));
        assert_eq!(view.source, "fixture.torrent");
        assert!(view.selected.is_empty());
        assert!(!view.consent);
        assert!(!view.busy);
    }

    #[test]
    fn cancel_preserves_input_and_folder_pick_preserves_selection() {
        let (worker, _commands, _updates) = Worker::test_channel();
        let mut view = TorrentView::with_worker(worker);
        view.source = "previous".into();
        view.folder = "old-folder".into();
        view.selected = vec![true, false];
        view.apply_pick(PickerKind::Source, None);
        view.apply_pick(PickerKind::Folder, None);
        assert_eq!(view.source, "previous");
        assert_eq!(view.folder, "old-folder");
        view.apply_pick(PickerKind::Folder, Some(PathBuf::from("new-folder")));
        assert_eq!(view.folder, "new-folder");
        assert_eq!(view.selected, vec![true, false]);
        assert!(!view.consent);
    }
}

pub(super) struct TorrentView {
    worker: Worker,
    open: bool,
    source: String,
    folder: String,
    peers: String,
    consent: bool,
    busy: bool,
    inspecting: bool,
    verifying_offline: bool,
    files: Vec<FileRow>,
    selected: Vec<bool>,
    metadata_current: bool,
    saved_draft: Option<SavedDraft>,
    rows: Vec<Row>,
    rows_loaded: bool,
    completion_notice: Option<String>,
    open_folder: Option<PathBuf>,
    file_choices: Option<u64>,
    error: Option<String>,
    picker: Option<Picker>,
    exiting: bool,
    exit_ready: bool,
    exit_error: Option<String>,
    new_policy: PolicyDraft,
    policy_drafts: BTreeMap<u64, PolicyDraft>,
    saved_policy: Option<u64>,
    selected_row: Option<u64>,
    focus_source: bool,
    pub switch_to_http: bool,
    focus_consent: bool,
    focus_exit_retry: bool,
}

impl TorrentView {
    pub fn close(&mut self) {
        self.open = false;
        self.focus_source = false;
        self.focus_consent = false;
        self.file_choices = None;
    }

    pub fn is_open(&self) -> bool {
        self.open
    }
    pub fn open(&mut self) {
        self.open = true;
        if self.selected_row.take().is_some() { self.consent = false; }
        self.focus_source = false;
        self.focus_consent = false;
    }

    pub fn open_row(&mut self, id: u64) {
        if self.rows.iter().any(|row| row.id == id) {
            self.open = true;
            self.selected_row = Some(id);
            self.consent = false;
            self.focus_source = false;
            self.focus_consent = true;
        }
    }

    pub fn focus_entry(&mut self) {
        self.focus_consent = !self.focus_source;
    }
    pub fn new(directory: std::path::PathBuf) -> Self {
        Self::with_worker(Worker::spawn(directory))
    }

    pub(super) fn with_worker(worker: Worker) -> Self {
        Self {
            worker,
            open: false,
            source: String::new(),
            folder: String::new(),
            peers: String::new(),
            consent: false,
            busy: false,
            inspecting: false,
            verifying_offline: false,
            files: Vec::new(),
            selected: Vec::new(),
            metadata_current: false,
            saved_draft: None,
            rows: Vec::new(),
            rows_loaded: false,
            completion_notice: None,
            open_folder: None,
            file_choices: None,
            error: None,
            picker: None,
            exiting: false,
            exit_ready: false,
            exit_error: None,
            new_policy: TransferPolicy::default().into(),
            policy_drafts: BTreeMap::new(),
            saved_policy: None,
            selected_row: None,
            focus_source: false,
            switch_to_http: false,
            focus_consent: false,
            focus_exit_retry: false,
        }
    }

    pub fn rows(&self) -> &[Row] { &self.rows }
    pub fn rows_loaded(&self) -> bool { self.rows_loaded }
    pub fn take_completion_notice(&mut self) -> Option<String> { self.completion_notice.take() }
    pub fn take_open_folder(&mut self) -> Option<PathBuf> { self.open_folder.take() }
    pub fn error(&self) -> Option<&str> { self.error.as_deref() }

    fn has_draft(&self) -> bool {
        !self.source.is_empty() || !self.folder.is_empty() || !self.peers.is_empty() || !self.files.is_empty()
            || self.new_policy != PolicyDraft::from(TransferPolicy::default())
    }

    fn draft(&self) -> SavedDraft {
        SavedDraft {
            source: self.source.clone(), folder: self.folder.clone(), peers: self.peers.clone(),
            files: self.files.clone(), selected: self.selected.clone(), policy: self.new_policy.clone(),
        }
    }

    pub fn review_block_reason(&self) -> Option<&'static str> {
        if self.exiting {
            Some("RDM sedang ditutup. Kiriman tidak dapat dipakai.")
        } else if self.busy || self.picker.is_some() {
            Some("Selesaikan proses torrent atau dialog pemilih dahulu; kiriman tetap menunggu.")
        } else if self.worker.commands.is_closed() {
            Some("Worker torrent berhenti. Buka ulang RDM sebelum mengirim lagi.")
        } else if self.saved_draft.is_some() && self.has_draft() {
            Some("Draf sebelumnya masih dilindungi. Buka panel dan pulihkan atau buang draf tersimpan dahulu.")
        } else {
            None
        }
    }

    pub fn use_review(&mut self, inbox: &mut TorrentReviewInbox) -> bool {
        if self.review_block_reason().is_some() { return false; }
        let Some(request) = inbox.take() else { return false; };
        if self.has_draft() { self.saved_draft = Some(self.draft()); }
        self.source = request.source;
        self.folder.clear();
        self.peers.clear();
        self.files.clear();
        self.selected.clear();
        self.metadata_current = false;
        self.new_policy = TransferPolicy::default().into();
        self.consent = false;
        self.error = None;
        self.open();
        self.focus_source = true;
        true
    }

    fn restore_draft(&mut self) {
        if self.busy || self.picker.is_some() || self.exiting { return; }
        let Some(saved) = self.saved_draft.take() else { return; };
        self.saved_draft = self.has_draft().then(|| self.draft());
        self.source = saved.source;
        self.folder = saved.folder;
        self.peers = saved.peers;
        self.files = saved.files;
        self.selected = saved.selected;
        self.new_policy = saved.policy;
        // The worker's pending metainfo belongs to another source. Re-inspection is mandatory.
        self.metadata_current = false;
        self.consent = false;
        self.error = None;
        self.selected_row = None;
        self.focus_source = true;
        self.focus_consent = false;
    }

    fn send(&mut self, command: Command) {
        if self.worker.commands.send(command).is_err() {
            self.error = Some("Worker torrent berhenti. Buka ulang RDM.".into());
            self.busy = false;
            self.inspecting = false;
            self.verifying_offline = false;
        }
    }

    pub fn prepare_exit(&mut self) -> bool {
        if self.exit_ready { return true; }
        if !self.exiting {
            self.exiting = true;
            if self.inspecting || self.verifying_offline { self.worker.cancel_operation(); }
            self.request_exit_save();
        }
        false
    }

    pub fn exit_ready(&self) -> bool { self.exit_ready }
    pub fn is_exiting(&self) -> bool { self.exiting }

    fn request_exit_save(&mut self) {
        self.exit_error = None;
        if self.worker.commands.send(Command::PrepareExit).is_err() {
            self.exit_error = Some("Worker torrent berhenti. Checkpoint terakhir tetap tersimpan; simpan ulang tidak tersedia pada proses ini.".into());
        }
    }

    fn pick(&mut self, ctx: &egui::Context, kind: PickerKind) {
        if self.picker.is_some() { return; }
        let (sender, result) = mpsc::channel();
        let context = ctx.clone();
        match std::thread::Builder::new().name("torrent-picker".into()).spawn(move || {
            let result = std::panic::catch_unwind(|| match kind {
                PickerKind::Source => rfd::FileDialog::new().set_title("Pilih file .torrent")
                    .add_filter("Metadata BitTorrent", &["torrent"]).pick_file(),
                PickerKind::Folder => rfd::FileDialog::new().set_title("Pilih folder tujuan kosong").pick_folder(),
            }).map_err(|_| "Dialog pemilih gagal. Coba lagi atau ketik path langsung.".to_owned());
            let _ = sender.send(result);
            context.request_repaint();
        }) {
            Ok(_) => self.picker = Some(Picker { kind, result }),
            Err(_) => self.error = Some("Dialog pemilih tidak dapat dibuka. Ketik path langsung.".into()),
        }
    }

    fn apply_pick(&mut self, kind: PickerKind, path: Option<PathBuf>) {
        let Some(path) = path else { return; };
        let Some(path) = path.to_str() else {
            self.error = Some("Path bukan UTF-8. Pilih lokasi lain.".into());
            return;
        };
        match kind {
            PickerKind::Source => {
                self.source = path.to_owned();
                self.files.clear();
                self.selected.clear();
                self.metadata_current = false;
                self.consent = false;
            }
            PickerKind::Folder => self.folder = path.to_owned(),
        }
    }

    pub fn poll(&mut self) {
        if let Some(picker) = &self.picker {
            match picker.result.try_recv() {
                Ok(result) => {
                    let kind = picker.kind;
                    self.picker = None;
                    match result {
                        Ok(path) => self.apply_pick(kind, path),
                        Err(error) => self.error = Some(error),
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.picker = None;
                    self.error = Some("Dialog pemilih berhenti. Coba lagi.".into());
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        while let Ok(update) = self.worker.updates.try_recv() {
            match update {
                Update::Metadata(files) => {
                    self.selected = files.iter().map(|file| {
                        self.files.iter().position(|previous| previous.name == file.name && previous.size == file.size)
                            .and_then(|index| self.selected.get(index).copied()).unwrap_or(true)
                    }).collect();
                    self.files = files;
                    self.metadata_current = true;
                }
                Update::Rows(rows) => {
                    if self.rows_loaded {
                        for row in &rows {
                            if matches!(row.status, crate::torrent::Status::Completed | crate::torrent::Status::Seeding)
                                && self.rows.iter().any(|previous| previous.id == row.id
                                    && matches!(previous.status, crate::torrent::Status::Downloading | crate::torrent::Status::Initializing)) {
                                self.completion_notice = Some(format!("Torrent selesai: {}", row.name));
                            }
                        }
                    }
                    self.rows_loaded = true;
                    for row in &rows {
                        self.policy_drafts.entry(row.id).or_insert_with(|| row.policy.into());
                    }
                    self.rows = rows;
                    if self.selected_row.is_some_and(|id| !self.rows.iter().any(|row| row.id == id)) {
                        self.selected_row = None;
                    }
                }
                Update::Error(error) => {
                    self.error = Some(super::redact_urls(&error));
                    self.busy = false;
                    self.inspecting = false;
                    self.verifying_offline = false;
                }
                Update::Added => {
                    self.files.clear();
                    self.selected.clear();
                    self.metadata_current = false;
                }
                Update::Applied => {
                    self.busy = false;
                    self.inspecting = false;
                    self.verifying_offline = false;
                }
                Update::Configured(id, policy) => {
                    self.policy_drafts.insert(id, policy.into());
                    if let Some(row) = self.rows.iter_mut().find(|row| row.id == id) { row.policy = policy; }
                    self.saved_policy = Some(id);
                }
                Update::ExitReady => self.exit_ready = true,
                Update::ExitFailed(error) => {
                    self.exit_error = Some(super::redact_urls(&error));
                    self.focus_exit_retry = true;
                }
            }
        }
    }

    pub fn show(&mut self, ctx: &egui::Context, blocked: bool) {
        if self.exiting && !self.exit_ready {
            crate::theme::focus_group(ctx, 5);
            super::dialogs::show_dialog(ctx, "torrent-exit", "Menyimpan torrent sebelum keluar", 600.0, |ui| {
                if let Some(error) = &self.exit_error {
                    ui.label(format!("Simpan gagal: {error}"));
                    ui.label("RDM tetap terbuka. Periksa ruang disk dan akses folder checkpoint, lalu coba lagi.");
                    let response = crate::theme::button(ui, "torrent-retry-exit", "Coba simpan lagi", true, crate::theme::Action::Primary);
                    if self.focus_exit_retry {
                        response.request_focus();
                        response.scroll_to_me_animation(None, egui::style::ScrollAnimation::none());
                        self.focus_exit_retry = false;
                    }
                    if response.clicked() {
                        self.request_exit_save();
                    }
                } else {
                    ui.label("Menunggu checkpoint torrent. Jangan matikan proses RDM.");
                }
            });
        }
        if !self.open || self.exiting {
            return;
        }
        let mut close_clicked = false;
        crate::theme::focus_group(ctx, 4);
        super::dialogs::show_dialog(ctx, "torrent", "Tambah unduhan", 600.0, |ui| {
                ui.add_enabled_ui(!blocked && self.picker.is_none(), |ui| {
                    if self.selected_row.is_none() {
                        ui.horizontal(|ui| {
                            let response = ui.selectable_label(false, "HTTP/HLS");
                            crate::theme::track(ctx, "add-tab-http", &response);
                            if response.clicked() { self.switch_to_http = true; }
                            let response = ui.selectable_label(true, "Torrent");
                            crate::theme::track(ctx, "add-tab-torrent", &response);
                        });
                        ui.separator();
                    }
                    ui.label(rdlm_torrent::PRIVACY_NOTICE);
                    ui.label("Belum siap distribusi. Tracker dihubungi setelah Mulai / lanjutkan; startup tidak membuka sesi.");
                    let response = crate::theme::checkbox(ui, true, egui::Checkbox::new(&mut self.consent, "Saya setuju pengambilan metadata dan koneksi BitTorrent"));
                    crate::theme::track(ctx, "torrent-consent", &response);
                    if self.focus_consent && response.enabled() {
                        response.request_focus();
                        response.scroll_to_me_animation(None, egui::style::ScrollAnimation::none());
                        self.focus_consent = false;
                    }
                    if self.selected_row.is_some() {
                        if crate::theme::button(ui, "torrent-back-source", "Kembali ke sumber torrent", !self.busy, crate::theme::Action::Normal).clicked() {
                            self.selected_row = None;
                            self.consent = false;
                            self.focus_source = true;
                            self.focus_consent = false;
                        }
                    } else {
                    if self.saved_draft.is_some() {
                        ui.label("Draf sebelumnya dilindungi selama sesi ini. Pulihkan untuk menukar draf, tanpa membuka jaringan.");
                        ui.horizontal_wrapped(|ui| {
                            if crate::theme::button(ui, "torrent-restore-draft", "Pulihkan draf sebelumnya", !self.busy, crate::theme::Action::Normal).clicked() {
                                self.restore_draft();
                            }
                            if crate::theme::button(ui, "torrent-discard-draft", "Buang draf tersimpan", !self.busy, crate::theme::Action::Danger).clicked() {
                                self.saved_draft = None;
                            }
                        });
                    }
                    let label = ui.label("Sumber: path .torrent lokal, URL HTTPS, atau magnet");
                    let response = ui.add_enabled(!self.busy,
                        crate::theme::field(&mut self.source).id_source("torrent-source-input")
                            .char_limit(MAX_SOURCE_BYTES).min_size(egui::vec2(0.0, 44.0))).labelled_by(label.id);
                    crate::theme::track(ctx, "torrent-source", &response);
                    if self.focus_source && response.enabled() {
                        response.request_focus();
                        // A text field reports its inner rect; reveal the frame too.
                        let mut frame = response.clone();
                        frame.rect = frame.rect.expand(12.0);
                        frame.scroll_to_me_animation(None, egui::style::ScrollAnimation::none());
                        self.focus_source = false;
                    }
                    if response.changed() { self.files.clear(); self.selected.clear(); self.metadata_current = false; self.consent = false; }
                    if crate::theme::button(ui, "torrent-pick-source", "Pilih file .torrent", !self.busy, crate::theme::Action::Normal).clicked() {
                        self.pick(ctx, PickerKind::Source);
                    }
                    if crate::theme::button(ui, "torrent-inspect", "Periksa metadata", self.consent && !self.busy, crate::theme::Action::Normal).clicked() {
                        self.busy = true; self.error = None;
                        self.inspecting = true;
                         self.worker.begin_cancellable();
                        self.metadata_current = false;
                        self.send(Command::Inspect(self.source.clone(), self.consent));
                    }
                    if self.busy { ui.label("Memproses torrent. Tunggu hasil atau error."); }
                    if self.busy && self.inspecting
                        && crate::theme::button(ui, "torrent-cancel-inspection", "Batalkan inspeksi", true, crate::theme::Action::Normal).clicked() {
                         self.worker.cancel_operation();
                    }
                    if !self.files.is_empty() {
                        ui.separator();
                        if !self.metadata_current { ui.label("Draf dipulihkan. Setujui dan periksa metadata lagi sebelum menambahkan torrent."); }
                        ui.label("Pilih file. Byte pendukung batas piece disimpan di .rdlm-piece-cache, bukan path file yang tidak dipilih. Jangan hapus cache selama torrent masih akan dilanjutkan.");
                        let mut groups: BTreeMap<String, Vec<usize>> = BTreeMap::new();
                        for (index, file) in self.files.iter().enumerate() {
                            let normalized = file.name.replace('\\', "/");
                            for (offset, _) in normalized.match_indices('/') {
                                groups.entry(normalized[..offset].to_owned()).or_default().push(index);
                            }
                        }
                        for (folder, indices) in groups {
                            let count = indices.iter().filter(|&&index| self.selected[index]).count();
                            let mut all = count == indices.len();
                            let response = crate::theme::checkbox(ui, !self.busy,
                                egui::Checkbox::new(&mut all, format!("Folder {folder} ({count}/{} file)", indices.len()))
                                    .indeterminate(count > 0 && count < indices.len()));
                            crate::theme::track(ctx, ("torrent-folder-group", folder.as_str()), &response);
                            if response.changed() {
                                for index in indices { self.selected[index] = all; }
                            }
                        }
                        // egui 0.29 nested scroll areas consume focus targets belonging to the window.
                        ui.push_id("torrent-files", |ui| {
                            for (index, file) in self.files.iter().enumerate() {
                                let response = crate::theme::checkbox(ui, !self.busy, egui::Checkbox::new(&mut self.selected[index], format!("{} ({})", file.name, super::fmt_bytes(file.size))));
                                crate::theme::track(ctx, ("torrent-file", index), &response);
                            }
                        });
                        let label = ui.label("Folder tujuan absolut, harus sudah tersedia dan kosong");
                        let response = ui.add(crate::theme::field(&mut self.folder).id_source("torrent-folder-input")
                            .min_size(egui::vec2(0.0, 44.0))).labelled_by(label.id);
                        crate::theme::track(ctx, "torrent-folder", &response);
                        if crate::theme::button(ui, "torrent-pick-folder", "Pilih folder tujuan", !self.busy, crate::theme::Action::Normal).clicked() {
                            self.pick(ctx, PickerKind::Folder);
                        }
                        self.new_policy.show(ui, ctx, None, !self.busy, self.consent);
                        if crate::theme::button(ui, "torrent-add", "Tambahkan dalam keadaan paused", self.consent && self.metadata_current && !self.busy && self.selected.iter().any(|value| *value), crate::theme::Action::Primary).clicked() {
                            match self.new_policy.parse() {
                                Ok(policy) => {
                                    self.busy = true; self.error = None;
                                    self.send(Command::Add { folder: self.folder.trim().into(), files: self.selected.iter().enumerate().filter_map(|(index, selected)| selected.then_some(index)).collect(), consent: self.consent, policy });
                                }
                                Err(error) => self.error = Some(error),
                            }
                        }
                    }
                    }
                    if self.selected_row.is_some() && self.busy && !self.verifying_offline {
                        ui.label("Memproses torrent. Tunggu hasil atau error.");
                    }
                    if self.verifying_offline {
                        ui.label("Memverifikasi file dari disk tanpa koneksi BitTorrent.");
                        if crate::theme::button(ui, "torrent-cancel-verification", "Batalkan verifikasi", true, crate::theme::Action::Normal).clicked() {
                            self.worker.cancel_operation();
                        }
                    }
                    if let Some(error) = &self.error { ui.label(format!("Gagal: {error}")); }
                    ui.separator();
                    let label = ui.label("Peer tambahan saat resume (opsional, IP:port, pisahkan koma)");
                    let response = ui.add(crate::theme::field(&mut self.peers)
                        .min_size(egui::vec2(0.0, 44.0))).labelled_by(label.id);
                    crate::theme::track(ctx, "torrent-peers", &response);
                    if self.rows.is_empty() { ui.label("Belum ada torrent. Periksa metadata untuk menambah torrent."); }
                    let mut action = None;
                    for row in self.rows.iter().filter(|row| self.selected_row.is_none_or(|id| row.id == id)) {
                        ui.push_id(("torrent-panel-row", row.id), |ui| { ui.group(|ui| {
                            ui.label(crate::theme::title(&row.name, 18.0));
                            ui.label(row.folder.display().to_string());
                            if row.peers.is_some() {
                                ui.label(format!("Unduh {} | Unggah {}", row.download_speed, row.upload_speed));
                            }
                            if row.uploaded > 0 {
                                ui.label(format!("Total unggah {}", super::fmt_bytes(row.uploaded)));
                            }
                            if let Some(percent) = row.percent() {
                                ui.label(format!("{} | {} / {} ({percent:.1}%)", row.status.label(), super::fmt_bytes(row.progress), super::fmt_bytes(row.total)));
                            } else {
                                let state = if row.state == "Menyiapkan file selesai" { &row.state } else { row.status.label() };
                                ui.label(state);
                                if row.total > 0 { ui.label(format!("File terpilih: {}", super::fmt_bytes(row.total))); }
                                match row.status {
                                    crate::torrent::Status::Saved => { ui.label("Progres belum diverifikasi ulang. Verifikasi ulang offline untuk memeriksa data tanpa koneksi peer."); }
                                    crate::torrent::Status::Initializing if row.state != "Menyiapkan file selesai" => { ui.label("Verifikasi data sedang berlangsung."); }
                                    crate::torrent::Status::Error => { ui.label(super::redact_urls(&row.state)); }
                                    _ => {}
                                }
                            }
                            if row.status == crate::torrent::Status::OfflineIncomplete {
                                ui.label("Data terpilih belum lengkap atau tidak cocok. Setujui koneksi dan pilih Mulai / lanjutkan untuk melengkapi unduhan.");
                            }
                            if row.status == crate::torrent::Status::Seeding { ui.label("Unduhan selesai. Pause dan simpan untuk menghentikan seeding dan melepas file."); }
                            if let Some(peers) = &row.peers {
                                ui.label(format!("Peer sesi: {} aktif | {} menghubungkan | {} dikenali | {} seeder aktif", peers.live, peers.connecting, peers.seen, peers.seeders));
                            } else {
                                ui.label("Peer: tidak aktif; jumlah peer sesi tidak tersedia.");
                            }
                            let draft = self.policy_drafts.entry(row.id).or_insert_with(|| row.policy.into());
                            draft.show(ui, ctx, Some(row.id), row.editable && !self.busy, self.consent);
                            let policy = draft.parse();
                            let dirty = policy.as_ref().map_or(true, |policy| *policy != row.policy);
                            if !row.editable { ui.label("Pause dan simpan dahulu untuk mengubah pengaturan."); }
                            if dirty { ui.label("Simpan pengaturan sebelum Start; perubahan belum diterapkan."); }
                            if !dirty && self.saved_policy == Some(row.id) { ui.label("Pengaturan tersimpan. Start diperlukan untuk membuka sesi."); }
                            ui.horizontal_wrapped(|ui| {
                                if !row.can_pause && crate::theme::button(ui, ("torrent-verify-offline", row.id), "Verifikasi ulang offline", !self.busy, crate::theme::Action::Normal).clicked() {
                                    action = Some(Command::VerifyOffline(row.id));
                                }
                                if !row.completed_files.is_empty()
                                    && crate::theme::button(ui, ("torrent-open-file", row.id), "Buka file", !self.busy, crate::theme::Action::Normal).clicked()
                                {
                                    if let [file] = row.completed_files.as_ref() {
                                        action = Some(Command::OpenFile(row.id, file.clone()));
                                    } else {
                                        self.file_choices = (self.file_choices != Some(row.id)).then_some(row.id);
                                    }
                                }
                                if crate::theme::button(ui, ("torrent-open-folder", row.id), "Buka folder", !self.busy, crate::theme::Action::Normal).clicked() {
                                    self.open_folder = Some(row.folder.clone());
                                }
                                if crate::theme::button(ui, ("torrent-configure", row.id), "Simpan pengaturan torrent", row.editable && !self.busy && dirty && (self.consent || !draft.seed), crate::theme::Action::Normal).clicked() {
                                    match &policy {
                                        Ok(policy) => action = Some(Command::Configure { id: row.id, policy: *policy, consent: self.consent }),
                                        Err(error) => self.error = Some(error.clone()),
                                    }
                                }
                                if crate::theme::button(ui, ("torrent-start", row.id), "Mulai / lanjutkan", self.consent && !self.busy && row.editable && !dirty, crate::theme::Action::Normal).clicked() {
                                    let peers = self.peers.split(',').map(str::trim).filter(|value| !value.is_empty()).map(str::parse).collect::<Result<Vec<_>, _>>();
                                    match peers { Ok(peers) => action = Some(Command::Start(row.id, self.consent, peers)), Err(_) => self.error = Some("Alamat peer tidak valid. Gunakan IP:port.".into()) }
                                }
                                if crate::theme::button(ui, ("torrent-pause", row.id), "Pause dan simpan", !self.busy && row.can_pause, crate::theme::Action::Normal).clicked() { action = Some(Command::Pause(row.id)); }
                            });
                            if self.file_choices == Some(row.id) && row.completed_files.len() > 1 {
                                ui.label("Pilih file untuk dibuka:");
                                for (index, file) in row.completed_files.iter().enumerate() {
                                    let path = file.to_string_lossy();
                                    let label = crate::theme::fit_filename(ui, &path, (ui.available_width() - 32.0).max(44.0), 14.0);
                                    if crate::theme::button(ui, ("torrent-file-choice", row.id, index), &label, !self.busy, crate::theme::Action::Normal)
                                        .on_hover_text(path).clicked()
                                    {
                                        action = Some(Command::OpenFile(row.id, file.clone()));
                                    }
                                }
                            }
                        }); });
                    }
                    if let Some(command) = action {
                        self.busy = true;
                        self.error = None;
                        if matches!(command, Command::VerifyOffline(_)) {
                            self.verifying_offline = true;
                            self.consent = false;
                            self.file_choices = None;
                            self.worker.begin_cancellable();
                        }
                        self.send(command);
                    }
                    if crate::theme::button(ui, "torrent-close", "Tutup panel torrent", true, crate::theme::Action::Normal).clicked() { close_clicked = true; }
                });
            });
        if close_clicked || ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
            self.close();
        }
    }
}
