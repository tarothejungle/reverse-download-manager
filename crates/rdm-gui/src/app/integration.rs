use super::*;
use crate::browser::{Operation, Outcome};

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
                    tr_format!("Toko {} dibuka. Selesaikan pemasangan di browser, lalu klik Cek ulang pada popup RDM.", "The {} store opened. Finish installing in your browser, then select Check again in the RDM extension.", browser.label())
                } else {
                    tr("Toko Opera dibuka. Native host Opera belum diverifikasi; kiriman ke RDM belum dapat dipastikan.", "The Opera store opened. The connection between Opera and RDM is unverified.").into()
                });
            }
            (_, Err(error)) => self.browser.error = Some(error),
            _ => self.browser.error = Some(tr("Hasil integrasi tidak sesuai permintaan. Coba cek browser lagi.", "Unexpected response. Check your browsers again.").into()),
        }
    }

    pub(super) fn browser_ui(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical()
            .id_salt("browser-workspace")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    let back = theme::button(ui, "browser-back", tr("Kembali ke unduhan", "Back to downloads"), true, Action::Normal);
                    if self.browser.focus_back {
                        back.request_focus();
                        back.scroll_to_me_animation(None, egui::style::ScrollAnimation::none());
                        self.browser.focus_back = false;
                    }
                    if back.clicked() {
                        self.browser_page = false;
                        self.browser.focus_entry = true;
                    }
                    if theme::button(ui, "browser-detect", tr("Cek browser", "Check browsers"), self.browser.pending.is_none(), Action::Normal).clicked() {
                        self.request_browser_operation(Operation::Detect);
                    }
                });
                ui.add_space(16.0);
                ui.heading(tr("Integrasi browser", "Browser integration"));
                theme::hint(ui, tr("Pasang ekstensi RDM di browser untuk mengirim unduhan ke aplikasi.", "Install the RDM extension in your browser to send downloads to the app."));

                if let Some((_, operation)) = self.browser.pending {
                    ui.add_space(8.0);
                    ui.label(match operation {
                        Operation::Detect => tr("Mendeteksi browser…", "Checking browsers…").into(),
                        Operation::OpenStore(browser) => tr_format!("Menyiapkan {} dan membuka toko…", "Setting up {} and opening the store…", browser.label()),
                    });
                }
                if let Some(error) = &self.browser.error {
                    ui.add_space(8.0);
                    ui.add(egui::Label::new(RichText::new(tr_format!("Integrasi belum selesai: {}", "Integration incomplete: {}", redact_urls(error))).color(Palette::of(ui).danger)).wrap());
                }
                if let Some(notice) = &self.browser.notice {
                    ui.add_space(8.0);
                    ui.add(egui::Label::new(RichText::new(notice).color(Palette::of(ui).accent_text)).wrap());
                }
                ui.add_space(16.0);
                if let Some(statuses) = self.browser.statuses.clone() {
                    let detected: Vec<_> = statuses.iter().filter(|status| status.detected()).collect();
                    if detected.is_empty() {
                        ui.add(egui::Label::new(tr("Chrome, Edge, Brave, dan Opera tidak terdeteksi. Pasang salah satunya, lalu klik Cek browser.", "No supported browser detected. Install Chrome, Edge, Brave or Opera, then select Check browsers.")).wrap());
                    } else {
                        if self.browser.error.is_some() || self.browser.pending.is_some() {
                            theme::hint(ui, tr("Hasil pemeriksaan browser sebelumnya:", "Previous results:"));
                        }
                        let names = detected.iter().map(|s| s.browser.label()).collect::<Vec<_>>();
                        ui.label(tr_format!("Terdeteksi: {}", "Detected: {}", names.join(", ")));
                        for status in detected.iter().filter(|s| s.ready) {
                            if theme::button(ui, ("browser-store", status.browser),
                                &tr_format!("Buka toko {}", "Open {} store", status.browser.label()), self.browser.pending.is_none(), Action::Normal).clicked() {
                                self.request_browser_operation(Operation::OpenStore(status.browser));
                            }
                        }
                        if detected.iter().any(|s| !s.native_supported) {
                            theme::hint(ui, tr("Koneksi Opera ke RDM belum diverifikasi.", "The Opera connection to RDM is unverified."));
                        }
                        if detected.iter().any(|s| !s.ready && s.native_supported) {
                            ui.add(egui::Label::new(tr(
                                "Buka “Folder ekstensi browser” dari menu Start. Di halaman ekstensi browser, aktifkan mode developer, pilih Load unpacked, lalu pilih folder sesuai nama browser.",
                                "Open “Folder ekstensi browser” from the Start menu. On the extensions page, enable Developer mode, select Load unpacked, then choose your browser’s folder."
                            )).wrap());
                        }
                    }
                } else if self.browser.pending.is_none() && self.browser.error.is_none() {
                    theme::hint(ui, tr("Browser belum diperiksa. Klik Cek browser untuk melihat pilihan yang tersedia.", "Select Check browsers to see available options."));
                }

                ui.add_space(16.0);
                ui.separator();
                ui.add(egui::Label::new(tr("Buka ekstensi RDM dan pilih Cek ulang. Jika statusnya Terhubung ke RDM, ekstensi siap digunakan.", "Open the RDM extension and select Check again. Once you see Connected to RDM, you’re ready to download.")).wrap());
                ui.add_space(12.0);
                ui.label(theme::title(tr("Izin unduhan", "Download permissions"), 17.0));
                ui.add(egui::Label::new(tr("Pilih situs yang diizinkan atau beri akses ke semua situs HTTP dan HTTPS. Periksa nama file dan folder sebelum menyetujui setiap unduhan. Untuk HTTPS, ekstensi dapat meminta izin memakai sesi browser di situs tujuan.", "Allow individual sites or all HTTP and HTTPS sites. Review the file name and folder before approving each download. For HTTPS, the extension may ask to use your browser session on the destination site.")).wrap());
                theme::hint(ui, tr("Aktifkan hanya satu ekstensi penangkap agar unduhan tidak diproses dua kali.", "Enable capture in only one extension to avoid duplicate downloads."));
            });
    }
}
