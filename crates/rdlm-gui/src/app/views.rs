use super::*;

/// C-4: egui's ProgressBar draws a small nub at 0%, which reads like a slider
/// thumb. Draw a full-width track with an accent fill instead so an empty bar
/// still reads as a bar.
pub(super) fn progress_bar(
    ui: &mut egui::Ui,
    width: f32,
    fraction: f32,
    p: &Palette,
    track: egui::Color32,
) {
    let height = 7.0;
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(width.max(height), height), egui::Sense::hover());
    let rounding = egui::Rounding::same(height * 0.5);
    ui.painter().rect_filled(rect, rounding, track);
    ui.painter()
        .rect_stroke(rect, rounding, egui::Stroke::new(1.0_f32, p.rule));
    let fill_width = progress_fill_width(rect.width(), fraction, height);
    if fill_width > 0.0 {
        ui.painter().rect_filled(
            egui::Rect::from_min_size(rect.min, egui::vec2(fill_width, rect.height())),
            rounding,
            p.progress,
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

impl App {
    pub(super) fn header(&mut self, ctx: &egui::Context) {
        let p = Palette::new(self.dark);
        let blocked = self.dialog().is_some();
        let compact = ctx.screen_rect().width() < 500.0;
        egui::TopBottomPanel::top("app-header")
            .frame(
                egui::Frame::none()
                    .fill(p.header_bg)
                    .inner_margin(if compact { 10.0 } else { 16.0 }),
            )
            .show(ctx, |ui| {
                if blocked {
                    ui.disable();
                }
                // The row uses explicit rects: egui's sizing pass downgrades
                // Align::Center on nested child Uis, which would give the
                // header a different height in the two passes and shift the
                // whole page by a few px. Fixed geometry keeps both passes
                // identical.
                let available = ui.available_rect_before_wrap();
                let row =
                    egui::Rect::from_min_size(available.min, egui::vec2(available.width(), 50.0));
                ui.allocate_exact_size(egui::vec2(row.width(), row.height()), egui::Sense::hover());
                ui.allocate_new_ui(egui::UiBuilder::new().max_rect(row), |ui| {
                    self.brand(ui, row);
                    self.header_icons(ui, row);
                });
            });
    }

    fn brand(&mut self, ui: &mut egui::Ui, row: egui::Rect) {
        let texture = self.brand_texture.get_or_insert_with(|| {
            ui.ctx().load_texture(
                "rdlm-jalur-balik",
                egui::ColorImage::from_rgba_unmultiplied(
                    [64, 64],
                    include_bytes!("../../../../branding/rdlm-icon-64.rgba"),
                ),
                egui::TextureOptions::LINEAR,
            )
        });
        let compact = row.width() < 400.0;
        // Logo: 30px, vertically centered on the 50px row (10px top offset).
        let logo_rect = egui::Rect::from_min_size(
            egui::pos2(row.left(), row.top() + 10.0),
            egui::vec2(30.0, 30.0),
        );
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(logo_rect), |ui| {
            ui.add(egui::Image::new(&*texture).fit_to_exact_size(egui::vec2(30.0, 30.0)));
        });
        // Text block stops before the two 44px icon buttons (96px) plus an
        // 8px gap on the right edge.
        let text_left = logo_rect.right() + 8.0;
        let text_right = (row.right() - 104.0).max(text_left);
        let text_rect = egui::Rect::from_min_max(
            egui::pos2(text_left, row.top()),
            egui::pos2(text_right, row.bottom()),
        );
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(text_rect), |ui| {
            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_max_width(text_rect.width());
                let p = Palette::of(ui);
                ui.add(
                    egui::Label::new(
                        theme::title("Reverse Download Manager", 16.0).color(p.header_text),
                    )
                    .wrap(),
                );
                if !compact {
                    // theme::hint would use the page muted color; the band
                    // has its own cream tone.
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!("RDM · {}", env!("CARGO_PKG_VERSION")))
                                .color(p.header_muted),
                        )
                        .wrap(),
                    );
                }
            });
        });
    }

    fn header_icons(&mut self, ui: &mut egui::Ui, row: egui::Rect) {
        let icons = self
            .icons
            .get_or_insert_with(|| icons::Icons::load(ui.ctx()))
            .clone();
        // Theme icon shows the active look: sun while light, moon while dark.
        let theme_icon = if self.dark { &icons.moon } else { &icons.sun };
        let theme_tooltip = if self.system_theme {
            "Tema: sistem"
        } else if self.dark {
            "Tema: gelap"
        } else {
            "Tema: terang"
        };
        // Two 44px targets on the right edge, 8px apart, centered on the
        // 50px row (3px offset). Order matches the mockup: [Pengaturan][Tema].
        let theme_rect = egui::Rect::from_min_size(
            egui::pos2(row.right() - 44.0, row.top() + 3.0),
            egui::vec2(44.0, 44.0),
        );
        let settings_rect = egui::Rect::from_min_size(
            egui::pos2(row.right() - 96.0, row.top() + 3.0),
            egui::vec2(44.0, 44.0),
        );
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(theme_rect), |ui| {
            if theme::icon_button(ui, "theme", theme_icon, theme_tooltip, true).clicked() {
                if self.system_theme {
                    self.system_theme = false;
                    self.dark = false;
                } else if !self.dark {
                    self.dark = true;
                } else {
                    self.system_theme = true;
                }
                if let Err(error) = std::fs::write(
                    std::path::Path::new(&self.config_dir_str).join("ui-theme.txt"),
                    if self.system_theme {
                        "system"
                    } else if self.dark {
                        "dark"
                    } else {
                        "light"
                    },
                ) {
                    self.notice = Some(format!("Tema belum tersimpan: {error}"));
                }
            }
        });
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(settings_rect), |ui| {
            if theme::icon_button(ui, "settings", &icons.gear, "Pengaturan", true).clicked() {
                self.open_settings();
            }
        });
    }

    pub(super) fn footer(&mut self, ctx: &egui::Context) {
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
        let p = Palette::new(self.dark);
        let blocked = self.dialog().is_some();
        let compact = ctx.screen_rect().width() < 500.0;
        let footer_height = ctx.screen_rect().height() * 0.35;
        egui::TopBottomPanel::bottom("app-footer")
            .frame(
                egui::Frame::none()
                    .fill(p.surface)
                    .inner_margin(if compact { 8.0 } else { 12.0 }),
            )
            .show(ctx, |ui| {
                if blocked {
                    ui.disable();
                }
                egui::ScrollArea::vertical()
                    .id_salt("footer-content")
                    .max_height(footer_height)
                    // A bottom panel starts with its previous height. Allow the
                    // scroll viewport to grow when a new notice needs more room.
                    .min_scrolled_height(footer_height)
                    .show(ui, |ui| {
                        if let Some(text) = self.notice.clone() {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(theme::title("Catatan", 15.0));
                                ui.add(egui::Label::new(redact_urls(&text)).wrap());
                                if theme::button(
                                    ui,
                                    "dismiss-notice",
                                    "Tutup catatan",
                                    true,
                                    Action::Normal,
                                )
                                .clicked()
                                {
                                    self.notice = None;
                                }
                            });
                            ui.separator();
                        }
                        let mut summary = vec![self.integration_display()];
                        summary.extend(self.stored_counts());
                        let summary = summary.join(" · ");
                        let state = self.queue_state_text();
                        let state_width = widget_width(ui, RichText::new(&state).strong());
                        let summary_width = widget_width(ui, RichText::new(&summary).size(12.0));
                        let width = ui.available_width();
                        let gap = ui.spacing().item_spacing.x;
                        if summary_width + state_width + 24.0 <= width {
                            ui.horizontal(|ui| {
                                ui.allocate_ui_with_layout(
                                    egui::vec2(width - state_width - gap, 18.0),
                                    egui::Layout::top_down(egui::Align::Min),
                                    |ui| {
                                        ui.set_width(width - state_width - gap);
                                        let response = theme::hint(ui, summary);
                                        theme::track(ui.ctx(), "footer-summary", &response);
                                    },
                                );
                                let response = ui.label(RichText::new(&state).strong());
                                theme::track(ui.ctx(), "footer-queue", &response);
                            });
                        } else {
                            let response = theme::hint(ui, summary);
                            theme::track(ui.ctx(), "footer-summary", &response);
                            let response =
                                ui.add(egui::Label::new(RichText::new(state).strong()).wrap());
                            theme::track(ui.ctx(), "footer-queue", &response);
                        }
                        self.queue_messages(ui);
                        ui.add_space(4.0);
                    });
            });
    }

    pub(super) fn downloads_ui(&mut self, ui: &mut egui::Ui) {
        if ui.available_width() < 650.0 {
            let width = ui.available_width() - 12.0;
            let id = ui.make_persistent_id(egui::Id::new("compact-workspace"));
            self.keyboard_scroll(ui, id);
            let out = egui::ScrollArea::vertical()
                .id_salt("compact-workspace")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_width(width);
                    self.downloads_content_ui(ui);
                });
            self.max_offset = (out.content_size.y - out.inner_rect.height()).max(0.0);
        } else {
            self.downloads_content_ui(ui);
        }
    }

    fn downloads_content_ui(&mut self, ui: &mut egui::Ui) {
        let compact = ui.available_width() < 650.0;
        let blocked = self.dialog().is_some();
        self.filters_ui(ui);
        self.selection_ui(ui);
        ui.add_space(8.0);
        if compact {
            self.download_sections_ui(ui);
            return;
        }
        let scroll_id = ui.make_persistent_id(egui::Id::new("download-workspace"));
        if !blocked {
            self.keyboard_scroll(ui, scroll_id);
        }
        let out = egui::ScrollArea::vertical()
            .id_salt("download-workspace")
            .auto_shrink([false, compact])
            .max_height(ui.available_height().max(40.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                self.download_sections_ui(ui);
            });
        self.max_offset = (out.content_size.y - out.inner_rect.height()).max(0.0);
    }

    fn download_sections_ui(&mut self, ui: &mut egui::Ui) {
        theme::focus_group(ui.ctx(), 2);
        self.torrent_review_ui(ui);
        let torrent_count = self.filtered_torrent_count();
        let jump_to_torrents = !self.torrent.rows().is_empty()
            && theme::button(ui, "torrent-jump", &format!("Lihat Torrent ({torrent_count})"), true, Action::Normal).clicked();
        ui.horizontal(|ui| {
            if ui.available_width() < 900.0 {
                self.select_all_checkbox(ui);
                ui.label("Nama file");
            }
            ui.label(theme::title("HTTP/HLS", 18.0));
        });
        if ui.available_width() >= 900.0 {
            self.table_heading(ui);
        }
        self.download_rows_ui(ui);
        ui.add_space(16.0);
        self.torrent_rows_ui(ui, jump_to_torrents);
    }

    fn download_rows_ui(&mut self, ui: &mut egui::Ui) {
        theme::focus_group(ui.ctx(), 2);
        if !self.rows_loaded {
            ui.label(theme::title("Memuat daftar HTTP/HLS…", 18.0));
            theme::hint(
                ui,
                "Membaca unduhan dan antrean yang tersimpan di perangkat ini.",
            );
            return;
        }
        if self.rows.is_empty() {
            ui.add_space(24.0);
            ui.label(theme::title("Belum ada unduhan HTTP/HLS", 22.0));
            theme::hint(ui, "Tambahkan URL HTTP atau playlist HLS .ts tanpa enkripsi. File tetap tersimpan ketika aplikasi ditutup.");
            if theme::button(ui, "empty-add", "Tambahkan URL", true, Action::Primary).clicked() {
                self.open_add();
            }
            return;
        }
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
        if rows.is_empty() {
            ui.add_space(16.0);
            ui.label(theme::title("Tidak ada HTTP/HLS yang cocok", 18.0));
            theme::hint(ui, "Pilihan dari filter lain tetap disimpan. Ubah pencarian atau tampilkan semua unduhan.");
            if theme::button(ui, "reset-filter", "Tampilkan semua", true, Action::Normal).clicked()
            {
                self.search.clear();
                self.filter = 0;
            }
        }
        for row in &rows {
            ui.push_id(row.id, |ui| self.row_ui(ui, row));
            ui.add_space(2.0);
        }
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
            // filters_ui stores the field id, stable across frames.
            let search_id = ui
                .ctx()
                .data(|data| data.get_temp::<egui::Id>(egui::Id::new("rdlm-search-id")));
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

    /// Queue state readout: bold state word plus the active/waiting counts.
    /// No speed here; the per-row Kecepatan column already shows it. In the
    /// footer's right-aligned (right-to-left) row the hint must be added
    /// before the label, or the visual order reads backwards.
    fn queue_state_text(&self) -> String {
        let Some(queue) = self.queue.clone() else {
            return "Memuat antrean HTTP/HLS…".into();
        };
        let state = if queue.shutting_down {
            "Sedang ditutup"
        } else if queue.running {
            "Berjalan"
        } else {
            "Dijeda"
        };
        format!(
            "HTTP/HLS · {state} · {} / {} aktif · {} menunggu",
            queue.active.len(),
            queue.settings.max_active,
            queue
                .settings
                .order
                .iter()
                .filter(|id| !queue.active.contains(id))
                .count()
        )
    }

    fn queue_buttons(&mut self, ui: &mut egui::Ui) {
        let Some(queue) = self.queue.clone() else {
            return;
        };
        let response = egui::ComboBox::from_id_salt("queue-menu")
            .selected_text("Antrean")
            .width(combo_width(ui, "Antrean"))
            .show_ui(ui, |ui| {
                if theme::button(
                    ui,
                    "queue-start",
                    if !queue.running && !queue.settings.order.is_empty() { "Lanjutkan antrean" } else { "Mulai antrean" },
                    !queue.shutting_down && (!queue.running || queue.last_error.is_some()),
                    Action::Primary,
                ).clicked() {
                    self.bridge.send(Command::StartQueue);
                    ui.memory_mut(|memory| memory.close_popup());
                }
                if theme::button(
                    ui,
                    "queue-pause",
                    "Jeda antrean",
                    !queue.shutting_down && (queue.running || !queue.active.is_empty()),
                    Action::Normal,
                ).clicked() {
                    self.bridge.send(Command::PauseQueue);
                    ui.memory_mut(|memory| memory.close_popup());
                }
            }).response;
        theme::combo_metadata(&response, "Antrean", "Tindakan antrean");
        theme::track(ui.ctx(), "queue-menu", &response);
    }

    /// Queue guidance and the stopped-queue error, left-aligned under the
    /// footer row.
    fn queue_messages(&mut self, ui: &mut egui::Ui) {
        let p = Palette::of(ui);
        let Some(queue) = self.queue.clone() else {
            return;
        };
        if !queue.running && !queue.settings.order.is_empty() {
            theme::hint(ui, format!("{} unduhan menunggu. Antrean dijeda.", queue.settings.order.len()));
        }
        if let Some(error) = &queue.last_error {
            ui.add_space(8.0);
            ui.label(RichText::new("Antrean terhenti: penyimpanan gagal").color(p.danger));
            ui.add(egui::Label::new(redact_urls(error)).wrap());
            theme::hint(ui, "Perbaiki penyimpanan, lalu klik Mulai antrean. Item gagal tidak diulang otomatis; gunakan Coba ulang.");
        }
    }

    pub(super) fn queue_limits_ui(&mut self, ctx: &egui::Context) {
        let Some(queue) = self.queue.clone() else {
            return;
        };
        if self.queue_limits_open {
            egui::Window::new("Batas antrean").id(egui::Id::new("queue-limits-window"))
                    .collapsible(false).resizable(false).default_width(320.0).constrain(true).show(ctx, |ui| {
                ui.set_max_width((ui.ctx().screen_rect().width() - 48.0).clamp(180.0, 420.0));
                ui.add_space(12.0);
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    let label = ui.label("Batas unduhan aktif");
                    let response = ui.add(egui::DragValue::new(&mut self.queue_active_edit).range(1..=32)).labelled_by(label.id);
                    theme::track(ui.ctx(), "queue-active-input", &response);
                    let label = ui.label("Koneksi bawaan per unduhan");
                    let response = ui.add(egui::DragValue::new(&mut self.queue_threads_edit).range(1..=32)).labelled_by(label.id);
                    theme::track(ui.ctx(), "queue-threads-input", &response);
                    let dirty = self.queue_active_edit != queue.settings.max_active || self.queue_threads_edit != queue.settings.default_threads;
                    if theme::button(ui, "queue-apply", "Terapkan batas", dirty && !queue.shutting_down, Action::Normal).clicked() {
                        self.bridge.send(Command::ConfigureQueue(self.queue_active_edit, self.queue_threads_edit));
                    }
                });
                theme::hint(ui, format!("Tersimpan: {} unduhan aktif, {} koneksi per unduhan.", queue.settings.max_active, queue.settings.default_threads));
                theme::hint(ui, "Batas koneksi berlaku pada job berikutnya, termasuk retry. Menurunkan batas aktif tidak memutus job yang sedang berjalan.");
                if theme::button(ui, "queue-limits-close", "Tutup", true, Action::Normal).clicked() { self.queue_limits_open = false; }
                });
        }
    }

    fn filters_ui(&mut self, ui: &mut egui::Ui) {
        let icons = self
            .icons
            .get_or_insert_with(|| icons::Icons::load(ui.ctx()))
            .clone();
        let sort_width = SORTS
            .iter()
            .map(|label| combo_width(ui, label))
            .fold(165.0_f32, f32::max);
        let bulk_width = combo_width(ui, "Tindakan semua").max(185.0);
        let reserved = sort_width + bulk_width + 2.0 * ui.spacing().item_spacing.x;
        let wide = ui.available_width() >= reserved + 160.0;
        let search_width = if wide {
            ui.available_width() - reserved
        } else {
            ui.available_width()
        };
        let layout = egui::Layout::left_to_right(egui::Align::Min).with_main_wrap(true);
        ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 66.0), layout, |ui| {
            let response = ui
                .allocate_ui_with_layout(
                    egui::vec2(search_width, 66.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_width(search_width);
                        ui.spacing_mut().interact_size.y = 18.0;
                        let label = ui.label("Cari nama atau URL");
                        ui.add_sized(
                            [search_width, 44.0],
                            egui::TextEdit::singleline(&mut self.search)
                                .hint_text("Ketik untuk menyaring daftar"),
                        )
                        .labelled_by(label.id)
                    },
                )
                .inner;
            theme::track(ui.ctx(), "search", &response);
            // Keyboard scroll (views::keyboard_scroll) skips Home/End while
            // this field holds the focus; the id is stable across frames.
            ui.ctx()
                .data_mut(|data| data.insert_temp(egui::Id::new("rdlm-search-id"), response.id));
            ui.allocate_ui_with_layout(
                egui::vec2(sort_width, 66.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(sort_width);
                    ui.spacing_mut().interact_size.y = 18.0;
                    let name = "Urutkan";
                    let label = ui.label(name);
                    let sort_icon = icons.sort.clone();
                    let sort_tint = Palette::of(ui).text;
                    let previous_sort = self.sort;
                    let mut picked = false;
                    let mut response = egui::ComboBox::from_id_salt("sort")
                        .width(sort_width)
                        .selected_text(format!("{}{}", theme::COMBO_ICON_PREFIX, SORTS[self.sort]))
                        .icon(move |ui, rect, _visuals, _open, _above| {
                            theme::combo_leading_icon(ui, rect, &sort_icon, sort_tint);
                        })
                        .show_ui(ui, |ui| {
                            for (index, label) in SORTS.iter().enumerate() {
                                let response = ui.selectable_value(&mut self.sort, index, *label);
                                if response.clicked() {
                                    picked = true;
                                }
                                theme::track(ui.ctx(), ("sort-option", index), &response);
                            }
                        })
                        .response
                        .labelled_by(label.id);
                    if picked {
                        ui.memory_mut(|memory| memory.close_popup());
                        response.request_focus();
                    }
                    if self.sort != previous_sort {
                        response.mark_changed();
                    }
                    theme::combo_metadata(&response, name, SORTS[self.sort]);
                    theme::track(ui.ctx(), "sort", &response);
                },
            );
            ui.allocate_ui_with_layout(
                egui::vec2(bulk_width, 66.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(bulk_width);
                    ui.spacing_mut().interact_size.y = 18.0;
                    let name = "Tindakan semua HTTP/HLS";
                    let label = ui.label(name);
                    let bulk_icon = icons.bulk.clone();
                    let bulk_tint = Palette::of(ui).text;
                    let mut picked = false;
                    let response = egui::ComboBox::from_id_salt("bulk-action")
                        .width(bulk_width)
                        .selected_text(format!("{}Tindakan semua", theme::COMBO_ICON_PREFIX))
                        .icon(move |ui, icon_rect, _visuals, _open, _above| {
                            theme::combo_leading_icon(ui, icon_rect, &bulk_icon, bulk_tint);
                        })
                        .show_ui(ui, |ui| {
                            for (action, action_label, filter) in [
                                ("all-start", "Mulai semua yang dijeda", 2),
                                ("all-retry", "Coba ulang semua yang gagal", 4),
                                ("all-pause", "Jeda semua item", 1),
                            ] {
                                let ids: Vec<u64> = self
                                    .rows
                                    .iter()
                                    .filter(|row| {
                                        if filter == 1 {
                                            pausable(row)
                                        } else {
                                            status_matches(row, filter)
                                        }
                                    })
                                    .map(|row| row.id)
                                    .collect();
                                let text = if ids.is_empty() {
                                    RichText::new(action_label).weak()
                                } else {
                                    RichText::new(action_label)
                                };
                                let item = ui.add_enabled(
                                    !ids.is_empty(),
                                    egui::SelectableLabel::new(!ids.is_empty(), text),
                                );
                                theme::track(ui.ctx(), ("bulk-option", action), &item);
                                if item.clicked() {
                                    picked = true;
                                    for id in ids {
                                        self.bridge.send(if filter == 1 {
                                            Command::Pause(id)
                                        } else {
                                            Command::Start(id)
                                        });
                                    }
                                }
                            }
                        })
                        .response
                        .labelled_by(label.id);
                    if picked {
                        ui.memory_mut(|memory| memory.close_popup());
                        response.request_focus();
                    }
                    theme::combo_metadata(&response, name, "Tindakan semua");
                    theme::track(ui.ctx(), "bulk-action", &response);
                },
            );
        });
    }

    fn selection_ui(&mut self, ui: &mut egui::Ui) {
        let icons = self
            .icons
            .get_or_insert_with(|| icons::Icons::load(ui.ctx()))
            .clone();
        let page_width = button_width(ui, "Browser")
            + button_width(ui, "Tambah unduhan")
            + 24.0
            + ui.spacing().item_spacing.x;
        let selected_width = if self.selected.is_empty() {
            0.0
        } else {
            combo_width(ui, &format!("Tindakan pilihan ({})", self.selected.len()))
                + ui.spacing().item_spacing.x
        };
        let filter_width = combo_width(ui, "Semua")
            + if self.queue.is_some() {
                combo_width(ui, "Antrean") + ui.spacing().item_spacing.x
            } else { 0.0 }
            + 2.0 * ui.spacing().item_spacing.x;
        let compact = ui.available_width() < 650.0
            || ui.available_width() < filter_width + selected_width + page_width;
        let toolbar_width = ui.available_width();
        ui.add_space(8.0);
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), 44.0),
            egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(compact),
            |ui| {
                // Filter dropdown: Semua/Selesai/Gagal with per-option counts;
                // running/queued/paused items stay reachable through Semua.
                let selected_label = FILTERS
                    .iter()
                    .find(|(index, _)| *index == self.filter)
                    .map(|(_, label)| *label)
                    .unwrap_or(FILTERS[0].1);
                // The funnel sits left of the label and the chevron keeps its
                // right slot, matching the mockup. egui lays the selected text
                // from the button's content edge, so the label carries a space
                // inset to clear the funnel.
                let funnel = icons.funnel.clone();
                let filter_tint = Palette::of(ui).text;
                let previous_filter = self.filter;
                let mut picked = false;
                let mut filter_response = egui::ComboBox::from_id_salt("filter-status")
                    .selected_text(format!("{}{selected_label}", theme::COMBO_ICON_PREFIX))
                    .icon(move |ui, icon_rect, _visuals, _open, _above| {
                        theme::combo_leading_icon(ui, icon_rect, &funnel, filter_tint);
                    })
                    .show_ui(ui, |ui| {
                        for (index, label) in FILTERS {
                            let text = self.filter_count(index).map_or_else(
                                || RichText::new(label),
                                |count| RichText::new(format!("{label}  {count}")),
                            );
                            let response = ui.selectable_value(&mut self.filter, index, text);
                            if response.clicked() {
                                picked = true;
                            }
                            theme::track(ui.ctx(), ("filter", index), &response);
                        }
                    })
                    .response;
                if picked {
                    ui.memory_mut(|memory| memory.close_popup());
                    filter_response.request_focus();
                }
                if self.filter != previous_filter {
                    filter_response.mark_changed();
                }
                let selected_value = FILTERS
                    .iter()
                    .find(|(index, _)| *index == self.filter)
                    .unwrap_or(&FILTERS[0])
                    .1;
                theme::combo_metadata(&filter_response, "Filter status", selected_value);
                theme::track(ui.ctx(), "filter-status", &filter_response);
                if !compact {
                    self.queue_buttons(ui);
                }
                if !compact && !self.selected.is_empty() {
                    self.selected_actions(ui);
                }
                if !compact {
                    ui.add_space(
                        (ui.available_width() - page_width - ui.spacing().item_spacing.x).max(0.0),
                    );
                    ui.allocate_ui_with_layout(
                        egui::vec2(page_width, 44.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.set_width(page_width);
                            self.page_actions(ui, &icons);
                        },
                    );
                }
            },
        );
        if compact {
            ui.set_width(toolbar_width);
            ui.horizontal_wrapped(|ui| {
                self.queue_buttons(ui);
                if !self.selected.is_empty() {
                    self.selected_actions(ui);
                }
            });
            ui.set_width(toolbar_width);
            ui.vertical(|ui| {
                ui.set_width(toolbar_width);
                self.page_actions(ui, &icons);
            });
        }
    }

    fn selected_actions(&mut self, ui: &mut egui::Ui) {
                    let label = format!("Tindakan pilihan ({})", self.selected.len());
                    let response = egui::ComboBox::from_id_salt("selected-menu")
                        .selected_text(&label)
                        .width(combo_width(ui, &label))
                        .show_ui(ui, |ui| {
                    let can_start = self
                        .rows
                        .iter()
                        .any(|row| self.selected.contains(&row.id) && startable(row));
                    let can_pause = self
                        .rows
                        .iter()
                        .any(|row| self.selected.contains(&row.id) && pausable(row));
                    if theme::button(
                        ui,
                        "selected-start",
                        "Tambahkan ke antrean",
                        can_start,
                        Action::Normal,
                    )
                    .clicked()
                    {
                        for row in &self.rows {
                            if self.selected.contains(&row.id) && startable(row) {
                                self.bridge.send(Command::Start(row.id));
                            }
                        }
                        ui.memory_mut(|memory| memory.close_popup());
                    }
                    if theme::button(
                        ui,
                        "selected-pause",
                        "Jeda unduhan",
                        can_pause,
                        Action::Normal,
                    )
                    .clicked()
                    {
                        for row in &self.rows {
                            if self.selected.contains(&row.id) && pausable(row) {
                                self.bridge.send(Command::Pause(row.id));
                            }
                        }
                        ui.memory_mut(|memory| memory.close_popup());
                    }
                    if theme::button(
                        ui,
                        "selected-remove",
                        "Hapus pilihan…",
                        true,
                        Action::Danger,
                    )
                    .clicked()
                    {
                        self.confirm_remove = Some(ConfirmRemove {
                            items: self
                                .rows
                                .iter()
                                .filter(|row| self.selected.contains(&row.id))
                                .map(|row| (row.id, row.name.clone()))
                                .collect(),
                            delete_file: false,
                        });
                        ui.memory_mut(|memory| memory.close_popup());
                    }
                        }).response;
                    theme::combo_metadata(&response, &label, "Tindakan untuk unduhan terpilih");
                    theme::track(ui.ctx(), "selected-menu", &response);
    }

    fn page_actions(&mut self, ui: &mut egui::Ui, icons: &icons::Icons) {
        // Narrow layouts give navigation its own row; wide layouts align
        // it with the filters without overlapping their click targets.
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), 44.0),
            egui::Layout::right_to_left(egui::Align::Center).with_main_wrap(true),
            |ui| {
                if theme::icon_text_button(
                    ui,
                    "add",
                    &icons.plus,
                    "Tambah unduhan",
                    true,
                    Action::Primary,
                )
                .clicked()
                {
                    self.open_add();
                }
                let browser = theme::button(ui, "browser", "Browser", true, Action::Normal);
                if self.browser.focus_entry && browser.enabled() {
                    browser.request_focus();
                    browser.scroll_to_me_animation(None, egui::style::ScrollAnimation::none());
                    self.browser.focus_entry = false;
                }
                if browser.clicked() {
                    self.open_browser_page();
                }
            },
        );
    }

    fn select_all_checkbox(&mut self, ui: &mut egui::Ui) {
        let visible: Vec<_> = self.rows.iter()
            .filter(|row| matches_filter(row, self.filter, &self.search))
            .map(|row| row.id).collect();
        let count = visible.iter().filter(|id| self.selected.contains(id)).count();
        let mut all = !visible.is_empty() && count == visible.len();
        let response = ui.add_enabled_ui(!visible.is_empty(), |ui| ui.add_sized([44.0, 44.0],
            egui::Checkbox::without_text(&mut all).indeterminate(count > 0 && count < visible.len()))).inner;
        theme::track(ui.ctx(), "select-visible", &response);
        response.widget_info(|| egui::WidgetInfo::selected(
            egui::WidgetType::Checkbox, !visible.is_empty(), all,
            "Pilih semua HTTP/HLS yang sesuai filter"));
        if response.changed() {
            if all { self.selected.extend(visible); }
            else { self.selected.retain(|id| !visible.contains(id)); }
        }
        response.on_hover_text("Pilih atau lepas semua HTTP/HLS yang sesuai filter");
    }

    fn table_heading(&mut self, ui: &mut egui::Ui) {
        let p = Palette::of(ui);
        egui::Frame::none()
            .fill(p.inset)
            .inner_margin(8.0)
            .show(ui, |ui| {
                ui.spacing_mut().interact_size.y = 24.0;
                let name_width =
                    (ui.available_width() - 384.0 - 4.0 * ui.spacing().item_spacing.x).max(150.0);
                ui.horizontal(|ui| {
                    self.select_all_checkbox(ui);
                    for (label, width) in [
                        ("Nama file", name_width),
                        ("Ukuran", 100.0),
                        ("Status / progres", 150.0),
                        ("Kecepatan", 90.0),
                    ] {
                        ui.allocate_ui_with_layout(
                            egui::vec2(width, 24.0),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| {
                                ui.set_width(width);
                                let response =
                                    ui.label(RichText::new(label).size(12.0).color(p.muted));
                                theme::track(ui.ctx(), ("table-heading", label), &response);
                            },
                        );
                    }
                });
            });
    }

    fn table_row(&mut self, ui: &mut egui::Ui, row: &Row) {
        let p = Palette::of(ui);
        let frame = egui::Frame::none()
            .fill(if self.selected.contains(&row.id) {
                p.inset
            } else {
                p.canvas
            })
            .inner_margin(8.0)
            .show(ui, |ui| {
                let name_width =
                    (ui.available_width() - 384.0 - 4.0 * ui.spacing().item_spacing.x).max(150.0);
                ui.horizontal(|ui| {
                    let mut selected = self.selected.contains(&row.id);
                    let checkbox =
                        ui.add_sized([44.0, 44.0], egui::Checkbox::without_text(&mut selected));
                    theme::track(ui.ctx(), ("row-select", row.id), &checkbox);
                    checkbox.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, checkbox.enabled(), selected, &row.name));
                    if checkbox.changed() {
                        if selected {
                            self.selected.insert(row.id);
                        } else {
                            self.selected.remove(&row.id);
                        }
                    }
                    let name = ui
                        .allocate_ui_with_layout(
                            egui::vec2(name_width, 44.0),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| {
                                ui.set_width(name_width);
                                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                                ui.spacing_mut().interact_size.y = 18.0;
                                ui.spacing_mut().item_spacing.y = 4.0;
                                let display = theme::fit_filename(ui, &row.name, name_width, 14.0);
                                let response = ui
                                    .label(theme::title(display, 14.0))
                                    .on_hover_text(&row.name);
                                theme::track(ui.ctx(), ("table-name", row.id), &response);
                                if row.last_error.is_some() {
                                    ui.label(
                                        RichText::new("Gagal. Klik kanan untuk Detail.")
                                            .size(11.0)
                                            .color(p.danger),
                                    );
                                } else {
                                    theme::hint(
                                        ui,
                                        format!("{} terunduh", fmt_bytes(row.downloaded)),
                                    );
                                }
                                response
                            },
                        )
                        .inner;
                    checkbox.labelled_by(name.id);
                    ui.allocate_ui_with_layout(
                        egui::vec2(100.0, 44.0),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_width(100.0);
                            ui.spacing_mut().interact_size.y = 18.0;
                            let response = ui.add(
                                egui::Label::new(
                                    row.total
                                        .map(fmt_bytes)
                                        .unwrap_or_else(|| "Belum diketahui".into()),
                                )
                                .truncate(),
                            );
                            theme::track(ui.ctx(), ("table-size", row.id), &response);
                        },
                    );
                    ui.allocate_ui_with_layout(
                        egui::vec2(150.0, 44.0),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_width(150.0);
                            ui.spacing_mut().interact_size.y = 18.0;
                            ui.spacing_mut().item_spacing.y = 4.0;
                            let (label, color) = match row.status {
                                DownloadStatus::Downloading if row.downloaded == 0 => ("Menyiapkan unduhan", p.text),
                                DownloadStatus::Downloading => ("Mengunduh", p.text),
                                DownloadStatus::Paused => ("Dijeda", p.muted),
                                DownloadStatus::Queued => ("Menunggu antrean", p.muted),
                                DownloadStatus::Completed => ("Selesai", p.accent_text),
                                DownloadStatus::Error => ("Gagal", p.danger),
                            };
                            ui.label(RichText::new(label).size(12.0).color(color));
                            // The mockup shows the track on every row, including
                            // failed ones with an unknown total; the percent text
                            // only appears when it is known.
                            let percent = row.percent();
                            ui.horizontal(|ui| {
                                progress_bar(
                                    ui,
                                    90.0,
                                    percent.map_or(0.0, |value| (value / 100.0) as f32),
                                    &p,
                                    p.inset,
                                );
                                if let Some(value) = percent {
                                    ui.label(RichText::new(format!("{value:.0}%")).size(11.0));
                                }
                            });
                        },
                    );
                    ui.allocate_ui_with_layout(
                        egui::vec2(90.0, 44.0),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_width(90.0);
                            ui.spacing_mut().interact_size.y = 18.0;
                            ui.spacing_mut().item_spacing.y = 4.0;
                            if row.status == DownloadStatus::Downloading {
                                ui.label(format!("{}/s", fmt_bytes(row.speed_bps.max(0.0) as u64)));
                                theme::hint(ui, format!("Sisa {}", fmt_eta(row.eta)));
                            } else {
                                theme::hint(ui, "Tidak aktif");
                            }
                        },
                    );
                });
            });
        self.row_interaction(ui, row, frame.response.rect);
        ui.separator();
    }

    fn row_ui(&mut self, ui: &mut egui::Ui, row: &Row) {
        if ui.available_width() >= 900.0 {
            self.table_row(ui, row);
            return;
        }
        let p = Palette::of(ui);
        let row_width = ui.available_width();
        let frame = egui::Frame::none()
            .fill(if self.selected.contains(&row.id) {
                p.inset
            } else {
                p.canvas
            })
            .rounding(8.0)
            .inner_margin(8.0)
            .show(ui, |ui| {
                ui.set_width((row_width - 16.0).max(100.0));
                let content_width =
                    (ui.available_width() - 44.0 - ui.spacing().item_spacing.x).max(100.0);
                ui.horizontal_top(|ui| {
                    let mut selected = self.selected.contains(&row.id);
                    let checkbox =
                        ui.add_sized([44.0, 44.0], egui::Checkbox::without_text(&mut selected));
                    theme::track(ui.ctx(), ("row-select", row.id), &checkbox);
                    checkbox.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, checkbox.enabled(), selected, &row.name));
                    if checkbox.changed() {
                        if selected {
                            self.selected.insert(row.id);
                        } else {
                            self.selected.remove(&row.id);
                        }
                    }
                    let name = ui
                        .vertical(|ui| {
                            let width = content_width;
                            ui.set_width(width);
                            let display_name = theme::fit_filename(ui, &row.name, width, 17.0);
                            let name = ui
                                .add(egui::Label::new(theme::title(display_name, 17.0)).wrap())
                                .on_hover_text(&row.name);
                            ui.horizontal_wrapped(|ui| {
                                let (status, color) = match row.status {
                                    DownloadStatus::Downloading if row.downloaded == 0 => ("Menyiapkan unduhan", p.text),
                                    DownloadStatus::Downloading => ("Mengunduh", p.text),
                                    DownloadStatus::Paused => ("Dijeda", p.muted),
                                    DownloadStatus::Queued => ("Menunggu antrean", p.muted),
                                    DownloadStatus::Completed => ("Selesai", p.accent_text),
                                    DownloadStatus::Error => ("Gagal", p.danger),
                                };
                                ui.label(RichText::new(status).color(color));
                                if let Some(index) = self.queue.as_ref().and_then(|queue| {
                                    queue.settings.order.iter().position(|id| *id == row.id)
                                }) {
                                    theme::hint(ui, format!("Urutan {}", index + 1));
                                }
                            });
                            if row.last_error.is_some() {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new("Unduhan terhenti. Klik kanan untuk Detail.")
                                            .color(p.danger),
                                    )
                                    .wrap(),
                                );
                            }
                            // Same rule as the table row: the track stays
                            // visible even when the total is unknown.
                            let percent = row.percent();
                            {
                                let track = if self.selected.contains(&row.id) {
                                    p.canvas
                                } else {
                                    p.inset
                                };
                                progress_bar(
                                    ui,
                                    ui.available_width(),
                                    percent.map_or(0.0, |value| (value / 100.0) as f32),
                                    &p,
                                    track,
                                );
                            }
                            ui.horizontal_wrapped(|ui| {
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
                                if let Some(percent) = row.percent() {
                                    theme::hint(ui, format!("{percent:.1}%"));
                                }
                                if row.status == DownloadStatus::Downloading {
                                    theme::hint(
                                        ui,
                                        if row.speed_bps > 1.0 {
                                            format!("{}/s", fmt_bytes(row.speed_bps as u64))
                                        } else {
                                            "Mengukur kecepatan…".into()
                                        },
                                    );
                                    theme::hint(ui, format!("Sisa {}", fmt_eta(row.eta)));
                                }
                            });
                            name
                        })
                        .inner;
                    checkbox.labelled_by(name.id);
                });
            });
        self.row_interaction(ui, row, frame.response.rect);
        ui.separator();
    }

    fn row_actions(&mut self, ui: &mut egui::Ui, row: &Row) {
        ui.vertical(|ui| {
            if theme::button(
                ui,
                ("row-open", row.id),
                "Buka file",
                row.status == DownloadStatus::Completed,
                Action::Normal,
            )
            .clicked()
            {
                self.bridge.send(Command::OpenFile(row.id));
                ui.close_menu();
            }
            if startable(row) {
                let label = match row.status {
                    DownloadStatus::Error => "Coba ulang",
                    DownloadStatus::Paused => "Lanjutkan",
                    _ => "Mulai",
                };
                if theme::button(ui, ("row-start", row.id), label, true, Action::Normal).clicked() {
                    self.bridge.send(Command::Start(row.id));
                    ui.close_menu();
                }
            }
            if pausable(row)
                && theme::button(ui, ("row-pause", row.id), "Jeda", true, Action::Normal).clicked()
            {
                self.bridge.send(Command::Pause(row.id));
                ui.close_menu();
            }
            if theme::button(ui, ("row-details", row.id), "Detail", true, Action::Normal).clicked()
            {
                self.details_id = Some(row.id);
                ui.close_menu();
            }
            ui.separator();
            if theme::button(
                ui,
                ("row-folder", row.id),
                "Buka folder",
                true,
                Action::Normal,
            )
            .clicked()
            {
                self.bridge
                    .send(Command::OpenFolder(std::path::PathBuf::from(&row.folder)));
                ui.close_menu();
            }
            if theme::button(
                ui,
                ("row-copy-url", row.id),
                "Salin URL",
                true,
                Action::Normal,
            )
            .clicked()
            {
                ui.ctx().copy_text(row.url.clone());
                ui.close_menu();
            }
            if theme::button(
                ui,
                ("row-copy-path", row.id),
                "Salin lokasi file",
                true,
                Action::Normal,
            )
            .clicked()
            {
                ui.ctx().copy_text(
                    std::path::PathBuf::from(&row.folder)
                        .join(&row.name)
                        .display()
                        .to_string(),
                );
                ui.close_menu();
            }
            ui.separator();
            if theme::button(
                ui,
                ("row-remove", row.id),
                "Hapus unduhan…",
                true,
                Action::Danger,
            )
            .clicked()
            {
                self.confirm_remove = Some(ConfirmRemove {
                    items: vec![(row.id, row.name.clone())],
                    delete_file: false,
                });
                ui.close_menu();
            }
        });
    }

    fn row_interaction(&mut self, ui: &mut egui::Ui, row: &Row, rect: egui::Rect) {
        // Selection belongs to checkboxes; row gestures only focus, open, or show actions.
        let rect = egui::Rect::from_min_max(
            egui::pos2(rect.left() + 52.0 + ui.spacing().item_spacing.x, rect.top()),
            rect.max,
        );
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
            format!("{}. Klik ganda, Enter, atau Spasi untuk membuka file selesai. Shift+F10 untuk tindakan unduhan.", row.name)));
        theme::track(ui.ctx(), ("row-body", row.id), &response);
        if response.has_focus() && response.enabled() {
            ui.painter().rect_stroke(
                response.rect.shrink(1.0),
                egui::Rounding::same(8.0),
                egui::Stroke::new(2.0_f32, Palette::of(ui).progress),
            );
        }
        if !response.enabled() {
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
                data.insert_temp(egui::Id::new("rdlm-activated-control"), response.id)
            });
        }
        self.row_menu = menu;
    }
}

fn text_width(ui: &egui::Ui, text: &str) -> f32 {
    ui.fonts(|fonts| {
        fonts
            .layout_no_wrap(
                text.to_owned(),
                egui::TextStyle::Button.resolve(ui.style()),
                Palette::of(ui).text,
            )
            .size()
            .x
    })
}

fn widget_width(ui: &egui::Ui, text: RichText) -> f32 {
    egui::WidgetText::from(text)
        .into_galley(
            ui,
            Some(egui::TextWrapMode::Extend),
            f32::INFINITY,
            egui::TextStyle::Body,
        )
        .size()
        .x
}

fn button_width(ui: &egui::Ui, text: &str) -> f32 {
    (text_width(ui, text) + 2.0 * ui.spacing().button_padding.x).max(44.0)
}

fn combo_width(ui: &egui::Ui, text: &str) -> f32 {
    (text_width(ui, &format!("{}{text}", theme::COMBO_ICON_PREFIX))
        + ui.spacing().icon_width
        + ui.spacing().icon_spacing
        + 2.0 * ui.spacing().button_padding.x)
        .max(ui.spacing().combo_width)
}
