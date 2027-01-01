use super::*;
use std::time::Instant;

#[derive(Default)]
pub(super) struct ProgressWindow {
    opened_at: Option<Instant>,
    initial_focus_handled: bool,
    completed: bool,
    focused_initial_control: bool,
    pub(super) file_error: Option<String>,
}

impl App {
    pub(super) fn progress_windows(&mut self, ctx: &egui::Context) {
        if self.exiting {
            return;
        }
        let bridge = &self.bridge;
        let rows = &self.rows;
        self.progress.retain(|&id, window| {
            let row = rows.iter().find(|row| row.id == id);
            let mut open = true;
            ctx.show_viewport_immediate(
                egui::ViewportId::from_hash_of(("download-progress", id)),
                egui::ViewportBuilder::default()
                    .with_title(tr("Proses unduhan · RDM", "Download progress · RDM"))
                    .with_inner_size([560.0, 560.0])
                    .with_min_inner_size([320.0, 280.0]),
                |ctx, class| {
                    if ctx.input(|input| {
                        input.viewport().close_requested() || input.key_pressed(egui::Key::Escape)
                    }) {
                        open = false;
                        return;
                    }
                    if class == egui::ViewportClass::Embedded {
                        egui::Window::new(tr("Proses unduhan", "Download progress"))
                            .id(egui::Id::new(("progress", id)))
                            .open(&mut open)
                            .show(ctx, |ui| window.ui(bridge, ui, id, row));
                    } else {
                        egui::CentralPanel::default()
                            .frame(egui::Frame::central_panel(&ctx.style()).inner_margin(20.0))
                            .show(ctx, |ui| {
                                egui::ScrollArea::vertical().show(ui, |ui| {
                                    window.ui(bridge, ui, id, row);
                                    ui.add_space(8.0);
                                    ui.separator();
                                    let close = theme::button(
                                        ui,
                                        ("progress-close", id),
                                        tr("Tutup jendela", "Close window"),
                                        true,
                                        Action::Normal,
                                    );
                                    if close.clicked() {
                                        open = false;
                                    }
                                });
                            });
                        if open {
                            let completed =
                                row.is_some_and(|row| row.status == DownloadStatus::Completed);
                            window.present(ctx, completed);
                        }
                    }
                    ctx.request_repaint_after(Duration::from_millis(400));
                },
            );
            open
        });
    }
}

impl ProgressWindow {
    fn present(&mut self, ctx: &egui::Context, completed: bool) {
        let just_completed = completed && !self.completed;
        self.completed = completed;

        if ctx.input(|input| input.viewport().minimized == Some(true)) {
            // Cancel the delayed initial focus if the user has already minimized.
            self.initial_focus_handled = true;
            if just_completed {
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            }
        } else if !self.initial_focus_handled {
            // Closing the browser approval can reactivate Chrome before the handoff.
            let opened_at = self.opened_at.get_or_insert_with(Instant::now);
            if opened_at.elapsed() >= Duration::from_millis(400) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                self.initial_focus_handled = true;
            } else {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
        }
    }

    pub(super) fn ui(&mut self, bridge: &Bridge, ui: &mut egui::Ui, id: u64, row: Option<&Row>) {
        let Some(row) = row else {
            ui.heading(tr("Menyiapkan unduhan…", "Preparing download…"));
            theme::hint(ui, tr("Menunggu status unduhan dari RDM.", "Waiting for download status from RDM."));
            return;
        };
        ui.add(egui::Label::new(theme::title(&row.name, 20.0)).wrap());
        let status = match row.status {
            DownloadStatus::Downloading => tr("Mengunduh", "Downloading"),
            DownloadStatus::Queued => tr("Menunggu antrean", "Queued"),
            DownloadStatus::Paused => tr("Dijeda", "Paused"),
            DownloadStatus::Completed => tr("Selesai", "Completed"),
            DownloadStatus::Error => tr("Gagal", "Failed"),
        };
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(status);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some(value) = row.percent() {
                    ui.label(theme::title(format!("{value:.0}%"), 24.0));
                }
            });
        });
        ui.add_space(12.0);
        let bar = egui::ProgressBar::new(row.percent().unwrap_or(0.0) as f32 / 100.0);
        ui.add(bar.desired_height(12.0).fill(theme::Palette::of(ui).progress));
        ui.add_space(6.0);
        ui.label(format!("{} / {}", fmt_bytes(row.downloaded), row.total.map(fmt_bytes).unwrap_or_else(|| tr("ukuran belum diketahui", "size unknown").into())));
        ui.add_space(12.0);
        ui.horizontal_wrapped(|ui| {
            ui.vertical(|ui| {
                theme::hint(ui, tr("Kecepatan", "Speed"));
                ui.label(if row.status == DownloadStatus::Downloading { format!("{}/s", fmt_bytes(row.speed_bps.max(0.0) as u64)) } else { tr("Tidak aktif", "Inactive").into() });
            });
            ui.add_space(24.0);
            ui.vertical(|ui| {
                theme::hint(ui, tr("Sisa waktu", "Time left"));
                ui.label(if row.status == DownloadStatus::Downloading { fmt_eta(row.eta) } else if row.status == DownloadStatus::Completed { tr("Selesai", "Completed").into() } else { tr("Belum tersedia", "Unavailable").into() });
            });
        });
        if let Some(error) = &row.last_error {
            ui.colored_label(Palette::of(ui).danger, redact_urls(error));
        }
        ui.add_space(12.0);
        ui.separator();
        theme::hint(ui, tr("Lokasi file", "File path"));
        let folder_width = ui.available_width();
        let folder = theme::fit_filename(ui, &row.folder, folder_width, 14.0);
        ui.add(egui::Label::new(folder).truncate()).on_hover_text(&row.folder);
        ui.add_space(12.0);
        ui.horizontal_wrapped(|ui| {
            let first = !self.focused_initial_control;
            if pausable(row) {
                let button = theme::button(ui, ("progress-pause", id), tr("Jeda", "Pause"), true, Action::Normal);
                if first {
                    button.request_focus();
                }
                if button.clicked() {
                    bridge.send(Command::Pause(id));
                }
            } else if startable(row) {
                let label = if row.status == DownloadStatus::Error {
                    tr("Coba ulang", "Retry")
                } else {
                    tr("Lanjutkan", "Resume")
                };
                let button = theme::button(ui, ("progress-resume", id), label, true, Action::Primary);
                if first {
                    button.request_focus();
                }
                if button.clicked() {
                    bridge.send(Command::Start(id));
                }
            } else {
                // Keep the folder's widget ID when the transfer control disappears.
                ui.skip_ahead_auto_ids(1);
            }
            let folder = theme::button(ui, ("progress-folder", id), tr("Buka folder", "Open folder"), true, Action::Normal);
            if first && row.status == DownloadStatus::Completed {
                folder.request_focus();
            }
            if folder.clicked() {
                bridge.send(Command::OpenFolder(std::path::PathBuf::from(&row.folder)));
            }
            if row.status == DownloadStatus::Completed
                && theme::button(ui, ("progress-file", id), tr("Buka file", "Open file"), true, Action::Normal).clicked()
            {
                self.file_error = bridge.send_checked(Command::OpenFile(id)).err();
            }
            self.focused_initial_control = true;
        });
        if let Some(error) = &self.file_error {
            ui.colored_label(Palette::of(ui).danger, error);
        }
        ui.add_space(8.0);
        theme::hint(ui, tr("Menutup jendela tidak menghentikan unduhan.", "Closing this window keeps the download running."));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_restores_only_when_minimized_at_completion() {
        let ctx = egui::Context::default();
        let commands = |window: &mut ProgressWindow, minimized, completed| {
            let mut input = egui::RawInput::default();
            input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap().minimized = Some(minimized);
            ctx.run(input, |ctx| window.present(ctx, completed))
                .viewport_output
                .remove(&egui::ViewportId::ROOT)
                .unwrap()
                .commands
        };

        let mut window = ProgressWindow::default();
        assert!(commands(&mut window, true, false).is_empty());
        assert!(matches!(
            commands(&mut window, true, true).as_slice(),
            [egui::ViewportCommand::Minimized(false)]
        ));
        assert!(commands(&mut window, true, true).is_empty());

        let mut visible = ProgressWindow {
            initial_focus_handled: true,
            ..Default::default()
        };
        assert!(commands(&mut visible, false, true).is_empty());
        assert!(commands(&mut visible, true, true).is_empty());
    }
}
