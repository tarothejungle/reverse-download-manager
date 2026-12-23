use super::*;
use crate::browser::{Browser, Operation, Outcome};

impl App {
    pub(super) fn open_browser_page(&mut self) {
        self.browser_page = true;
        self.browser.focus_back = true;
        if self.browser.statuses.is_none() && self.browser.pending.is_none() {
            self.request_browser_operation(Operation::Detect);
        }
    }

    pub(super) fn request_browser_operation(&mut self, operation: Operation) {
        if self.browser.pending.is_some() {
            return;
        }
        if let Operation::OpenStore(browser) = operation {
            let ready = self.browser.statuses.as_ref().is_some_and(|statuses| {
                statuses.iter().any(|status| status.browser == browser && status.detected() && status.ready)
            });
            if !ready {
                return;
            }
        }
        self.browser.last_request = self.browser.last_request.wrapping_add(1);
        let request = self.browser.last_request;
        self.browser.error = None;
        self.browser.notice = None;
        match self.bridge.send_checked(Command::BrowserIntegration { request, operation }) {
            Ok(()) => self.browser.pending = Some((request, operation)),
            Err(error) => self.browser.error = Some(error),
        }
    }

    pub(super) fn finish_browser_operation(&mut self, request: u64, result: Result<Outcome, String>) {
        let Some((active, operation)) = self.browser.pending else { return; };
        if active != request {
            return;
        }
        self.browser.pending = None;
        match (operation, result) {
            (Operation::Detect, Ok(Outcome::Detected(statuses))) => self.browser.statuses = Some(statuses),
            (Operation::OpenStore(selected), Ok(Outcome::StoreOpened { browser, registered }))
                if selected == browser && registered == browser.native_supported() => {
                self.browser.notice = Some(if registered {
                    format!("Toko {} dibuka. Selesaikan pemasangan di browser, lalu klik Cek ulang pada popup RDM.", browser.label())
                } else {
                    "Toko Opera dibuka. Native host Opera belum diverifikasi; kiriman ke RDM belum dapat dipastikan.".into()
                });
            }
            (_, Err(error)) => self.browser.error = Some(error),
            _ => self.browser.error = Some("Hasil integrasi tidak sesuai permintaan. Coba cek browser lagi.".into()),
        }
    }

    pub(super) fn browser_ui(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical()
            .id_salt("browser-workspace")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    let back = theme::button(ui, "browser-back", "Kembali ke unduhan", true, Action::Normal);
                    if self.browser.focus_back {
                        back.request_focus();
                        back.scroll_to_me_animation(None, egui::style::ScrollAnimation::none());
                        self.browser.focus_back = false;
                    }
                    if back.clicked() {
                        self.browser_page = false;
                        self.browser.focus_entry = true;
                    }
                    if theme::button(ui, "browser-detect", "Cek browser", self.browser.pending.is_none(), Action::Normal).clicked() {
                        self.request_browser_operation(Operation::Detect);
                    }
                });
                ui.add_space(16.0);
                ui.heading("Integrasi browser");
                theme::hint(ui, "Pilih browser untuk menyiapkan host RDM dan membuka toko ekstensi resmi. Browser tetap meminta persetujuan pemasangan. Profil browser dan host aplikasi lain tidak diubah.");

                if let Some((_, operation)) = self.browser.pending {
                    ui.add_space(8.0);
                    ui.label(match operation {
                        Operation::Detect => "Mendeteksi browser…".into(),
                        Operation::OpenStore(browser) => format!("Menyiapkan {} dan membuka toko…", browser.label()),
                    });
                }
                if let Some(error) = &self.browser.error {
                    ui.add_space(8.0);
                    ui.add(egui::Label::new(RichText::new(format!("Integrasi belum selesai: {}", redact_urls(error))).color(Palette::of(ui).danger)).wrap());
                    theme::hint(ui, "Coba Cek browser lagi. Jika helper tidak tersedia, pasang ulang RDM.");
                }
                if let Some(notice) = &self.browser.notice {
                    ui.add_space(8.0);
                    ui.add(egui::Label::new(RichText::new(notice).color(Palette::of(ui).accent_text)).wrap());
                }
                ui.add_space(16.0);
                if let Some(statuses) = self.browser.statuses.clone() {
                    let detected: Vec<_> = statuses.iter().filter(|status| status.detected()).collect();
                    if detected.is_empty() {
                        ui.add(egui::Label::new("Chrome, Edge, Brave, dan Opera tidak terdeteksi. Pasang salah satunya, lalu klik Cek browser.").wrap());
                    } else {
                        if self.browser.error.is_some() || self.browser.pending.is_some() {
                            theme::hint(ui, "Hasil pemeriksaan browser sebelumnya:");
                        }
                        for status in detected {
                            ui.separator();
                            ui.horizontal_wrapped(|ui| {
                                ui.label(theme::title(status.browser.label(), 18.0));
                                if status.ready && theme::button(ui, ("browser-store", status.browser),
                                    &format!("Buka toko {}", status.browser.label()), self.browser.pending.is_none(), Action::Normal).clicked() {
                                    self.request_browser_operation(Operation::OpenStore(status.browser));
                                }
                            });
                            theme::hint(ui, redact_urls(&status.reason));
                        }
                    }
                    let absent: Vec<_> = statuses.iter().filter(|status| !status.detected()).map(|status| status.browser.label()).collect();
                    if !absent.is_empty() && absent.len() != Browser::ALL.len() {
                        ui.add_space(8.0);
                        theme::hint(ui, format!("Tidak terdeteksi: {}.", absent.join(", ")));
                    }
                } else if self.browser.pending.is_none() && self.browser.error.is_none() {
                    theme::hint(ui, "Browser belum diperiksa. Klik Cek browser untuk melihat pilihan yang tersedia.");
                }

                ui.add_space(24.0);
                ui.separator();
                ui.label(theme::title("Periksa koneksi dari ekstensi", 18.0));
                ui.add(egui::Label::new("Setelah memasang ekstensi, buka popup RDM dan klik Cek ulang. Status Terhubung membutuhkan respons aplikasi nyata; membuka toko atau menulis registrasi tidak membuktikan koneksi.").wrap());
                ui.add_space(16.0);
                ui.label(theme::title("Penangkap dan persetujuan", 18.0));
                ui.add(egui::Label::new("Izinkan semua situs mengaktifkan akses HTTP/HTTPS lintas situs. Sakelar global, pengecualian situs, dan pilihan nonaktif tetap tersimpan setelah pembaruan. Setiap tangkapan meminta persetujuan nama file dan folder.").wrap());
                ui.add(egui::Label::new("Saat kiriman HTTPS disetujui, ekstensi meminta izin sesi untuk host tujuan. Pemeriksaan status dan pemilih folder tidak membuka RDM yang tertutup; hanya kiriman yang disetujui yang dapat membukanya.").wrap());
                theme::hint(ui, "Aktifkan hanya satu penangkap unduhan. RDM tidak mematikan pengelola unduhan lain.");
            });
    }
}
