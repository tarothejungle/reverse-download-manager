//! The GUI renders bridge snapshots; only the background engine changes downloads.

mod dialogs;
mod icons;
mod integration;
mod progress;
#[cfg(test)]
mod tests;
mod torrent_list;
mod views;
mod torrent_view;

use crate::language::tr;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::atomic::Ordering;
use std::time::Duration;

use eframe::egui;
use egui::RichText;

use crate::bridge::{Bridge, Command, Row, Update};
use crate::theme::{self, Action, Palette};
use rdm_core::{DownloadStatus, QueueSnapshot};
use rdm_server::config::IntegrationSettings;

const MAX_PROGRESS_WINDOWS: usize = 10;

fn filters() -> [&'static str; 6] {
    [
        tr("Semua", "All"), tr("Aktif", "Active"), tr("Dijeda", "Paused"),
        tr("Selesai", "Completed"), tr("Gagal", "Failed"), "Torrent",
    ]
}

fn sorts() -> [&'static str; 4] {
    [
        tr("Terbaru", "Newest"), tr("Terlama", "Oldest"),
        tr("Nama A-Z", "Name A–Z"), tr("Ukuran terbesar", "Largest first"),
    ]
}

fn download_urls(text: &str) -> Result<Vec<String>, &'static str> {
    let urls: Vec<String> = text
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    if urls.is_empty() {
        return Err(tr("Masukkan minimal satu URL.", "Enter at least one URL."));
    }
    if urls.len() > 100 {
        return Err(tr("Maksimum 100 URL per kiriman.", "Enter up to 100 URLs at a time."));
    }
    for text in &urls {
        let prefix = text.to_ascii_lowercase();
        if !(prefix.starts_with("https://") || prefix.starts_with("http://"))
            || text.chars().any(|c| c.is_whitespace() || c.is_control())
        {
            return Err(tr("Satu URL HTTP/HTTPS per baris; spasi dalam URL harus di-encode.", "Enter one HTTP or HTTPS URL per line. Encode spaces in URLs."));
        }
        let parsed =
            url::Url::parse(text).map_err(|_| tr("URL tidak valid. Periksa alamat dan portnya.", "Invalid URL. Check the address and port."))?;
        if parsed.host_str().is_none() {
            return Err(tr("URL harus memiliki nama host.", "URLs must include a host name."));
        }
        if !parsed.username().is_empty() || parsed.password().is_some() {
            return Err(tr("Jangan sertakan username atau password dalam URL. Sesi Drive dikirim lewat ekstensi.", "Keep usernames and passwords out of URLs. Use the extension for Drive sessions."));
        }
    }
    Ok(urls)
}

pub struct App {
    torrent: torrent_view::TorrentView,
    #[cfg(windows)]
    tray: Option<crate::tray::Tray>,
    #[cfg(windows)]
    tray_attempted: bool,
    #[cfg(windows)]
    tray_hidden: bool,
    exiting: bool,
    exit_sent: bool,
    bridge: Bridge,
    rows: Vec<Row>,
    rows_loaded: bool,
    progress: BTreeMap<u64, progress::ProgressWindow>,
    selected: BTreeSet<u64>,
    selection_anchor: Option<u64>,
    details_id: Option<u64>,
    row_menu: egui::menu::MenuRootManager,
    notice: Option<String>,
    add_open: bool,
    add_url: String,
    add_name: String,
    add_folder: String,
    add_start_now: bool,
    add_error: Option<String>,
    add_video_tab: bool,
    video_url: String,
    video: VideoProbeState,
    settings_open: bool,
    settings_edit: SettingsEdit,
    reveal_key: bool,
    settings_error: Option<String>,
    confirm_remove: Option<ConfirmRemove>,
    config_dir_str: String,
    search: String,
    filter: usize,
    dark: bool,
    system_theme: bool,
    brand_texture: Option<egui::TextureHandle>,
    browser_page: bool,
    browser: BrowserIntegration,
    sort: usize,
    conflicts: VecDeque<PendingConflict>,
    conflict_epoch: u64,
    replace_confirmed: bool,
    queue: Option<QueueSnapshot>,
    queue_active_edit: u32,
    queue_threads_edit: u32,
    queue_limits_open: bool,
    dialog_last: Option<Dialog>,
    dialog_just_opened: bool,
    return_focus: Option<egui::Id>,
    connections_edit: Option<ConnectionsEdit>,
    /// Content height minus viewport for the download list, from the previous
    /// frame; keyboard End clamps against it.
    max_offset: f32,
    /// Screen time until which the list refreshes at full speed.
    live_until: f64,
}

#[derive(Default)]
struct BrowserIntegration {
    statuses: Option<Vec<crate::browser::Status>>,
    pending: Option<(u64, crate::browser::Operation)>,
    last_request: u64,
    error: Option<String>,
    notice: Option<String>,
    focus_back: bool,
    focus_entry: bool,
}

#[derive(Default)]
struct VideoProbeState {
    selected: Option<String>,
    filename: String,
    next_request: u64,
    pending: Option<u64>,
    result: Option<Result<rdm_core::video_metadata::VideoMetadata, String>>,
}

impl VideoProbeState {
    fn begin(&mut self) -> u64 {
        self.selected = None;
        self.filename.clear();
        self.next_request = self.next_request.wrapping_add(1);
        self.pending = Some(self.next_request);
        self.result = None;
        self.next_request
    }

    fn invalidate(&mut self) {
        self.selected = None;
        self.filename.clear();
        self.pending = None;
        self.result = None;
    }

    fn finish(&mut self, request: u64, result: Result<rdm_core::video_metadata::VideoMetadata, String>) {
        if self.pending == Some(request) {
            self.pending = None;
            if let Ok(metadata) = &result {
                self.filename = rdm_core::video_output::suggested_stem(&redact_urls(&metadata.title));
            }
            self.result = Some(result);
        }
    }
}

#[derive(Clone)]
struct PendingConflict {
    request: rdm_core::NewDownload,
    path: String,
}

struct ConnectionsEdit {
    id: u64,
    saved: Option<u32>,
    use_default: bool,
    threads: u32,
}

impl ConnectionsEdit {
    fn from(row: &Row, default: u32) -> Self {
        Self {
            id: row.id,
            saved: row.threads,
            use_default: row.threads.is_none(),
            threads: row.threads.unwrap_or(default),
        }
    }

    fn value(&self) -> Option<u32> {
        (!self.use_default).then_some(self.threads)
    }

    fn sync(&mut self, row: &Row, default: u32) {
        if self.saved != row.threads {
            let clean = self.value() == self.saved;
            self.saved = row.threads;
            if clean {
                self.use_default = row.threads.is_none();
                self.threads = row.threads.unwrap_or(default);
            }
        }
    }
}

struct ConfirmRemove {
    items: Vec<(u64, String)>,
    delete_file: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Dialog {
    TorrentExit,
    Remove,
    Conflict(u64),
    Add,
    Settings,
    Details(u64),
    Torrent,
}

#[derive(Clone)]
struct SettingsEdit {
    port: u16,
    api_enabled: bool,
    api_auth_enabled: bool,
    api_key: String,
    download_dir: String,
}

impl SettingsEdit {
    fn from(settings: &IntegrationSettings, fallback_dir: &std::path::Path) -> Self {
        Self {
            port: settings.port,
            api_enabled: settings.api_enabled,
            api_auth_enabled: settings.api_auth_enabled,
            api_key: settings.api_key.clone().unwrap_or_default(),
            download_dir: settings
                .download_dir
                .clone()
                .unwrap_or_else(|| fallback_dir.display().to_string()),
        }
    }

    fn into_settings(self, fallback_dir: &std::path::Path) -> IntegrationSettings {
        IntegrationSettings {
            api_enabled: self.api_enabled,
            port: self.port,
            api_auth_enabled: self.api_auth_enabled,
            api_key: {
                let key = self.api_key.trim().to_owned();
                (!key.is_empty()).then_some(key)
            },
            download_dir: {
                let dir = self.download_dir.trim().to_owned();
                (!dir.is_empty() && dir != fallback_dir.display().to_string()).then_some(dir)
            },
        }
    }
}

impl App {
    pub fn new(bridge: Bridge, settings: IntegrationSettings, config_dir_str: String) -> Self {
        let torrent = torrent_view::TorrentView::new(std::path::Path::new(&config_dir_str).join("torrents"));
        Self::with_torrent(bridge, settings, config_dir_str, torrent)
    }

    fn with_torrent(
        bridge: Bridge,
        settings: IntegrationSettings,
        config_dir_str: String,
        torrent: torrent_view::TorrentView,
    ) -> Self {
        let default_folder = bridge.default_folder.display().to_string();
        let config_dir = std::path::Path::new(&config_dir_str);
        Self {
            torrent,
            #[cfg(windows)]
            tray: None,
            #[cfg(windows)]
            tray_attempted: false,
            #[cfg(windows)]
            tray_hidden: false,
            exiting: false,
            exit_sent: false,
            settings_edit: SettingsEdit::from(&settings, &config_dir.join("Downloads")),
            dark: std::fs::read_to_string(config_dir.join("ui-theme.txt"))
                .map(|s| s.trim() == "dark")
                .unwrap_or(false),
            system_theme: std::fs::read_to_string(config_dir.join("ui-theme.txt"))
                .map(|s| !matches!(s.trim(), "dark" | "light"))
                .unwrap_or(true),
            bridge,
            rows: Vec::new(),
            rows_loaded: false,
            progress: BTreeMap::new(),
            selected: BTreeSet::new(),
            selection_anchor: None,
            details_id: None,
            row_menu: Default::default(),
            notice: None,
            add_open: false,
            add_url: String::new(),
            add_name: String::new(),
            add_folder: default_folder,
            add_start_now: true,
            add_error: None,
            add_video_tab: false,
            video_url: String::new(),
            video: VideoProbeState::default(),
            settings_open: false,
            reveal_key: false,
            settings_error: None,
            confirm_remove: None,
            config_dir_str,
            search: String::new(),
            filter: 0,
            brand_texture: None,
            browser_page: false,
            browser: BrowserIntegration::default(),
            sort: 0,
            conflicts: VecDeque::new(),
            conflict_epoch: 0,
            replace_confirmed: false,
            queue: None,
            queue_active_edit: 3,
            queue_threads_edit: 8,
            queue_limits_open: false,
            dialog_last: None,
            dialog_just_opened: false,
            return_focus: None,
            connections_edit: None,
            max_offset: 0.0,
            live_until: 0.0,
        }
    }

    fn integration_display(&self) -> String {
        match self.bridge.integration_port.load(Ordering::SeqCst) {
            port if port >= 0 => format!("API 127.0.0.1:{port}"),
            rdm_server::rpc::INTEGRATION_DISABLED => tr("API nonaktif", "API off").into(),
            _ => tr("Menghubungkan API…", "Connecting to API…").into(),
        }
    }

    fn fallback_dir(&self) -> std::path::PathBuf {
        std::path::PathBuf::from(&self.config_dir_str).join("Downloads")
    }

    fn open_add(&mut self) {
        self.add_open = true;
        self.add_video_tab = false;
        self.video.invalidate();
        self.add_folder = self.bridge.default_folder.display().to_string();
        self.add_error = None;
    }

    fn open_settings(&mut self) {
        let settings =
            rdm_server::config::load_settings(std::path::Path::new(&self.config_dir_str));
        self.settings_edit = SettingsEdit::from(&settings, &self.fallback_dir());
        self.reveal_key = false;
        self.settings_error = None;
        self.settings_open = true;
    }

    fn dialog(&self) -> Option<Dialog> {
        if self.torrent.is_exiting() {
            Some(Dialog::TorrentExit)
        } else if self.confirm_remove.is_some() {
            Some(Dialog::Remove)
        } else if !self.conflicts.is_empty() {
            Some(Dialog::Conflict(self.conflict_epoch))
        } else if self.add_open {
            Some(Dialog::Add)
        } else if self.settings_open {
            Some(Dialog::Settings)
        } else if let Some(id) = self.details_id {
            Some(Dialog::Details(id))
        } else if self.torrent.is_open() {
            Some(Dialog::Torrent)
        } else {
            None
        }
    }

    fn cancel_dialog(&mut self, dialog: Dialog) {
        match dialog {
            Dialog::TorrentExit => {},
            Dialog::Torrent => self.torrent.close(),
            Dialog::Remove => self.confirm_remove = None,
            Dialog::Conflict(_) => self.finish_conflict(None),
            Dialog::Add => {
                self.add_open = false;
                self.video.invalidate();
            },
            Dialog::Settings => {
                self.settings_open = false;
                self.reveal_key = false;
            }
            Dialog::Details(_) => {
                self.details_id = None;
                self.connections_edit = None;
            }
        }
    }

    fn finish_conflict(&mut self, policy: Option<rdm_core::ConflictPolicy>) {
        if let Some(pending) = self.conflicts.pop_front() {
            if let Some(policy) = policy {
                self.bridge
                    .send(Command::AddResolved(pending.request, policy));
            }
            self.conflict_epoch = self.conflict_epoch.wrapping_add(1);
        }
        self.replace_confirmed = false;
    }

    fn drain_updates(&mut self, ctx: &egui::Context) {
        while let Some(update) = self.bridge.poll() {
            match update {
                Update::VideoReview(url) => {
                    #[cfg(windows)]
                    { self.tray_hidden = false; }
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    if self.dialog().is_none() {
                        self.open_add();
                        self.add_video_tab = true;
                        self.video_url = url;
                    } else {
                        self.notice = Some(tr("Tutup dialog aktif, lalu kirim ulang video dari browser.", "Close the current dialog, then send the video again from your browser.").into());
                    }
                }
                Update::Added(id) => {
                    // A batch can hold hundreds of files; Windows refuses new windows
                    // after a few hundred and the app would stop. The list shows the rest.
                    if self.progress.len() < MAX_PROGRESS_WINDOWS {
                        self.progress.entry(id).or_default();
                    }
                }
                Update::Conflict { request, path } => {
                    self.conflicts.push_back(PendingConflict { request, path });
                }
                Update::Rows(rows) => {
                    self.progress.retain(|id, _| {
                        !self.rows.iter().any(|row| row.id == *id)
                            || rows.iter().any(|row| row.id == *id)
                    });
                    self.rows_loaded = true;
                    self.selected.retain(|id| rows.iter().any(|r| r.id == *id));
                    self.selection_anchor = self.selection_anchor.filter(|id| self.selected.contains(id));
                    if self
                        .details_id
                        .is_some_and(|id| !rows.iter().any(|r| r.id == id))
                    {
                        self.details_id = None;
                        self.connections_edit = None;
                    }
                    self.rows = rows;
                }
                Update::Queue(queue) => {
                    if let Some(previous) = &self.queue {
                        if self.queue_active_edit == previous.settings.max_active {
                            self.queue_active_edit = queue.settings.max_active;
                        }
                        if self.queue_threads_edit == previous.settings.default_threads {
                            self.queue_threads_edit = queue.settings.default_threads;
                        }
                    } else {
                        self.queue_active_edit = queue.settings.max_active;
                        self.queue_threads_edit = queue.settings.default_threads;
                    }
                    self.queue = Some(queue);
                }
                Update::FileOpenResult { id, result } => {
                    let error = result.err();
                    if let Some(window) = self.progress.get_mut(&id) {
                        window.file_error = error.clone();
                    }
                    if let Some(error) = error {
                        self.notice = Some(error);
                    }
                }
                Update::Notice(text) => self.notice = Some(text),
                Update::BrowserIntegration { request, result } => {
                    self.finish_browser_operation(request, result)
                }
                Update::VideoProbe { request, result } => self.video.finish(request, result),
            }
        }
    }

    fn frame(&mut self, ctx: &egui::Context) {
        theme::begin_frame(ctx);
        self.drain_updates(ctx);
        self.torrent.poll();
        if let Some(notice) = self.torrent.take_completion_notice() { self.notice = Some(notice); }
        if ctx.input(|input| input.viewport().close_requested()) {
            #[cfg(windows)]
            let exits_process = self.tray.is_none() || self.exiting || self.bridge.closed.load(Ordering::SeqCst);
            #[cfg(not(windows))]
            let exits_process = true;
            if exits_process {
                self.prepare_exit();
            }
        }
        if self.bridge.closed.load(Ordering::SeqCst) {
            self.prepare_exit();
        }
        if self.exiting {
            if self.torrent.exit_ready() {
                if !self.exit_sent {
                    self.bridge.send(Command::ExitApp);
                    self.exit_sent = true;
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                return;
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        if self.system_theme {
            self.dark = ctx.system_theme() == Some(egui::Theme::Dark);
        }
        theme::apply(ctx, self.dark);
        let previous_dialog = self.dialog_last;
        if self.dialog_last.is_none() {
            self.return_focus = ctx.memory(|m| m.focused());
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            if let Some(menu) = self.row_menu.take() {
                theme::focus_and_reveal(ctx, menu.id);
            } else if ctx.memory(|memory| memory.any_popup_open()) {
                let origin = ctx
                    .data(|data| data.get_temp::<egui::Id>(egui::Id::new("rdm-open-combo")))
                    .filter(|id| egui::ComboBox::is_open(ctx, *id));
                ctx.memory_mut(|memory| {
                    memory.close_popup();
                    if let Some(id) = origin {
                        memory.request_focus(id);
                    }
                });
            } else if let Some(dialog) = self.dialog() {
                self.cancel_dialog(dialog);
            } else {
                self.queue_limits_open = false;
                self.torrent.close();
            }
        }
        if self.dialog().is_some() && self.dialog() != previous_dialog {
            self.row_menu.take();
            ctx.memory_mut(|m| {
                m.close_popup();
                if let Some(id) = m.focused() {
                    m.surrender_focus(id);
                }
            });
        }
        theme::focus_group(ctx, 0);
        self.navigation(ctx);
        theme::focus_group(ctx, 3);
        self.notice_ui(ctx);
        theme::focus_group(ctx, 1);
        let blocked = self.dialog().is_some();
        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(Palette::new(self.dark).surface)
                    .inner_margin(12.0),
            )
            .show(ctx, |ui| {
                if blocked {
                    ui.disable();
                }
                if self.browser_page {
                    self.browser_ui(ui);
                } else {
                    self.downloads_ui(ui);
                }
            });
        if self.row_menu.as_ref().is_some_and(|menu| ctx.read_response(menu.id).is_none()) {
            self.row_menu.take();
        }
        let dialog = self.dialog();
        theme::focus_group(ctx, 4);
        if dialog.is_none() {
            self.queue_limits_ui(ctx);
        }
        self.dialog_just_opened = dialog.is_some() && previous_dialog != dialog;
        if self.dialog_just_opened && previous_dialog.is_none() {
            if let Some(id) =
                ctx.data(|data| data.get_temp::<egui::Id>(egui::Id::new("rdm-activated-control")))
            {
                self.return_focus = Some(id);
            }
        }
        if let Some(dialog) = dialog {
            if self.dialog_just_opened {
                ctx.memory_mut(|m| m.close_popup());
            }
            self.modal_backdrop(ctx);
            match dialog {
                Dialog::Remove => self.confirm_window(ctx),
                Dialog::Conflict(_) => self.conflict_window(ctx),
                Dialog::Add => self.add_dialog(ctx),
                Dialog::Settings => self.settings_window(ctx),
                Dialog::Details(id) => self.details_window(ctx, id),
                Dialog::Torrent | Dialog::TorrentExit => {
                    if self.dialog_just_opened { self.torrent.focus_entry(); }
                    self.torrent.show(ctx, false);
                    if let Some(folder) = self.torrent.take_open_folder() {
                        self.bridge.send(Command::OpenFolder(folder));
                    }
                    if self.torrent.switch_to_http {
                        self.torrent.switch_to_http = false;
                        self.torrent.close();
                        self.add_open = true;
                    }
                }
            }
        }
        if self.dialog().is_none() && (previous_dialog.is_some() || dialog.is_some()) {
            if let Some(id) = self.return_focus.take() {
                let exists = ctx.read_response(id).is_some();
                let id = if exists { Some(id) } else {
                    ctx.data(|data| data.get_temp::<egui::Id>(egui::Id::new("rdm-search-id")))
                };
                if let Some(id) = id { theme::focus_and_reveal(ctx, id); }
            }
        }
        self.dialog_last = self.dialog().and(dialog);
        theme::finish_frame(ctx);
        #[cfg(windows)]
        if self.tray_hidden && self.progress.is_empty() && !self.exiting {
            // New items and tray actions wake the root on demand.
            return;
        }
        ctx.request_repaint_after(self.refresh_interval(ctx));
    }

    /// Fast while anything moves and shortly after input, slow when idle. New
    /// downloads and app exit wake the window by themselves.
    fn refresh_interval(&mut self, ctx: &egui::Context) -> Duration {
        use crate::torrent::Status;
        let (now, input) = ctx.input(|input| (input.time, !input.events.is_empty()));
        if input
            || !self.rows_loaded
            || !self.torrent.rows_loaded()
            || self.dialog().is_some()
            || self.browser.pending.is_some()
            || self.rows.iter().any(pausable)
            || self.torrent.rows().iter().any(|row| !matches!(row.status,
                Status::Saved | Status::OfflineIncomplete | Status::Paused | Status::Completed | Status::Error))
        {
            self.live_until = now + 5.0;
        }
        Duration::from_millis(if now < self.live_until { 400 } else { 2000 })
    }

    fn prepare_exit(&mut self) -> bool {
        // Reject ingress synchronously, before the worker begins checkpoint I/O.
        self.bridge.torrent_reviews.close();
        self.exiting = true;
        self.torrent.prepare_exit()
    }
}

impl Drop for App {
    fn drop(&mut self) {
        self.bridge.send(Command::ExitApp);
    }
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        theme::filter_input(ctx, input);
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        #[cfg(windows)]
        self.tray_frame(ctx);
        self.frame(ctx);
        self.progress_windows(ctx);
    }
}

#[cfg(windows)]
impl App {
    fn tray_frame(&mut self, ctx: &egui::Context) {
        if !self.tray_attempted {
            self.tray_attempted = true;
            // Hidden viewports can stop rendering. Wake the native window on
            // external shutdown so RPC exit and uninstall cannot strand it.
            let closed = self.bridge.closed.clone();
            let wake = ctx.clone();
            std::thread::spawn(move || {
                while !closed.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(100));
                }
                crate::tray::wake_window(true);
                wake.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                wake.request_repaint();
            });
            match crate::tray::Tray::new(ctx) {
                Ok(tray) => {
                    self.tray = Some(tray);
                    if std::env::args_os().any(|arg| arg == "--background") {
                        self.tray_hidden = true;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
                    }
                }
                Err(error) => self.notice = Some(tr_format!("Ikon tray tidak tersedia: {error}", "Tray icon unavailable: {error}")),
            }
        }
        let actions = self
            .tray
            .as_ref()
            .map(|tray| tray.actions())
            .unwrap_or_default();
        for action in actions {
            self.tray_hidden = false;
            self.tray_action(ctx, action);
        }
        if ctx.input(|input| input.viewport().close_requested())
            && self.tray.is_some()
            && !self.exiting
            && !self.bridge.closed.load(Ordering::SeqCst)
        {
            self.tray_hidden = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        }
    }

    fn tray_action(&mut self, ctx: &egui::Context, action: crate::tray::Action) {
        match action {
            crate::tray::Action::Open => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
            crate::tray::Action::Pause => self.bridge.send(Command::PauseQueue),
            crate::tray::Action::Resume => self.bridge.send(Command::StartQueue),
            crate::tray::Action::Exit => {
                self.prepare_exit();
            }
        }
    }
}

fn status_matches(row: &Row, filter: usize) -> bool {
    match filter {
        1 => pausable(row),
        2 => row.status == DownloadStatus::Paused,
        3 => row.status == DownloadStatus::Completed,
        4 => row.status == DownloadStatus::Error,
        5 => false,
        _ => true,
    }
}

fn matches_filter(row: &Row, filter: usize, query: &str) -> bool {
    let query = query.to_lowercase();
    status_matches(row, filter)
        && (row.name.to_lowercase().contains(&query) || row.url.to_lowercase().contains(&query))
}

fn startable(row: &Row) -> bool {
    matches!(row.status, DownloadStatus::Paused | DownloadStatus::Error)
}

fn pausable(row: &Row) -> bool {
    matches!(
        row.status,
        DownloadStatus::Downloading | DownloadStatus::Queued
    )
}

/// Host shown under a file name; the full address stays in the detail view.
fn source_host(url: &str) -> String {
    url::Url::parse(url)
        .ok()
        .and_then(|url| url.host_str().map(str::to_owned))
        .unwrap_or_else(|| tr("sumber tidak dikenal", "unknown source").into())
}

fn fmt_finished<Tz: chrono::TimeZone>(
    at: chrono::DateTime<Tz>,
    now: chrono::DateTime<Tz>,
) -> String {
    use chrono::{Datelike, Timelike};
    let months = [
        "Jan", "Feb", "Mar", "Apr", tr("Mei", "May"), "Jun", "Jul", tr("Agu", "Aug"), "Sep", tr("Okt", "Oct"), "Nov", tr("Des", "Dec"),
    ];
    let clock = tr_format!("{:02}.{:02}", "{:02}:{:02}", at.hour(), at.minute());
    let (day, today) = (at.date_naive(), now.date_naive());
    if day == today {
        tr_format!("Hari ini {clock}", "Today {clock}")
    } else if Some(day) == today.pred_opt() {
        tr_format!("Kemarin {clock}", "Yesterday {clock}")
    } else {
        format!("{} {} {}, {clock}", day.day(), months[day.month0() as usize], day.year())
    }
}

fn redact_urls(text: &str) -> String {
    let mut result = String::new();
    let mut rest = text;
    while let Some(index) = rest
        .to_ascii_lowercase()
        .find("http://")
        .into_iter()
        .chain(rest.to_ascii_lowercase().find("https://"))
        .min()
    {
        result.push_str(&rest[..index]);
        rest = &rest[index..];
        let end = rest
            .find(|c: char| c.is_whitespace() || matches!(c, ')' | ']' | '\'' | '"'))
            .unwrap_or(rest.len());
        result.push_str(tr("[URL disembunyikan]", "[URL hidden]"));
        rest = &rest[end..];
    }
    result.push_str(rest);
    result
}

fn fmt_bytes(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["B", "KiB", "MiB", "GiB", "TiB", "PiB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{value:.0} {}", UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

fn fmt_eta(eta: Option<Duration>) -> String {
    match eta {
        None => tr("belum diketahui", "unknown").into(),
        Some(d) => {
            let seconds = d.as_secs();
            let hours = seconds / 3600;
            let minutes = (seconds % 3600) / 60;
            let seconds = seconds % 60;
            if hours > 0 {
                tr_format!("{hours}j {minutes:02}m", "{hours}h {minutes:02}m")
            } else if minutes > 0 {
                format!("{minutes}m {seconds:02}s")
            } else {
                format!("{seconds}s")
            }
        }
    }
}
