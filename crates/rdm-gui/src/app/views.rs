use super::*;

/// C-4: egui's ProgressBar draws a small nub at 0%, which reads like a slider
/// thumb. Draw a full-width track with an accent fill instead so an empty bar
/// still reads as a bar.
pub(super) fn progress_bar(
    ui: &mut egui::Ui,
    width: f32,
    fraction: f32,
    track: egui::Color32,
    fill: egui::Color32,
) {
    let height = 5.0;
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(width.max(height), height), egui::Sense::hover());
    let rounding = egui::Rounding::same(height * 0.5);
    ui.painter().rect_filled(rect, rounding, track);
    let fill_width = progress_fill_width(rect.width(), fraction, height);
    if fill_width > 0.0 {
        ui.painter().rect_filled(
            egui::Rect::from_min_size(rect.min, egui::vec2(fill_width, rect.height())),
            rounding,
            fill,
        );
    }
}

/// Fill width for [`progress_bar`]: no progress keeps the track empty, other
/// fractions are proportional, and any visible progress at least shows a
/// pill-sized start instead of vanishing.
pub(super) fn progress_fill_width(width: f32, fraction: f32, height: f32) -> f32 {
    if fraction <= 0.0 {
        0.0
    } else {
        (width * fraction.clamp(0.0, 1.0)).max(height)
    }
}

/// Sidebar width on wide windows; narrow windows use a top bar instead.
const SIDEBAR: f32 = 204.0;
const NARROW: f32 = 720.0;

/// Fixed cell geometry shared by the heading, HTTP rows and torrent rows, so
/// the columns line up whatever a row contains.
struct Cells {
    row: egui::Rect,
    check: egui::Rect,
    icon: Option<egui::Rect>,
    name: egui::Rect,
    status: egui::Rect,
    speed: Option<egui::Rect>,
    actions: egui::Rect,
}

impl Cells {
    fn new(row: egui::Rect) -> Self {
        let actions_width = 106.0;
        let cell = |left: f32, right: f32| {
            egui::Rect::from_min_max(egui::pos2(left, row.top()), egui::pos2(right, row.bottom()))
        };
        let check = cell(row.left() + 4.0, row.left() + 38.0);
        let right = row.right() - 8.0;
        let actions = cell(right - actions_width, right);
        if row.width() < 460.0 {
            // Phone-sized windows stack the status under the name.
            let middle = row.top() + 50.0;
            let bottom = |rect: egui::Rect| egui::Rect::from_min_max(rect.min, egui::pos2(rect.right(), middle));
            return Self {
                row,
                check: bottom(check),
                icon: None,
                name: bottom(cell(check.right() + 6.0, actions.left() - 8.0)),
                status: egui::Rect::from_min_max(
                    egui::pos2(check.right() + 6.0, middle),
                    egui::pos2(right, row.bottom() - 6.0),
                ),
                speed: None,
                actions: bottom(actions),
            };
        }
        let wide = row.width() >= 700.0;
        let speed_width = if wide { (row.width() * 0.15).max(112.0) } else { 0.0 };
        let status_width = if wide { row.width() * 0.22 } else { 138.0 };
        let speed_left = actions.left() - 12.0 - speed_width;
        let status_left = speed_left - if wide { 16.0 } else { 0.0 } - status_width;
        let icon_left = check.right() + 6.0;
        let name_left = icon_left + if wide { 46.0 } else { 0.0 };
        Self {
            row,
            check,
            icon: wide.then(|| {
                egui::Rect::from_center_size(
                    egui::pos2(icon_left + 18.0, row.center().y),
                    egui::vec2(36.0, 36.0),
                )
            }),
            name: cell(name_left, status_left - 14.0),
            status: cell(status_left, status_left + status_width),
            speed: wide.then(|| cell(speed_left, speed_left + speed_width)),
            actions,
        }
    }
}

fn stacked(width: f32) -> bool {
    width < 460.0
}

/// Child ui inside a fixed rect; unlike `allocate_new_ui` it leaves the
/// parent's cursor alone.
fn cell<R>(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    layout: egui::Layout,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(layout));
    child.spacing_mut().interact_size.y = 0.0;
    child.spacing_mut().item_spacing = egui::vec2(6.0, 0.0);
    add(&mut child)
}

/// Row content whose ids follow the download, not its place in the list, so
/// keyboard focus never slides onto another file when the list changes.
fn keyed(ui: &mut egui::Ui, id: egui::Id, add: impl FnOnce(&mut egui::Ui)) {
    let mut child = egui::Ui::new(
        ui.ctx().clone(),
        ui.layer_id(),
        id,
        egui::UiBuilder::new()
            .max_rect(ui.available_rect_before_wrap())
            .style(ui.style().clone()),
    );
    child.set_clip_rect(ui.clip_rect());
    if !ui.is_enabled() {
        child.disable();
    }
    add(&mut child);
    ui.allocate_rect(child.min_rect(), egui::Sense::hover());
}

/// Lines of text centered vertically as one block in `rect`.
fn lines(ui: &mut egui::Ui, rect: egui::Rect, texts: Vec<RichText>) -> Vec<egui::Response> {
    let line = 19.0;
    let mut top = rect.center().y - texts.len() as f32 * line / 2.0;
    texts
        .into_iter()
        .map(|text| {
            let area = egui::Rect::from_min_size(
                egui::pos2(rect.left(), top),
                egui::vec2(rect.width(), line),
            );
            top += line;
            cell(ui, area, egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.add(egui::Label::new(text).selectable(false).truncate())
            })
        })
        .collect()
}

/// What the status column shows; both transfer kinds map onto it.
struct Status<'a> {
    icon: &'a egui::TextureHandle,
    label: &'a str,
    color: egui::Color32,
    icon_color: egui::Color32,
    /// Fraction from 0 to 1; `None` hides the percentage.
    fraction: Option<f32>,
    bar: Option<egui::Color32>,
    note: Option<String>,
    /// Right edge for the note; a failure reason borrows the empty speed cell.
    note_right: f32,
}

fn status_cell(ui: &mut egui::Ui, rect: egui::Rect, status: Status, compact: bool) -> egui::Response {
    let p = Palette::of(ui);
    let bar_height = if status.bar.is_some() { 10.0 } else { 0.0 };
    let note_height = if status.note.is_some() { 19.0 } else { 0.0 };
    let top = rect.center().y - (20.0 + bar_height + note_height) / 2.0;
    let line = egui::Rect::from_min_size(egui::pos2(rect.left(), top), egui::vec2(rect.width(), 20.0));
    if let Some(fraction) = status.fraction {
        cell(ui, line, egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add(egui::Label::new(RichText::new(format!("{:.0}%", fraction * 100.0)).size(14.0)).selectable(false));
        });
    }
    let mut left = line.left();
    if !compact {
        theme::paint_icon(ui, status.icon, egui::pos2(left + 7.0, line.center().y), 14.0, status.icon_color);
        left += 20.0;
    }
    let reserved = if status.fraction.is_some() { 42.0 } else { 0.0 };
    let label = egui::Rect::from_min_max(egui::pos2(left, line.top()), egui::pos2(line.right() - reserved, line.bottom()));
    let response = cell(ui, label, egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.add(egui::Label::new(RichText::new(status.label).size(14.0).color(status.color)).selectable(false).truncate())
    });
    if let Some(fill) = status.bar {
        let bar = egui::Rect::from_min_size(egui::pos2(rect.left(), line.bottom() + 4.0), egui::vec2(rect.width(), 5.0));
        cell(ui, bar, egui::Layout::top_down(egui::Align::Min), |ui| {
            progress_bar(ui, rect.width(), status.fraction.unwrap_or(0.0), p.inset, fill);
        });
    }
    if let Some(note) = status.note {
        let area = egui::Rect::from_min_size(
            egui::pos2(rect.left(), line.bottom() + bar_height),
            egui::vec2(status.note_right - rect.left(), note_height),
        );
        cell(ui, area, egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.add(egui::Label::new(RichText::new(&note).size(13.0).color(p.muted)).selectable(false).truncate())
                .on_hover_text(&note);
        });
    }
    response
}

/// Centered loading, empty and no-match states.
fn placeholder(ui: &mut egui::Ui, title: &str, text: &str) {
    ui.add_space(72.0);
    ui.vertical_centered(|ui| {
        ui.spacing_mut().interact_size.y = 0.0;
        ui.label(theme::title(title, 20.0));
        ui.set_max_width(ui.available_width().min(420.0));
        theme::hint(ui, text);
    });
    ui.add_space(6.0);
}

fn centered_button(
    ui: &mut egui::Ui,
    key: &str,
    icon: Option<&egui::TextureHandle>,
    text: &str,
    action: Action,
) -> bool {
    ui.vertical_centered(|ui| {
        match icon {
            Some(icon) => theme::icon_text_button(ui, key, icon, text, true, action),
            None => theme::button(ui, key, text, true, action),
        }
        .clicked()
    })
    .inner
}

impl App {
    pub(super) fn navigation(&mut self, ctx: &egui::Context) {
        let p = Palette::new(self.dark);
        let blocked = self.dialog().is_some();
        let frame = egui::Frame::none().fill(p.canvas);
        if ctx.screen_rect().width() > NARROW {
            egui::SidePanel::left("app-sidebar")
                .exact_width(SIDEBAR)
                .resizable(false)
                .frame(frame.inner_margin(12.0))
                .show(ctx, |ui| {
                    if blocked {
                        ui.disable();
                    }
                    self.sidebar_ui(ui);
                });
        } else {
            egui::TopBottomPanel::top("app-topbar")
                .frame(frame.inner_margin(egui::Margin::symmetric(12.0, 8.0)))
                .show(ctx, |ui| {
                    if blocked {
                        ui.disable();
                    }
                    self.topbar_ui(ui);
                });
        }
    }

    fn sidebar_ui(&mut self, ui: &mut egui::Ui) {
        // Everything has a fixed height, so the lower block can sit on the
        // bottom edge and still scroll on short windows.
        const LOWER: f32 = 12.0 + 28.0 + 20.0 + 8.0 + theme::CONTROL + 12.0 + 3.0 * 38.0;
        let bottom = ui.max_rect().bottom();
        egui::ScrollArea::vertical()
            .id_salt("sidebar")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let width = ui.available_width();
                ui.spacing_mut().item_spacing.y = 2.0;
                let (brand, _) = ui.allocate_exact_size(egui::vec2(width, 46.0), egui::Sense::hover());
                self.brand(ui, brand.translate(egui::vec2(8.0, 0.0)));
                self.categories(ui, Some(width));
                let spare = bottom - ui.cursor().top() - LOWER;
                ui.add_space(spare.max(12.0));
                self.queue_panel(ui, width);
                self.page_items(ui, width);
            });
    }

    fn topbar_ui(&mut self, ui: &mut egui::Ui) {
        let (row, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 36.0), egui::Sense::hover());
        self.brand(ui, row);
        let icons = icons::Icons::of(ui.ctx());
        cell(ui, row, egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let (icon, label) = self.theme_look(&icons);
            if theme::icon_button(ui, "theme", icon, label, true, Action::Normal).clicked() {
                self.cycle_theme();
            }
            if theme::icon_button(ui, "settings", &icons.settings, tr("Pengaturan", "Settings"), true, Action::Normal).clicked() {
                self.open_settings();
            }
            let browser = theme::icon_button(ui, "browser", &icons.browser, "Browser", true, Action::Normal);
            self.browser_entry(browser);
            if let Some((key, label, enabled, command)) = self.queue_action() {
                let icon = if key == "queue-pause" { &icons.pause } else { &icons.play };
                if theme::icon_button(ui, key, icon, label, enabled, Action::Normal).clicked() {
                    self.bridge.send(command);
                }
            }
        });
        ui.style_mut().always_scroll_the_only_direction = true;
        egui::ScrollArea::horizontal()
            .id_salt("categories")
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    self.categories(ui, None);
                });
                // Room for the scrollbar below the entries.
                ui.add_space(6.0);
            });
    }

    fn brand(&mut self, ui: &mut egui::Ui, row: egui::Rect) {
        let texture = self.brand_texture.get_or_insert_with(|| {
            ui.ctx().load_texture(
                "rdm-jalur-balik",
                egui::ColorImage::from_rgba_unmultiplied(
                    [64, 64],
                    include_bytes!("../../../../branding/rdm-icon-64.rgba"),
                ),
                egui::TextureOptions::LINEAR,
            )
        });
        let center = egui::pos2(row.left() + 15.0, row.top() + 17.0);
        theme::paint_icon(ui, texture, center, 30.0, egui::Color32::WHITE);
        let text = egui::Rect::from_min_size(egui::pos2(row.left() + 40.0, row.top()), egui::vec2(60.0, 34.0));
        cell(ui, text, egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.add(egui::Label::new(theme::title("RDM", 18.0)).selectable(false))
                .on_hover_text(format!("Reverse Download Manager {}", env!("CARGO_PKG_VERSION")));
        });
    }

    fn categories(&mut self, ui: &mut egui::Ui, width: Option<f32>) {
        let icons = icons::Icons::of(ui.ctx());
        for (index, label) in filters().into_iter().enumerate() {
            let icon = [&icons.all, &icons.down, &icons.pause, &icons.check, &icons.warn, &icons.torrent][index];
            let current = !self.browser_page && self.filter == index;
            let count = self.filter_count(index);
            if theme::nav_item(ui, ("filter", index), icon, label, count, Some(current), width).clicked() {
                self.filter = index;
                self.browser_page = false;
            }
        }
    }

    fn page_items(&mut self, ui: &mut egui::Ui, width: f32) {
        let icons = icons::Icons::of(ui.ctx());
        let browser = theme::nav_item(
            ui, "browser", &icons.browser, "Browser", None, Some(self.browser_page), Some(width),
        );
        self.browser_entry(browser);
        if theme::nav_item(ui, "settings", &icons.settings, tr("Pengaturan", "Settings"), None, None, Some(width)).clicked() {
            self.open_settings();
        }
        let (icon, label) = self.theme_look(&icons);
        if theme::nav_item(ui, "theme", icon, label, None, None, Some(width)).clicked() {
            self.cycle_theme();
        }
    }

    fn browser_entry(&mut self, response: egui::Response) {
        if self.browser.focus_entry && response.enabled() {
            response.request_focus();
            response.scroll_to_me_animation(None, egui::style::ScrollAnimation::none());
            self.browser.focus_entry = false;
        }
        if response.clicked() {
            self.open_browser_page();
        }
    }

    fn theme_look<'a>(&self, icons: &'a icons::Icons) -> (&'a egui::TextureHandle, &'static str) {
        (
            if self.dark { &icons.moon } else { &icons.sun },
            if self.system_theme {
                tr("Tema: sistem", "Theme: system")
            } else if self.dark {
                tr("Tema: gelap", "Theme: dark")
            } else {
                tr("Tema: terang", "Theme: light")
            },
        )
    }

    fn cycle_theme(&mut self) {
        let choice = if self.system_theme {
            self.system_theme = false;
            self.dark = false;
            "light"
        } else if !self.dark {
            self.dark = true;
            "dark"
        } else {
            self.system_theme = true;
            "system"
        };
        if let Err(error) = std::fs::write(
            std::path::Path::new(&self.config_dir_str).join("ui-theme.txt"),
            choice,
        ) {
            self.notice = Some(tr_format!("Tema belum tersimpan: {error}", "Could not save theme: {error}"));
        }
    }

    /// Key, label, enabled state and command of the single queue button.
    fn queue_action(&self) -> Option<(&'static str, &'static str, bool, Command)> {
        let queue = self.queue.as_ref()?;
        let enabled = !queue.shutting_down;
        Some(if queue.running && queue.last_error.is_none() {
            ("queue-pause", tr("Jeda antrean", "Pause queue"), enabled, Command::PauseQueue)
        } else if queue.settings.order.is_empty() {
            ("queue-start", tr("Mulai antrean", "Start queue"), enabled, Command::StartQueue)
        } else {
            ("queue-start", tr("Lanjutkan antrean", "Resume queue"), enabled, Command::StartQueue)
        })
    }

    fn queue_state_text(&self) -> String {
        let Some(queue) = &self.queue else {
            return tr("Memuat antrean…", "Loading queue…").into();
        };
        let waiting = queue.settings.order.iter().filter(|id| !queue.active.contains(id)).count();
        if queue.shutting_down {
            tr("Antrean sedang ditutup", "Closing queue").into()
        } else if queue.running || !queue.active.is_empty() {
            tr_format!("{} aktif, {waiting} menunggu", "{} active, {waiting} waiting", queue.active.len())
        } else if waiting > 0 {
            tr_format!("Dijeda, {waiting} menunggu", "Paused, {waiting} waiting")
        } else {
            tr("Antrean kosong", "Queue empty").into()
        }
    }

    fn total_speed(&self) -> f64 {
        self.rows
            .iter()
            .filter(|row| row.status == DownloadStatus::Downloading)
            .map(|row| row.speed_bps.max(0.0))
            .chain(self.torrent.rows().iter().map(|row| row.download_bps.max(0.0)))
            .sum()
    }

    fn queue_panel(&mut self, ui: &mut egui::Ui, width: f32) {
        let p = Palette::of(ui);
        let (rule, _) = ui.allocate_exact_size(egui::vec2(width, 10.0), egui::Sense::hover());
        ui.painter().hline(rule.x_range(), rule.top(), egui::Stroke::new(1.0_f32, p.rule));
        for (key, height, text) in [
            ("total-speed", 28.0, theme::title(format!("{}/s", fmt_bytes(self.total_speed() as u64)), 22.0)),
            ("queue-state", 20.0, RichText::new(self.queue_state_text()).size(13.0).color(p.muted)),
        ] {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
            let response = cell(
                ui,
                rect.shrink2(egui::vec2(10.0, 0.0)),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| ui.add(egui::Label::new(text).selectable(false).truncate()),
            );
            theme::track(ui.ctx(), key, &response);
        }
        ui.add_space(4.0);
        let (rect, _) = ui.allocate_exact_size(egui::vec2(width, theme::CONTROL), egui::Sense::hover());
        if let Some((key, label, enabled, command)) = self.queue_action() {
            let icons = icons::Icons::of(ui.ctx());
            let icon = if key == "queue-pause" { &icons.pause } else { &icons.play };
            let clicked = cell(
                ui,
                rect.shrink2(egui::vec2(8.0, 0.0)),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| theme::icon_text_button(ui, key, icon, label, enabled, Action::Normal).clicked(),
            );
            if clicked {
                self.bridge.send(command);
            }
        }
        ui.add_space(8.0);
    }

    /// Short feedback above the lower edge, gone after five seconds.
    pub(super) fn notice_ui(&mut self, ctx: &egui::Context) {
        let notice_key = egui::Id::new("notice-expiry");
        let now = ctx.input(|input| input.time);
        if let Some(text) = self.notice.clone() {
            let previous = ctx.data(|data| data.get_temp::<(String, f64)>(notice_key));
            let since = previous
                .filter(|(old, _)| old == &text)
                .map(|(_, since)| since)
                .unwrap_or(now);
            if now - since >= 5.0 {
                self.notice = None;
                ctx.data_mut(|data| data.remove::<(String, f64)>(notice_key));
            } else {
                ctx.data_mut(|data| data.insert_temp(notice_key, (text, since)));
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(
                    (5.0 - (now - since)).max(0.01),
                ));
            }
        } else {
            ctx.data_mut(|data| data.remove::<(String, f64)>(notice_key));
        }
        let Some(text) = self.notice.clone() else {
            return;
        };
        let p = Palette::new(self.dark);
        let blocked = self.dialog().is_some();
        egui::TopBottomPanel::bottom("app-notice")
            .show_separator_line(false)
            .frame(egui::Frame::none().fill(p.surface).inner_margin(egui::Margin::symmetric(16.0, 10.0)))
            .show(ctx, |ui| {
                if blocked {
                    ui.disable();
                }
                egui::Frame::none().fill(p.tint).rounding(10.0).inner_margin(egui::Margin::symmetric(14.0, 6.0)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let text = redact_urls(&text);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let icons = icons::Icons::of(ui.ctx());
                        if theme::icon_button(ui, "dismiss-notice", &icons.close, tr("Tutup catatan", "Dismiss message"), true, Action::Normal).clicked() {
                            self.notice = None;
                        }
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.add(egui::Label::new(&text).truncate()).on_hover_text(&text);
                        });
                    });
                });
            });
    }

    pub(super) fn downloads_ui(&mut self, ui: &mut egui::Ui) {
        let blocked = self.dialog().is_some();
        self.toolbar_ui(ui);
        ui.add_space(4.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        self.queue_error_ui(ui);
        self.table_heading(ui);
        let scroll_id = ui.make_persistent_id(egui::Id::new("download-workspace"));
        if !blocked {
            self.keyboard_scroll(ui, scroll_id);
        }
        let out = egui::ScrollArea::vertical()
            .id_salt("download-workspace")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                theme::focus_group(ui.ctx(), 2);
                self.list_ui(ui);
            });
        self.max_offset = (out.content_size.y - out.inner_rect.height()).max(0.0);
    }

    fn list_ui(&mut self, ui: &mut egui::Ui) {
        self.torrent_review_ui(ui);
        let rows = self.filtered_rows();
        let torrents = self.filtered_torrents();
        for (index, row) in rows.iter().enumerate() {
            keyed(ui, egui::Id::new(("download-row", row.id)), |ui| self.row_ui(ui, &rows, index));
        }
        for row in &torrents {
            keyed(ui, egui::Id::new(("torrent-row", row.id)), |ui| self.torrent_list_row(ui, row));
        }
        self.torrent_messages_ui(ui);
        if !rows.is_empty() || !torrents.is_empty() {
            return;
        }
        if !self.rows_loaded {
            placeholder(ui, tr("Memuat daftar unduhan…", "Loading downloads…"), tr("Membaca unduhan dan antrean yang tersimpan di perangkat ini.", "Reading downloads and the queue saved on this device."));
        } else if !self.rows.is_empty() || !self.torrent.rows().is_empty() {
            placeholder(ui, tr("Tidak ada yang cocok", "No matches"), tr("Ubah kata pencarian atau lihat semua unduhan. File yang sudah dicentang tetap terpilih.", "Try a different search or show all downloads. Checked files will stay selected."));
            if centered_button(ui, "reset-filter", None, tr("Tampilkan semua", "Show all"), Action::Normal) {
                self.search.clear();
                self.filter = 0;
            }
        } else {
            let icons = icons::Icons::of(ui.ctx());
            placeholder(ui, tr("Belum ada unduhan", "No downloads yet"), tr("Tempel tautan file, video, atau magnet untuk mulai.", "Paste a file, video or magnet link to get started."));
            if centered_button(ui, "empty-add", Some(&icons.plus), tr("Tambah unduhan", "Add download"), Action::Primary) {
                self.open_add();
            }
        }
    }

    fn filtered_rows(&self) -> Vec<Row> {
        let mut rows: Vec<Row> = self
            .rows
            .iter()
            .filter(|row| matches_filter(row, self.filter, &self.search))
            .cloned()
            .collect();
        match self.sort {
            0 => rows.sort_by_key(|row| std::cmp::Reverse(row.id)),
            1 => rows.sort_by_key(|row| row.id),
            2 => rows.sort_by_cached_key(|row| row.name.to_lowercase()),
            _ => rows.sort_by_key(|row| std::cmp::Reverse(row.total.unwrap_or(0))),
        }
        rows
    }

    /// R-32: egui 0.29 ScrollArea has no keyboard handling of its own, so the
    /// list keys rewrite the scroll state before the area is laid out. The
    /// offset is clamped against the previous frame's content height, which
    /// keeps the rendered frame exact instead of overshooting past the
    /// bottom. Home/End retain their cursor role while search holds focus.
    fn keyboard_scroll(&mut self, ui: &mut egui::Ui, scroll_id: egui::Id) {
        let (page_down, page_up, home, end) = ui.input(|input| {
            (
                input.key_pressed(egui::Key::PageDown),
                input.key_pressed(egui::Key::PageUp),
                input.key_pressed(egui::Key::Home),
                input.key_pressed(egui::Key::End),
            )
        });
        if !(page_down || page_up || home || end) {
            return;
        }
        let mut state = egui::scroll_area::State::load(ui.ctx(), scroll_id).unwrap_or_default();
        let mut offset = state.offset.y;
        // The parent ui's available height equals the scroll viewport.
        let page = ui.available_height().max(1.0) * 0.9;
        if page_down {
            offset += page;
        }
        if page_up {
            offset -= page;
        }
        if home || end {
            // Only the search field consumes Home/End for its text cursor;
            // buttons and empty space leave the keys free for scrolling.
            // toolbar_ui stores the field id, stable across frames.
            let search_id = ui
                .ctx()
                .data(|data| data.get_temp::<egui::Id>(egui::Id::new("rdm-search-id")));
            let in_search = ui
                .ctx()
                .memory(|memory| match (memory.focused(), search_id) {
                    (Some(focused), Some(id)) => focused == id,
                    _ => false,
                });
            if home && !in_search {
                offset = 0.0;
            }
            if end && !in_search {
                offset = self.max_offset;
            }
        }
        state.offset.y = offset.clamp(0.0, self.max_offset.max(0.0));
        state.store(ui.ctx(), scroll_id);
    }

    fn queue_error_ui(&mut self, ui: &mut egui::Ui) {
        let Some(error) = self.queue.as_ref().and_then(|queue| queue.last_error.clone()) else {
            return;
        };
        let p = Palette::of(ui);
        egui::Frame::none().fill(p.tint).rounding(8.0).inner_margin(12.0).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(theme::title(tr("Antrean terhenti: penyimpanan gagal", "Queue stopped: could not save changes"), 14.0).color(p.danger));
            ui.add(egui::Label::new(redact_urls(&error)).wrap());
            theme::hint(ui, tr("Perbaiki penyimpanan, lalu klik Lanjutkan antrean. Item gagal tidak diulang otomatis; gunakan Coba ulang.", "Check storage, then select Resume queue. Select Retry for each failed download."));
        });
        ui.add_space(8.0);
    }

    pub(super) fn queue_limits_ui(&mut self, ctx: &egui::Context) {
        let Some(queue) = self.queue.clone() else {
            return;
        };
        if self.queue_limits_open {
            egui::Window::new(tr("Batas antrean", "Queue limits")).id(egui::Id::new("queue-limits-window"))
                    .collapsible(false).resizable(false).default_width(320.0).constrain(true).show(ctx, |ui| {
                ui.set_max_width((ui.ctx().screen_rect().width() - 48.0).clamp(180.0, 420.0));
                ui.add_space(12.0);
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    let label = ui.label(tr("Batas unduhan aktif", "Maximum active downloads"));
                    let response = ui.add(egui::DragValue::new(&mut self.queue_active_edit).range(1..=32)).labelled_by(label.id);
                    theme::track(ui.ctx(), "queue-active-input", &response);
                    let label = ui.label(tr("Koneksi bawaan per unduhan", "Default connections per download"));
                    let response = ui.add(egui::DragValue::new(&mut self.queue_threads_edit).range(1..=32)).labelled_by(label.id);
                    theme::track(ui.ctx(), "queue-threads-input", &response);
                    let dirty = self.queue_active_edit != queue.settings.max_active || self.queue_threads_edit != queue.settings.default_threads;
                    if theme::button(ui, "queue-apply", tr("Terapkan batas", "Apply limits"), dirty && !queue.shutting_down, Action::Normal).clicked() {
                        self.bridge.send(Command::ConfigureQueue(self.queue_active_edit, self.queue_threads_edit));
                    }
                });
                theme::hint(ui, tr_format!("Tersimpan: {} unduhan aktif, {} koneksi per unduhan.", "Saved: {} active downloads, {} connections per download.", queue.settings.max_active, queue.settings.default_threads));
                theme::hint(ui, tr("Batas koneksi berlaku untuk unduhan baru dan percobaan ulang. Unduhan yang sedang berjalan tetap dilanjutkan.", "The connection limit applies to new downloads and retries. Active downloads will continue."));
                if theme::button(ui, "queue-limits-close", tr("Tutup", "Close"), true, Action::Normal).clicked() { self.queue_limits_open = false; }
                });
        }
    }

    fn toolbar_ui(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        if self.selected.is_empty() {
            self.search_ui(ui);
        } else {
            self.selected_actions(ui);
        }
    }

    fn search_ui(&mut self, ui: &mut egui::Ui) {
        let icons = icons::Icons::of(ui.ctx());
        let gap = ui.spacing().item_spacing.x;
        let width = ui.available_width();
        let (sort_width, add_width) = (172.0, 162.0);
        // Narrow windows give the search field its own line.
        let one_line = width >= 200.0 + sort_width + add_width + 2.0 * gap;
        let search_width = if one_line { width - sort_width - add_width - 2.0 * gap } else { width };
        let muted = Palette::of(ui).muted;
        ui.horizontal(|ui| {
            let search = ui.add_sized(
                [search_width, theme::CONTROL],
                egui::TextEdit::singleline(&mut self.search)
                    .margin(egui::Margin { left: 38.0, right: 10.0, top: 9.0, bottom: 9.0 })
                    .hint_text(RichText::new(tr("Cari nama atau situs", "Search by name or site")).color(muted)),
            );
            theme::paint_icon(ui, &icons.find, egui::pos2(search.rect.left() - 18.0, search.rect.center().y), 16.0, muted);
            ui.ctx().accesskit_node_builder(search.id, |node| node.set_name(tr("Cari nama atau situs", "Search by name or site")));
            theme::track(ui.ctx(), "search", &search);
            // Keyboard scroll skips Home/End while this field holds the focus;
            // the id is stable across frames.
            ui.ctx().data_mut(|data| data.insert_temp(egui::Id::new("rdm-search-id"), search.id));
            if one_line {
                self.sort_ui(ui, sort_width, &icons);
                self.add_button(ui, &icons);
            }
        });
        if !one_line {
            ui.horizontal_wrapped(|ui| {
                self.sort_ui(ui, sort_width.min(width - add_width - gap), &icons);
                self.add_button(ui, &icons);
            });
        }
    }

    fn add_button(&mut self, ui: &mut egui::Ui, icons: &icons::Icons) {
        if theme::icon_text_button(ui, "add", &icons.plus, tr("Tambah unduhan", "Add download"), true, Action::Primary).clicked() {
            self.open_add();
        }
    }

    fn sort_ui(&mut self, ui: &mut egui::Ui, width: f32, icons: &icons::Icons) {
        let sorts = sorts();
        let icon = icons.sort.clone();
        let tint = Palette::of(ui).muted;
        let previous = self.sort;
        let mut picked = false;
        let mut response = egui::ComboBox::from_id_salt("sort")
            .width(width)
            .truncate()
            .selected_text(format!("{}{}", theme::COMBO_ICON_PREFIX, sorts[self.sort]))
            .icon(move |ui, rect, _visuals, _open, _above| {
                theme::combo_leading_icon(ui, rect, &icon, tint);
            })
            .show_ui(ui, |ui| {
                for (index, label) in sorts.iter().enumerate() {
                    let response = ui.selectable_value(&mut self.sort, index, *label);
                    picked |= response.clicked();
                    theme::track(ui.ctx(), ("sort-option", index), &response);
                }
            })
            .response;
        if picked {
            ui.memory_mut(|memory| memory.close_popup());
            response.request_focus();
        }
        if self.sort != previous {
            response.mark_changed();
        }
        theme::combo_metadata(&response, tr("Urutkan", "Sort by"), sorts[self.sort]);
        theme::track(ui.ctx(), "sort", &response);
    }

    /// Replaces the search toolbar while files are ticked.
    fn selected_actions(&mut self, ui: &mut egui::Ui) {
        let icons = icons::Icons::of(ui.ctx());
        let chosen = |row: &&Row, allowed: fn(&Row) -> bool| self.selected.contains(&row.id) && allowed(row);
        let start: Vec<u64> = self.rows.iter().filter(|row| chosen(row, startable)).map(|row| row.id).collect();
        let pause: Vec<u64> = self.rows.iter().filter(|row| chosen(row, pausable)).map(|row| row.id).collect();
        ui.horizontal_wrapped(|ui| {
            ui.add_space(8.0);
            let count = ui.label(theme::title(tr_format!("{} dipilih", "{} selected", self.selected.len()), 14.0));
            theme::track(ui.ctx(), "selected-count", &count);
            if theme::icon_text_button(ui, "selected-start", &icons.play, tr("Lanjutkan", "Resume"), !start.is_empty(), Action::Normal).clicked() {
                for id in start {
                    self.bridge.send(Command::Start(id));
                }
            }
            if theme::icon_text_button(ui, "selected-pause", &icons.pause, tr("Jeda", "Pause"), !pause.is_empty(), Action::Normal).clicked() {
                for id in pause {
                    self.bridge.send(Command::Pause(id));
                }
            }
            let remove = theme::icon_text_button(ui, "selected-remove", &icons.trash, tr("Hapus…", "Remove…"), true, Action::Danger);
            if remove.clicked() || ((remove.has_focus() || ui.memory(|m| m.focused().is_none())) && self.delete_pressed(ui)) {
                self.confirm_selected_removal();
            }
            if theme::button(ui, "selected-clear", tr("Batal pilih", "Clear selection"), true, Action::Normal).clicked() {
                self.selected.clear();
                self.selection_anchor = None;
            }
        });
    }

    fn delete_pressed(&self, ui: &egui::Ui) -> bool {
        ui.is_enabled() && self.dialog().is_none() && !self.queue_limits_open
            && self.row_menu.is_none() && !ui.memory(|m| m.any_popup_open())
            && ui.input_mut(|i| i.modifiers.is_none() && i.consume_key(egui::Modifiers::NONE, egui::Key::Delete))
    }

    fn confirm_selected_removal(&mut self) {
        self.confirm_remove = Some(ConfirmRemove {
            items: self.rows.iter()
                .filter(|row| self.selected.contains(&row.id))
                .map(|row| (row.id, row.name.clone()))
                .collect(),
            delete_file: false,
        });
    }

    fn select_all_checkbox(&mut self, ui: &mut egui::Ui) {
        let visible: Vec<_> = self.rows.iter()
            .filter(|row| matches_filter(row, self.filter, &self.search))
            .map(|row| row.id).collect();
        let count = visible.iter().filter(|id| self.selected.contains(id)).count();
        let mut all = !visible.is_empty() && count == visible.len();
        let response = ui.add_enabled_ui(!visible.is_empty(), |ui| {
            ui.centered_and_justified(|ui| theme::checkbox(ui, true,
                egui::Checkbox::without_text(&mut all).indeterminate(count > 0 && count < visible.len()))).inner
        }).inner;
        theme::track(ui.ctx(), "select-visible", &response);
        response.widget_info(|| egui::WidgetInfo::selected(
            egui::WidgetType::Checkbox, !visible.is_empty(), all,
            tr("Pilih semua HTTP/HLS yang sesuai filter", "Select all matching HTTP/HLS downloads")));
        if response.changed() {
            self.selection_anchor = None;
            if all { self.selected.extend(visible); }
            else { self.selected.retain(|id| !visible.contains(id)); }
        }
        if response.has_focus() && !self.selected.is_empty() && self.delete_pressed(ui) {
            self.confirm_selected_removal();
        }
        response.on_hover_text(tr("Pilih atau lepas semua HTTP/HLS yang sesuai filter", "Select or clear all matching HTTP/HLS downloads"));
    }

    fn table_heading(&mut self, ui: &mut egui::Ui) {
        let p = Palette::of(ui);
        let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 38.0), egui::Sense::hover());
        let cells = Cells::new(rect);
        cell(ui, cells.check.intersect(rect), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            self.select_all_checkbox(ui);
        });
        let name_left = cells.icon.map_or(cells.name.left(), |icon| icon.left());
        let mut columns = vec![(tr("Nama file", "File name"), name_left, cells.name.right())];
        if !stacked(rect.width()) {
            columns.push(("Status", cells.status.left(), cells.status.right()));
        }
        if let Some(speed) = cells.speed {
            columns.push((tr("Kecepatan", "Speed"), speed.left(), speed.right()));
        }
        for (label, left, right) in columns {
            let area = egui::Rect::from_min_max(egui::pos2(left, rect.top()), egui::pos2(right, rect.bottom()));
            let response = lines(ui, area, vec![RichText::new(label).size(13.0).color(p.muted)]).remove(0);
            theme::track(ui.ctx(), ("table-heading", label), &response);
        }
        ui.painter().hline(rect.x_range(), rect.bottom(), egui::Stroke::new(1.0_f32, p.rule));
    }

    /// Reserves a row and paints its background and hairline.
    fn row_frame(&self, ui: &mut egui::Ui, extra_line: bool, selected: bool) -> Cells {
        let p = Palette::of(ui);
        let width = ui.available_width();
        let height = if stacked(width) { 92.0 } else { 58.0 } + if extra_line { 16.0 } else { 0.0 };
        let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
        if selected {
            ui.painter().rect_filled(rect, 0.0, p.tint);
        } else if ui.is_enabled() && ui.rect_contains_pointer(rect) {
            ui.painter().rect_filled(rect, 0.0, p.canvas);
        }
        ui.painter().hline(rect.x_range(), rect.bottom(), egui::Stroke::new(1.0_f32, p.rule));
        Cells::new(rect)
    }

    fn name_cell(&self, ui: &mut egui::Ui, cells: &Cells, icon: &egui::TextureHandle, name: &str, detail: String) -> egui::Response {
        let p = Palette::of(ui);
        if let Some(rect) = cells.icon {
            ui.painter().rect_filled(rect, 8.0, p.tint);
            theme::paint_icon(ui, icon, rect.center(), 20.0, p.accent_text);
        }
        let display = theme::fit_filename(ui, name, cells.name.width() - 1.0, 14.0);
        lines(ui, cells.name, vec![theme::title(display, 14.0), RichText::new(detail).size(13.0).color(p.muted)])
            .remove(0)
            .on_hover_text(name)
    }

    fn row_ui(&mut self, ui: &mut egui::Ui, rows: &[Row], index: usize) {
        let row = &rows[index];
        let p = Palette::of(ui);
        let icons = icons::Icons::of(ui.ctx());
        let failed = row.status == DownloadStatus::Error;
        let cells = self.row_frame(ui, failed, self.selected.contains(&row.id));
        // Registered before the row's own controls, which then stay on top.
        let gestures = egui::Rect::from_min_max(
            egui::pos2(cells.check.right() + 4.0, cells.row.top()),
            cells.row.max,
        );
        self.row_interaction(ui, row, gestures);

        let size = match row.total {
            Some(total) => Some(fmt_bytes(total)),
            None if row.downloaded > 0 => Some(tr_format!("{} terunduh", "{} downloaded", fmt_bytes(row.downloaded))),
            None => None,
        };
        let host = source_host(&row.url);
        let detail = size.map_or_else(
            || tr_format!("{host}, ukuran belum diketahui", "{host}, size unknown"),
            |size| tr_format!("{size} dari {host}", "{size} from {host}"),
        );
        let name = self.name_cell(ui, &cells, icons.for_file(&row.name), &row.name, detail);
        theme::track(ui.ctx(), ("table-name", row.id), &name);

        cell(ui, cells.check, egui::Layout::left_to_right(egui::Align::Center), |ui| {
            let mut selected = self.selected.contains(&row.id);
            let checkbox = ui.centered_and_justified(|ui| theme::checkbox(ui, true, egui::Checkbox::without_text(&mut selected))).inner;
            theme::track(ui.ctx(), ("row-select", row.id), &checkbox);
            checkbox.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, checkbox.enabled(), selected, &row.name));
            if checkbox.changed() {
                let anchor = self.selection_anchor
                    .filter(|_| ui.input(|i| i.modifiers.shift))
                    .and_then(|id| rows.iter().position(|r| r.id == id));
                if let Some(start) = anchor {
                    self.selected.extend(rows[start.min(index)..=start.max(index)].iter().map(|r| r.id));
                } else if selected {
                    self.selected.insert(row.id);
                    self.selection_anchor = Some(row.id);
                } else {
                    self.selected.remove(&row.id);
                    self.selection_anchor = None;
                }
            }
            if checkbox.has_focus() && !self.selected.is_empty() && self.delete_pressed(ui) {
                self.confirm_selected_removal();
            }
        });

        // Before the status cell, whose widget count changes with the state.
        self.inline_actions(ui, row, cells.actions, &icons);

        let done = row.status == DownloadStatus::Completed;
        let running = row.status == DownloadStatus::Downloading;
        let (icon, label, color, icon_color) = match row.status {
            DownloadStatus::Downloading if row.downloaded == 0 => (&icons.down, tr("Menyiapkan", "Preparing"), p.text, p.progress),
            DownloadStatus::Downloading => (&icons.down, tr("Mengunduh", "Downloading"), p.text, p.progress),
            DownloadStatus::Paused => (&icons.pause, tr("Dijeda", "Paused"), p.text, p.muted),
            DownloadStatus::Queued => (&icons.clock, tr("Menunggu", "Waiting"), p.text, p.muted),
            DownloadStatus::Completed => (&icons.check, tr("Selesai", "Completed"), p.text, p.accent_text),
            DownloadStatus::Error => (&icons.warn, tr("Gagal", "Failed"), p.danger, p.danger),
        };
        let compact = cells.speed.is_none();
        let note = if done {
            row.completed_at_ms
                .and_then(chrono::DateTime::from_timestamp_millis)
                .map(|at| fmt_finished(at.with_timezone(&chrono::Local), chrono::Local::now()))
        } else if failed {
            Some(row.last_error.as_deref().map_or_else(
                || tr("Klik kanan untuk membuka Detail.", "Right-click and select Details.").into(),
                |error| redact_urls(error).replace('\n', " "),
            ))
        } else {
            None
        };
        // Phone-sized rows have no speed column, so the speed joins the label.
        let joined = format!("{label}, {}/s", fmt_bytes(row.speed_bps.max(0.0) as u64));
        let status = status_cell(ui, cells.status, Status {
            icon,
            label: if running && stacked(cells.row.width()) { &joined } else { label },
            color,
            icon_color,
            fraction: if done { None } else { row.percent().map(|value| (value / 100.0) as f32) },
            bar: (!done).then_some(if running { p.progress } else { p.muted }),
            note,
            note_right: cells.speed.filter(|_| failed).unwrap_or(cells.status).right(),
        }, compact);
        theme::track(ui.ctx(), ("table-status", row.id), &status);

        if let (Some(rect), true) = (cells.speed, running) {
            let speed = if row.speed_bps > 1.0 {
                format!("{}/s", fmt_bytes(row.speed_bps as u64))
            } else {
                tr("Mengukur…", "Measuring…").into()
            };
            let eta = row.eta.map_or_else(|| tr("Sisa waktu belum ada", "Time left unknown").into(), |eta| tr_format!("Sisa {}", "{} left", fmt_eta(Some(eta))));
            lines(ui, rect, vec![RichText::new(speed).size(14.0), RichText::new(eta).size(13.0).color(p.muted)]);
        }
    }

    fn inline_actions(&mut self, ui: &mut egui::Ui, row: &Row, rect: egui::Rect, icons: &icons::Icons) {
        cell(ui, rect, egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let name = &row.name;
            if theme::icon_button(ui, ("inline-remove", row.id), &icons.trash, &tr_format!("Hapus {name}", "Remove {name}"), true, Action::Danger).clicked() {
                self.confirm_row_removal(row);
            }
            if theme::icon_button(ui, ("inline-folder", row.id), &icons.folder, &tr_format!("Buka folder {name}", "Open folder for {name}"), true, Action::Normal).clicked() {
                self.bridge.send(Command::OpenFolder(std::path::PathBuf::from(&row.folder)));
            }
            let (icon, label, command) = match row.status {
                DownloadStatus::Completed => (&icons.open, tr("Buka", "Open"), Command::OpenFile(row.id)),
                DownloadStatus::Error => (&icons.retry, tr("Coba ulang", "Retry"), Command::Start(row.id)),
                DownloadStatus::Paused => (&icons.play, tr("Lanjutkan", "Resume"), Command::Start(row.id)),
                DownloadStatus::Downloading | DownloadStatus::Queued => (&icons.pause, tr("Jeda", "Pause"), Command::Pause(row.id)),
            };
            if theme::icon_button(ui, ("inline-main", row.id), icon, &format!("{label} {name}"), true, Action::Normal).clicked() {
                self.bridge.send(command);
            }
        });
    }

    fn torrent_list_row(&mut self, ui: &mut egui::Ui, row: &crate::torrent::Row) {
        use crate::torrent::Status as State;
        let p = Palette::of(ui);
        let icons = icons::Icons::of(ui.ctx());
        let note = match row.status {
            State::Saved => Some(tr("Data lama belum diverifikasi ulang. Buka Kelola untuk memeriksa tanpa jaringan.", "Saved data needs verification. Select Manage to check it offline.")),
            State::VerifyingOffline => Some(tr("Memeriksa file dari disk tanpa koneksi peer.", "Checking files on disk without connecting to peers.")),
            State::Error => Some(tr("Buka Kelola untuk memeriksa alasan torrent terhenti.", "Select Manage to see why this torrent stopped.")),
            _ => None,
        };
        let cells = self.row_frame(ui, false, false);
        let size = if row.total == 0 { tr("Ukuran belum tersedia", "Size unknown").into() } else { tr_format!("{} lewat torrent", "{} via torrent", fmt_bytes(row.total)) };
        let name = self.name_cell(ui, &cells, &icons.torrent, &row.name, size);
        theme::track(ui.ctx(), ("torrent-list-name", row.id), &name);
        let manage = cell(ui, cells.actions, egui::Layout::right_to_left(egui::Align::Center), |ui| {
            theme::button(ui, ("torrent-manage", row.id), tr("Kelola", "Manage"), true, Action::Normal)
        });
        if manage.clicked() {
            self.torrent.open_row(row.id);
        }
        let done = matches!(row.status, State::Completed | State::Seeding);
        let running = row.status == State::Downloading;
        let (icon, color, icon_color) = match row.status {
            State::Error => (&icons.warn, p.danger, p.danger),
            State::Completed | State::Seeding => (&icons.check, p.text, p.accent_text),
            State::Saved | State::Paused | State::OfflineIncomplete => (&icons.pause, p.text, p.muted),
            State::Downloading => (&icons.down, p.text, p.progress),
            State::Initializing | State::VerifyingOffline => (&icons.clock, p.text, p.muted),
        };
        let fraction = row.percent().filter(|_| !done).map(|percent| percent / 100.0);
        let status = status_cell(ui, cells.status, Status {
            icon,
            label: if row.state == "Menyiapkan file selesai" { tr("Menyiapkan file selesai", "Finalizing files") } else { row.status.label() },
            color,
            icon_color,
            fraction,
            bar: fraction.map(|_| if running { p.progress } else { p.muted }),
            note: note.map(str::to_owned),
            note_right: cells.speed.filter(|_| note.is_some() && !running).unwrap_or(cells.status).right(),
        }, cells.speed.is_none());
        theme::track(ui.ctx(), ("torrent-list-status", row.id), &status);
        if let (Some(rect), true) = (cells.speed, running || row.status == State::Seeding) {
            let line = |label: &str, speed: &str| RichText::new(format!("{label} {speed}")).size(13.0);
            lines(ui, rect, vec![line(tr("Unduh", "Download"), &row.download_speed), line(tr("Unggah", "Upload"), &row.upload_speed).color(p.muted)]);
        }
    }

    fn row_actions(&mut self, ui: &mut egui::Ui, row: &Row) {
        let icons = icons::Icons::of(ui.ctx());
        let danger = Palette::of(ui).danger;
        ui.spacing_mut().item_spacing.y = 2.0;
        // Menus shrink button padding; plain rows match the sidebar instead.
        let item = |ui: &mut egui::Ui, key: &'static str, icon, label: &str, enabled: bool| {
            let clicked = ui
                .add_enabled_ui(enabled, |ui| {
                    theme::nav_item(ui, (key, row.id), icon, label, None, None, Some(200.0)).clicked()
                })
                .inner;
            if clicked {
                ui.close_menu();
            }
            clicked
        };
        ui.vertical(|ui| {
            let done = row.status == DownloadStatus::Completed;
            if item(ui, "row-open", &icons.open, tr("Buka file", "Open file"), done) {
                self.bridge.send(Command::OpenFile(row.id));
            }
            if startable(row) {
                let (icon, label) = match row.status {
                    DownloadStatus::Error => (&icons.retry, tr("Coba ulang", "Retry")),
                    DownloadStatus::Paused => (&icons.play, tr("Lanjutkan", "Resume")),
                    _ => (&icons.play, tr("Mulai", "Start")),
                };
                if item(ui, "row-start", icon, label, true) {
                    self.bridge.send(Command::Start(row.id));
                }
            }
            if pausable(row) && item(ui, "row-pause", &icons.pause, tr("Jeda", "Pause"), true) {
                self.bridge.send(Command::Pause(row.id));
            }
            if item(ui, "row-details", &icons.document, tr("Detail", "Details"), true) {
                self.details_id = Some(row.id);
            }
            ui.separator();
            if item(ui, "row-folder", &icons.folder, tr("Buka folder", "Open folder"), true) {
                self.bridge.send(Command::OpenFolder(std::path::PathBuf::from(&row.folder)));
            }
            if item(ui, "row-copy-url", &icons.copy, tr("Salin URL", "Copy URL"), true) {
                ui.ctx().copy_text(row.url.clone());
            }
            if item(ui, "row-copy-path", &icons.copy, tr("Salin lokasi file", "Copy file path"), true) {
                ui.ctx().copy_text(
                    std::path::PathBuf::from(&row.folder).join(&row.name).display().to_string(),
                );
            }
            ui.separator();
            ui.visuals_mut().override_text_color = Some(danger);
            if item(ui, "row-remove", &icons.trash, tr("Hapus unduhan…", "Remove download…"), true) {
                self.confirm_row_removal(row);
            }
        });
    }

    pub(super) fn confirm_row_removal(&mut self, row: &Row) {
        self.confirm_remove = Some(ConfirmRemove {
            items: vec![(row.id, row.name.clone())],
            delete_file: false,
        });
    }

    fn row_interaction(&mut self, ui: &mut egui::Ui, row: &Row, rect: egui::Rect) {
        // Selection belongs to checkboxes; row gestures only focus, open, or show actions.
        let pointer = ui
            .interact(
                rect,
                egui::Id::new(("row-pointer", row.id)),
                egui::Sense {
                    focusable: false,
                    ..egui::Sense::click()
                },
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        // The whole row accepts pointer gestures. The named keyboard target
        // is the first line, which still fits when a row exceeds the viewport.
        let focus_rect = egui::Rect::from_min_size(rect.min, egui::vec2(rect.width(), 44.0));
        let response = ui
            .interact(
                focus_rect,
                egui::Id::new(("row-body", row.id)),
                egui::Sense {
                    focusable: ui.is_enabled(),
                    ..egui::Sense::click()
                },
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let gesture = response.clone().union(pointer);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, response.enabled(),
            tr_format!("{}. Klik ganda, Enter, atau Spasi untuk membuka file selesai. Shift+F10 untuk tindakan unduhan. Delete untuk menghapus.", "{}. Double-click or press Enter or Space to open a completed file. Press Shift+F10 for actions or Delete to remove.", row.name)));
        theme::track(ui.ctx(), ("row-body", row.id), &response);
        if response.has_focus() && response.enabled() {
            ui.painter().rect_stroke(
                rect.shrink(2.0),
                egui::Rounding::same(8.0),
                egui::Stroke::new(2.0_f32, Palette::of(ui).progress),
            );
        }
        if !response.enabled() {
            return;
        }
        if response.has_focus() && self.delete_pressed(ui) {
            self.confirm_row_removal(row);
            return;
        }
        let activate = response.has_focus()
            && ui.input(|i| i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Space));
        let keyboard_menu = response.has_focus()
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, egui::Key::F10));
        if gesture.clicked() || gesture.secondary_clicked() {
            response.request_focus();
        }
        if (gesture.double_clicked() || activate) && row.status == DownloadStatus::Completed {
            self.bridge.send(Command::OpenFile(row.id));
        }
        let mut menu = std::mem::take(&mut self.row_menu);
        egui::menu::MenuRoot::context_click_interaction(&gesture, &mut menu);
        if keyboard_menu || (activate && row.status != DownloadStatus::Completed) {
            *menu = Some(egui::menu::MenuRoot::new(
                response.rect.left_bottom(),
                response.id,
            ));
        }
        let showing = menu.as_ref().is_some_and(|m| m.id == response.id);
        menu.show(&response, |ui| {
            egui::ScrollArea::vertical()
                .max_height(ui.ctx().screen_rect().height() - 32.0)
                .show(ui, |ui| self.row_actions(ui, row));
        });
        if showing && menu.is_none() {
            theme::focus_and_reveal(ui.ctx(), response.id);
            ui.ctx().data_mut(|data| {
                data.insert_temp(egui::Id::new("rdm-activated-control"), response.id)
            });
        }
        self.row_menu = menu;
    }
}
