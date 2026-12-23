# Persiapan toko RDM

Tanggal pembaruan: 2026-11-26. Status toko: draft lokal, belum diajukan atau dipublikasikan.
Versi source dan installer Windows: 0.2.33. Build release, metadata empat EXE,
dan kompilasi installer lulus. Installer 0.2.32 dibersihkan setelah sukses.
ZIP ekstensi versi sebelumnya bukan paket 0.2.33. Bukti lama tetap riwayat.

## Popup progres saat RDLM tersembunyi di tray (0.2.33)

- Reproduksi dengan biner release 0.2.32: Chrome mengirim satu item, file
  fixture selesai, tetapi popup tidak terlihat sebelum timeout. Laporan:
  `rdlm-approval-ui-qa-cf99kl2n/report.json` di temp opencode.
- Item baru meminta satu repaint root. Penjadwal Windows menjalankan repaint
  root tersembunyi tanpa menunggu pesan paint Windows atau membuka jendela
  utama. Popup progres tetap memakai fokus sekali dan tampilan 0.2.32.
- E2E Chrome headed dengan biner release 0.2.33: 32 pemeriksaan lulus; popup
  muncul dan aktif dengan root tetap di tray, dua persetujuan punya dua popup,
  dan klik ganda hanya mengirim satu kali. Laporan:
  `rdlm-approval-ui-qa-g3btpv3m/report.json`.
- QA native tray di tema terang dan gelap: 18 pemeriksaan lulus. UIA,
  Enter, Jeda/Lanjut, Tab/Escape dan file tetap selesai saat popup ditutup.
  Laporan: `rdlm-progress-87vzc0zo/report.json`. Kondisi diminimalkan (16
  pemeriksaan) dan jendela terbuka (14) juga lulus; laporan masing-masing
  `rdlm-progress-p9yqp0g8/report.json` dan `rdlm-progress-rc4bcfan/report.json`.
  Suite GUI 156/156 lulus, termasuk riwayat yang tidak membuka popup.
- Regresi ekstensi 129/129 lulus. Save As Chrome tetap muncul saat capture
  nonaktif atau situs dikecualikan, dan tidak muncul untuk capture RDLM.
  Laporan: `rdlm-save-as-8pv6062_/report.json`.
- Fix hanya di desktop; logika ekstensi tidak berubah. Installer
  `dist/RDLM-Setup-0.2.33.exe` tidak dijalankan pada profil pengguna.

## Koreksi capture dan progres 0.2.31 (2026-11-25)

### Revisi progres 0.2.32 (2026-11-25)

- Source dinaikkan melalui `release-version.ps1`; build installer
  `dist/RDLM-Setup-0.2.32.exe` sukses. Tidak dipasang otomatis pada profil pengguna.
- Reproduksi sebelum fix: file selesai tetapi pemeriksaan jendela aktif timeout.
  Popup meminta fokus sekali sesudah jeda 400 ms agar penutupan persetujuan
  Chrome tidak menimpa handoff fokus. Tidak memakai always-on-top permanen.
- E2E Chrome headed dengan GUI: lulus seluruh 29 pemeriksaan, termasuk jendela
  progres aktif tanpa aktivasi manual. Artefak temp opencode:
  `rdlm-approval-ui-qa-2lyny1vk/report.json`.
- Harness attachment menunggu registrasi halaman sebelum pencarian, bukan
  mengasumsikan halaman informasi dan persetujuan terdaftar bersamaan.
- UI: persentase di luar bar tipis, ukuran serta kecepatan/ETA terkelompok,
  path folder ringkas, margin lebih lapang. Tinggi awal 560 titik menjaga
  footer terlihat pada skala Windows QA; jendela kecil tetap bisa digulir.
- Suite GUI penuh 156/156 lulus sebelum koreksi tinggi/path terakhir; regresi
  progres pada source final 0.2.32: 3/3 lulus. QA native susunan final: 14 pemeriksaan kedua tema lulus,
  screenshot terang/gelap diperiksa. Artefak `rdlm-progress-goux65y0`.
- Batas: belum membuktikan handoff saat root tersembunyi di tray, semua aturan
  foreground Windows, screen reader langsung, atau seluruh ukuran resize.

- Pembatalan Chrome sebelum persetujuan, barrier nama file singkat. Menutup
  persetujuan/timeout tidak mengulang URL. Fallback Chrome perlu pilihan eksplisit.
- State unduhan terbaru mencegah capture ulang fallback ketika event nama file
  tidak membawa `byExtensionId`. Regresi ekstensi: 129/129 lulus.
- Popup progres non-modal dari event item baru, bukan riwayat startup. Jeda,
  lanjut/coba ulang, lokasi, kecepatan dan ETA memakai engine nyata.
- Patch lokal eframe 0.29.1 mengaktifkan AccessKit pada viewport Glow sekunder.
  Suite GUI penuh 156/156, termasuk Torrent 25/25, lulus.
- QA popup native kedua tema: 14 pemeriksaan lulus, termasuk UIA, Enter,
  Jeda/Lanjut, Tab/Escape dan byte fixture tepat sesudah popup ditutup.
  Artefak: `rdlm-progress-4fbtbju5/report.json` dalam temp opencode.
- Chrome 154.0.8037.93 headed: E2E persetujuan/native host/engine lulus,
  termasuk fallback, folder, nama, konflik dan pengiriman sekali.
  Artefak: `rdlm-approval-ui-qa-hlrnfgnl/report.json`.
- Alur browser sampai popup GUI dalam satu runner belum terverifikasi.
  Opera, toko ekstensi, situs/akun asli, tombol Buka folder, resize dan
  error/coba ulang popup belum diuji pada putaran native ini.
- Rekomendasi UI/UX tambahan, bukan klaim perbaikan selesai: perluas QA native
  untuk resize minimum, fokus saat status berubah, dan error/coba ulang.

## Koreksi desktop 0.2.30 (2026-11-25)

- Hapus judul Torrent (eksperimental), keterangan tindakan massal, dan ajakan
  tambah torrent dari area daftar kosong. Item torrent tersimpan tetap tampil
  dengan judul Torrent; status loading/error tetap tersedia.
- Peringatan privasi dan consent di tab Torrent tidak dihapus.
- Regresi GUI 93/93 lulus; build release dan metadata EXE sinkron lulus.
  Installer `dist/RDLM-Setup-0.2.30.exe` berhasil dibuat; 0.2.29 dibersihkan
  setelah sukses. QA native 100/100 di bawah adalah bukti 0.2.29,
  belum pengulangan native untuk koreksi teks 0.2.30.

## Verifikasi desktop 0.2.29 (2026-11-25)

- Seleksi HTTP/HLS hanya melalui checkbox item/header, bukan klik nama/body,
  termasuk Ctrl/Shift+klik. Header memilih/melepas hasil filter tanpa menghapus
  pilihan yang tersembunyi. Tombol Pilih HTTP/HLS dan Lepas pilihan dihapus.
- Tambah unduhan memakai tab HTTP/HLS dan Torrent dalam bingkai popup sama.
  Tombol torrent bawah dihapus. URL, nama, folder, dan opsi antrean HTTP
  bertahan saat berpindah tab; consent torrent tetap harus diberikan eksplisit.
- Regresi GUI `app::tests`: 93/93 lulus. Satu percobaan sebelumnya gagal pada
  pembacaan output fixture HTTP (`NotFound`); pengulangan suite penuh lulus.
- Regresi engine HTTP `download_engine` pada 0.2.29: 24/24 lulus.
- QA native fixture terisolasi: 100/100 lulus, tema terang/gelap, lebar
  1100/800/380, checkbox, klik ganda/Spasi, menu kanan/keyboard, consent hapus,
  dan kedua tab. Tidak menjalankan executable pengguna atau peer torrent.
- Artefak native: `%LOCALAPPDATA%/Temp/opencode/rdlm-row-qa-br6ipml6`.
- Build release workspace dan validasi metadata EXE lulus melalui
  `installer/build.ps1`. Installer: `dist/RDLM-Setup-0.2.29.exe`, 12.068.446 byte.
- SHA256: `917A5FD09E23B0B400341F012290DF81F50698834D05CD51CEBA6CD77C4DDFB4`.
- Installer 0.2.28 dibersihkan setelah build sukses sesuai aturan proyek.
  Installer baru belum dipasang pada profil utama. Opera dan distribusi toko
  ekstensi bukan bagian verifikasi desktop ini. Tidak ada commit/push/publikasi.

## Listing

Nama: RDM - Reverse Download Manager

Deskripsi singkat: Kirim unduhan pilihan ke aplikasi RDM dengan persetujuan, folder tujuan, dan pengecualian situs.

Deskripsi lengkap:

RDM mengirim tautan unduhan yang Anda setujui ke aplikasi Reverse Download Manager pada Windows.
Aktifkan penangkap otomatis, berikan izin situs melalui browser, lalu pilih unduhan yang ingin dikirim.
Setiap tangkapan membuka persetujuan untuk nama file dan folder tujuan. Anda dapat melanjutkan unduhan di browser.
Penangkap dapat dimatikan secara global atau dikecualikan pada situs tertentu.
Izin cookie diminta saat pengiriman yang Anda setujui untuk HTTPS atau HTTP loopback. Ekstensi tidak mengubah konfigurasi pengelola unduhan lain.
Aplikasi RDM Windows diperlukan. POST, blob, incognito, dan halaman internal browser tidak dijanjikan tercakup.

Kategori: Productivity. Bahasa: Indonesia.
Tujuan tunggal: mengirim unduhan pilihan pengguna ke aplikasi RDM lokal.

## Alasan izin

| Izin | Alasan |
| --- | --- |
| nativeMessaging | Mengirim unduhan ke RDM lokal dan memeriksa koneksi, folder bawaan, serta pemilih folder. |
| contextMenus | Menampilkan tindakan Unduh tautan dengan RDM pada menu tautan. |
| activeTab | Membaca situs aktif saat pengguna membuka popup untuk mengatur pengecualian. |
| storage | Menyimpan tema, pilihan penangkap, pengecualian, serta persetujuan sementara saat worker berhenti. |
| alarms | Mengakhiri persetujuan kedaluwarsa dan memulihkan unduhan browser yang dijeda. |
| downloads | Menjeda unduhan untuk persetujuan, melanjutkan fallback browser, dan membatalkan salinan setelah RDM menerima. |
| scripting | Mendaftarkan penangkap tautan pada situs yang izinnya diberikan pengguna. |
| declarativeNetRequestWithHostAccess | Mengalihkan respons attachment GET main-frame ke bridge ekstensi setelah consent global; akses host tetap mengikuti izin browser dan pengecualian. |
| webRequest | Mengorelasikan redirect attachment dengan request dan tab sumber, bukan membaca body respons atau mencatat header autentikasi. |
| tabs | Memeriksa identitas/URL tab informasi dan mengaktifkan tab sebelumnya setelah pengakuan penerimaan atau pembatalan eksplisit, tanpa reload sumber. |
| https://drive.google.com/* | Menangkap pola unduhan Drive yang didukung sebelum unduhan browser dimulai. |
| http://*/*, https://*/* (opsional) | Mengaktifkan penangkap lintas situs setelah persetujuan browser; pengecualian pengguna tetap berlaku. |
| cookies (opsional) | Membaca cookie host tujuan HTTPS atau HTTP loopback saat persetujuan kiriman, bukan saat memasang atau memeriksa koneksi. HTTP LAN/publik tidak mendapat sesi. |

## Privasi dan penggunaan data

URL unduhan, nama file, referrer, path folder, preferensi, dan status persetujuan diproses lokal.
URL dapat mengandung token rahasia; jangan menyebut ekstensi tidak menangani data sensitif.
Cookie non-partisi dapat diteruskan ke aplikasi lokal hanya setelah izin cookie
dan host tujuan diberikan. HTTP dibatasi ke `localhost`, `127.0.0.0/8`, atau
`[::1]`; host mirip localhost, LAN/publik, dan URL berkredensial ditolak untuk sesi.
Aplikasi mengirim permintaan unduhan ke server tujuan, termasuk cookie yang disetujui dan referrer asal yang sama.
Tidak ada analitik atau endpoint pengumpul RDM pada kode ekstensi yang diperiksa.
Pernyataan dashboard toko harus mengungkap penanganan informasi autentikasi, aktivitas unduhan, dan konten URL.
Persetujuan sementara menyimpan metadata URL ke penyimpanan lokal, tidak menyimpan cookie ke sana.
Jangan menjanjikan penghapusan seluruh metadata hanya berdasarkan masa berlaku persetujuan.

## Perubahan source dan verifikasi 2026-11-20

- Chromium minimum 128 untuk kondisi rule berbasis header respons. Mode global
  memakai DNR pada attachment GET main-frame; mode situs mempertahankan hook lama.
  POST, blob, subframe, respons service worker sintetis, dan respons tanpa header
  attachment tidak dijanjikan tercakup jalur ini.
- Bridge membalas 204 dengan MIME HTML agar navigasi tidak commit dan tidak
  menciptakan unduhan bridge. Tab informasi terpisah dan popup 520 × 640 memakai
  token, bukan URL unduhan dalam alamatnya. URL authoritative berada pada approval.
- Tab/window disimpan di `storage.session`, approval sementara di `storage.local`.
  Pengiriman `sending`/`uncertain` tidak memicu cleanup sukses atau resend otomatis.
  Setelah `accepted` tersimpan, informasi ditutup dan tab sumber diaktifkan tanpa
  reload. Informasi yang telah berpindah URL tidak ditutup paksa. Kedaluwarsa
  mempertahankan permukaan informasi dan memblokir pengiriman setelah reload.
- Engine menolak downgrade HTTPS dan redirect loopback lintas origin/port.
  Referer otomatis reqwest dimatikan; Referer eksplisit tetap dibatasi same-origin.
- `cargo build --manifest-path rust/Cargo.toml -p rdlm-gui --bin rdlm-gui`
  berhasil. `app::tests` lulus 85/85, termasuk delapan regresi menu, klik ganda,
  Enter/Spasi, consent hapus, copy/folder, kartu bagian bawah, dan resize berulang.
  Command menu dibuktikan melalui harness; tes tersebut tidak membuka Explorer
  atau meluncurkan berkas. Run terarah tidak menjalankan fixture transfer peer torrent.
- `qa/desktop-keyboard.py` pada EXE debug baru lulus 222 pemeriksaan, tema
  terang/gelap dan wide/narrow/zoom200. Laporan:
  `%LOCALAPPDATA%/Temp/opencode/rdlm-keyboard-qa-bjykhqih/report.json`.
  Ini membuktikan keyboard/dialog/footer native, bukan pembukaan file Windows sukses.
- `qa/desktop-row-actions.py` putaran tanpa launch lulus 58/58 pemeriksaan native di
  tema terang/gelap, resize 1100 → 800 → 380 → 1100 dan maximize: klik kanan,
  Shift+F10, Escape/fokus, Detail, klik ganda/Spasi ke backend, serta penghapusan
  fixture dengan dan tanpa consent file. Laporan sukses tanpa launch:
  `%LOCALAPPDATA%/Temp/opencode/rdlm-row-qa-fprc62a3/report.json`.
  Klik ganda dan Spasi pada fixture completed yang filenya hilang mencapai validasi
  engine dan menampilkan error; tidak meluncurkan file atau aplikasi handler.
  Putaran ini bukan bukti pembukaan file sukses; hasil opt-in dicatat terpisah.
  Runner kemudian berubah untuk guard koordinat/fokus; versi akhirnya belum
  memperoleh putaran resize native baru yang lengkap dan hijau.
- `node --test rust/browser-extension/*.test.cjs rust/qa/*.test.cjs` lulus
  134/134. `bridge::tests` lulus 7/7, `theme::tests` lulus 2/2 (kontras dan font).
  Cakupan persen tidak diukur. Hanya filter GUI/bridge/theme yang dijalankan ulang,
  bukan target penuh dengan fixture transfer peer torrent.
- Format terarah `rustfmt --check` lulus pada `views.rs` dan
  `tests/row_interactions.rs`. Dua runner Python berhasil diparse dengan `ast`;
  ini bukan pemeriksaan tipe atau lint Python.
- Probe penjagaan dokumen sumber sebelumnya lulus 21 pemeriksaan Chrome/Edge/Brave
  (`rdlm-source-probe-rn7w43tc/report.json`). E2E attachment produksi sebelumnya
  menghasilkan tepat 514.052 byte, mengirim sekali, menutup informasi dan
  mengembalikan fokus ke dokumen sumber yang sama
  (`rdlm-approval-ui-qa-9uj55bzk/report.json`). Profil/host/config semuanya QA terisolasi.
- `qa/browser-capture-e2e.py --browsers chrome edge brave` lulus 81/81
  pemeriksaan (27 per browser): Chrome 154.0.8037.93, Edge 157.0.4341.60,
  Brave 158.0.8127.42. Laporan terbaru:
  `%LOCALAPPDATA%/Temp/opencode/rdlm-approval-ui-qa-mmtfxxmf/report.json`.
  Batal/tutup popup/tutup informasi menutup kedua permukaan tanpa transfer dan
  mengembalikan fokus; alarm expiry nyata mempertahankan informasi dan memblokir
  kiriman setelah reload. Restart/reopen tidak menggandakan popup atau kehilangan
  folder. Error host QA nyata tetap `uncertain`, informasi utuh, resend terblokir;
  cancel eksplisit baru membersihkan. Dua capture bersamaan tidak saling menutup,
  masing-masing mengirim sekali dan menghasilkan file tepat 514.052 byte.
  Nol page errors; host QA terhapus dan engine terisolasi berhenti pada ketiga browser.
- Opera tetap belum tersedia; situs, profil, cookie, dan unduhan asli pengguna
  tidak dijadikan fixture. Belum ada installer baru, commit, push, atau pengajuan toko.

### Tindakan file Windows: hasil terarah dan riwayat parsial

Opt-in `--native-file-actions --native-only` menghasilkan enam pemeriksaan sukses
dalam `%LOCALAPPDATA%/Temp/opencode/rdlm-row-qa-m67axyjw/report.json`, tetapi
status keseluruhan laporan adalah `failed`, bukan suite native penuh yang lulus.
Putaran terarah berikutnya `--native-file-actions --native-only --themes dark`
lulus 4/4 lewat terminal Kybern: kedua salinan tepat, direktori QA tepat terbuka
di Explorer, dan klik ganda membuka teks QA Unicode di Notepad++.
Laporan: `%LOCALAPPDATA%/Temp/opencode/rdlm-row-qa-hej13xj5/report.json`,
`status: passed`, exit 0, `isolated_app_stopped: true`,
`forced_termination: false`, tanpa `cleanup_errors`. Ini membuktikan tema gelap
pada runner akhir, bukan satu putaran gabungan terang/gelap.

| Aksi | Tema terang | Tema gelap |
| --- | --- | --- |
| Salin URL | Nilai fixture tepat di clipboard Windows | Nilai fixture tepat di clipboard Windows |
| Salin lokasi file | Path fixture tepat di clipboard Windows | Path fixture tepat di clipboard Windows |
| Buka folder | Direktori QA tepat terbuka di Explorer | Direktori QA tepat terbuka, putaran terarah berikutnya |
| Klik ganda file selesai | Teks QA Unicode terbuka di Notepad++ | Teks QA Unicode terbuka, putaran terarah berikutnya |

- Izin hanya untuk `.txt` QA, folder QA, dan penggantian clipboard. Runner menulis
  sentinel sebelum aksi, tidak membaca clipboard awal, lalu memeriksa sequence,
  foreground, dan owner sebelum membaca hasil. Owner HWND kosong diperbolehkan
  karena arboard membuka clipboard tanpa HWND. Editor/Explorer QA dibiarkan terbuka;
  tidak ada proses handler pengguna dihentikan atau executable pengguna diluncurkan.
- Sesudah timeout gelap, detector Explorer diubah untuk memeriksa semua tab yang
  berbagi HWND, bukan berhenti pada kecocokan pertama. Putaran gelap terbaru
  membuktikan hasil folder tepat, tetapi tidak menetapkan akar timeout lama.
  Putaran `rdlm-row-qa-9dahh6ee` timeout
  clipboard dengan menu Salin URL tetap terbuka; penyebab klik yang tidak terjadi
  belum dapat dipastikan sebagai runner, input, atau aplikasi.
- Putaran terarah gelap `rdlm-row-qa-5d8xv8xs/report.json` berhenti pada guard
  sebelum pemeriksaan sukses. Foreground HWND 396516/PID 40120 terkonfirmasi sebagai
  `Kybern GPUIX`, bukan RDLM QA. Tidak ada screenshot aplikasi asing. Uji desktop
  dihentikan; guard tidak dilonggarkan dan fokus tidak direbut ulang untuk retry.
- Runner menyediakan `--themes dark` untuk reproduksi terarah; `--native-only`
  mensyaratkan `--native-file-actions`. Klik menunggu target stabil, menolak batas
  di luar jendela QA, dan mengembalikan fokus baris setelah resize agar direveal
  kembali. Percobaan split press/release dibatalkan dan dikembalikan ke
  `click_input`; versi akhir belum memperoleh putaran native penuh yang hijau.
- Cleanup runner tetap menunggu proses GUI QA walaupun perintah exit gagal.
  Error cleanup dicatat per tema tanpa mengganti error asli; hanya proses GUI
  milik runner yang dapat dihentikan setelah timeout, bukan editor atau Explorer.
  Laporan dengan error cleanup tidak dapat berstatus `passed`.
- Regresi offline `qa/test_desktop_row_actions.py` lulus 17/17: guard foreground,
  delapan batas koordinat, klik biasa/ganda terjaga, sequence/owner clipboard,
  tab Explorer berbagi HWND, serta cleanup error/timeout. Enam kasus cleanup gagal
  sebelum patch (satu failure, lima error), lalu lulus setelah patch. Kombinasi
  `python -B -m unittest discover -s rust/qa -p 'test_desktop*.py' -v` lulus 22/22,
  termasuk guard/visibilitas lama. Tes mengeksekusi helper/blok cleanup sumber dengan
  mock, tanpa mengimpor entry point runner, input desktop, atau proses nyata.
- Rerun Node lulus 134/134. Syntax versi akhir `desktop-row-actions.py`,
  `desktop-keyboard.py`, dan `test_desktop_row_actions.py` lulus melalui `compile`
  tanpa eksekusi entry point; ini bukan pemeriksaan tipe/lint. Whitespace ketiga
  berkas dan dokumen ini bersih. Shell agen sempat gagal spawn dengan error 5;
  tes dijalankan melalui terminal Kybern, bukan dianggap lulus saat spawn gagal.
- `git diff --check` lulus dengan peringatan LF/CRLF. Pemeriksaan cached tetap
  menemukan whitespace lama baris 21 pada dua lisensi Nunito Sans; staging/lisensi
  tidak diubah. Format `views.rs`, `focus.rs`, dan `tests/row_interactions.rs` lulus.
  Pemeriksaan format Rust yang diperluas belum bersih pada blok tes
  `bridge.rs` dan tombol pengaturan torrent `dialogs.rs`. Keduanya sudah ada sebelum
  kelanjutan ini dan tidak diformat ulang agar perubahan lokal sebelumnya utuh.
- Baseline tanpa launch kemudian dijalankan ulang melalui terminal Kybern:
  `%LOCALAPPDATA%/Temp/opencode/rdlm-row-qa-_u9s8oxt/report.json`. Empat pemeriksaan
  terang pada 1100 lulus (resize, menu konteks, Escape/fokus, fokus menu keyboard),
  lalu timeout saat menunggu pesan file hilang setelah klik ganda. Screenshot
  menunjukkan baris `missing.txt` masih fokus tanpa pesan error. Tidak tercatat
  foreground asing; cleanup normal, exit 0, tanpa terminasi paksa. Penyebab klik
  belum dipastikan; hasil ini bukan baseline 58/58 baru yang lulus.
- Delivery gate belum selesai: R-35 masih menunggu baseline resize/click-through
  native akhir. Folder/teks tema gelap kini terbukti pada putaran terarah, tetapi
  riwayat keyboard 222, row tanpa launch 58, dan E2E browser 81 tidak menggantikan
  kegagalan baseline terbaru atau membuktikan seluruh kontrol telah lulus.
  Arah visual tetap Clay Presisi B, Nunito Sans, peach/toska, dengan
  ENERGY 2 / RHYTHM 1 / MOTION 1; kelanjutan ini tidak mengubah desain UI.
- Diagnosis lanjutan mereproduksi timeout yang sama pada
  `%LOCALAPPDATA%/Temp/opencode/rdlm-row-qa-4_o6gux4/report.json` dan
  `%LOCALAPPDATA%/Temp/opencode/rdlm-row-qa-9x4u890d/report.json` setelah runner
  menunggu menu keyboard hilang dan fokus baris kembali. Menunggu menu belum
  memperbaiki gejala. Putaran kedua menyimpan screenshot sebelum klik dan teks
  kontrol QA saat gagal; instrumentasi ini masih dipertahankan untuk diagnosis.
- Pemeriksaan sumber pywinauto menunjukkan klik ganda mengirim dua pasangan
  tekan/lepas tanpa jeda antar pasangan. Regresi Rust baru
  `completed_double_click_in_one_frame_opens_once` lulus: empat event tombol
  dalam satu frame menghasilkan tepat satu `OpenFile`. Ini belum membuktikan
  penyebab kegagalan native; kode perilaku aplikasi belum diubah pada langkah ini.
- Probe berikutnya memakai trace pointer opt-in `RDLM_QA_ROW_TRACE` pada proses
  QA. Build debug berhasil, tetapi putaran
  `%LOCALAPPDATA%/Temp/opencode/rdlm-row-qa-lg45k5ie/report.json` berhenti saat
  menunggu jendela aktif, sebelum input atau pemeriksaan pertama. Tidak ada
  bukti klik baru. Cleanup menghentikan proses QA normal, exit 0, tanpa
  terminasi paksa. Trace sementara belum dihapus karena diagnosis belum selesai.

### Penutupan diagnosis desktop, 21 November 2026

- Kegagalan baseline di atas teratasi pada runner: `move_mouse_input()` tanpa
  koordinat memindahkan cursor ke `(0,0)` layar, bukan tengah kontrol. Runner
  kini hover ke titik tengah kontrol dengan `absolute=True` sebelum menunggu
  geometri stabil. Guard foreground/containment tetap aktif, tanpa retry klik.
  Regresi mock memeriksa koordinat hover tersebut. Perilaku aplikasi tidak
  diubah untuk menyembunyikan kegagalan. Trace Rust dan instrumentasi diagnosis
  tambahan telah dihapus.
- Baseline akhir tanpa trace lulus **66/66**, dua tema, ukuran 1100/800/380,
  kembali 1100, dan maximize. Laporan:
  `%LOCALAPPDATA%/Temp/opencode/rdlm-row-qa-ad7tr1x3/report.json`.
  Klik ganda sebelum/sesudah menu dan Spasi mencapai validasi backend file
  hilang tanpa launch; menu klik kanan/Shift+F10, Escape/fokus, Detail, serta
  consent hapus entri/file lulus. Kedua proses QA berhenti normal, exit 0,
  tanpa terminasi paksa.
- Tindakan native akhir lulus **8/8** pada dua tema. Laporan:
  `%LOCALAPPDATA%/Temp/opencode/rdlm-row-qa-v0yhzrge/report.json`.
  Salin URL/lokasi menghasilkan nilai QA tepat; Explorer membuka folder QA
  tepat; klik ganda membuka teks Unicode QA di Notepad++. Clipboard awal tidak
  dibaca; dokumen editor dan folder Explorer QA dibiarkan terbuka. Cleanup kedua
  proses QA normal, exit 0, tanpa terminasi paksa.
- Build debug berhasil. Rust `app::tests` **86/86**, Python desktop guard/cleanup
  **22/22**, Node **134/134** lulus. Format terarah `views.rs`, `focus.rs`, dan
  `row_interactions.rs` lulus. Regresi Rust baru memverifikasi dua klik dalam
  satu frame mengirim tepat satu `OpenFile`.
- Pengguna mengonfirmasi capture browser kembali aman setelah reload ekstensi.
  Profil Chrome menunjuk folder sumber yang sedang diedit; tab error sebelumnya
  memakai format URL lama. Rule runtime lama tidak diperiksa langsung, sehingga
  campuran worker/rule lama tetap diagnosis, bukan fakta runtime terverifikasi.
- Gate interaksi perubahan desktop lulus dengan daftar aksi di atas. Bukti
  sebelumnya keyboard/zoom dan browser tetap bukti terpisah, bukan putaran baru.
  Ini bukan persetujuan publikasi, bukan installer baru, dan bukan klaim semua
  fitur aplikasi atau Opera telah diuji.

## Belum siap publikasi

Rilis lokal 0.2.28: fix penggantian file saat nama akhir baru diketahui lewat
Content-Disposition. Untuk Replace HTTP tanpa nama manual, probe menyelesaikan
nama akhir sebelum kebijakan konflik diterapkan, sehingga penggantian memakai
tujuan yang benar. Reproduksi fixture sebelumnya gagal dengan Nama server sudah
dipakai; sesudah fix lulus. Suite `download_engine` 24/24 lulus.

Kontrol pilihan diringkas menjadi dropdown Tindakan pilihan (N), berisi Lepas
pilihan, Tambahkan ke antrean, Jeda unduhan, dan Hapus pilihan. Kontrol global
bernama Antrean; saat antrean dijeda dengan isi tersimpan, menu menawarkan
Lanjutkan antrean dan footer menjelaskan jumlah menunggu. Aksi lanjut tetap di
menu global, bukan tombol footer tambahan, agar footer tidak kembali penuh.
GUI `app::tests` 90/90 lulus, termasuk pemisahan aksi pilihan dari aksi global.
QA native kedua tema 66/66 lulus pada `rdlm-row-qa-l3sru5lg`; screenshot gelap
1100 diperiksa, tetapi screenshot menu pilihan terbuka belum direkam.
Diff check kode terkait lulus dengan peringatan LF/CRLF saja.

Build release workspace dan Inno Setup berhasil. Pemeriksaan metadata empat EXE
oleh build script lulus untuk 0.2.28. Installer
`dist/RDLM-Setup-0.2.28.exe` berukuran 12.069.373 byte, SHA256
`5EF572DA70879050B3EC9B00AD1A920DB3227B6FF6E9E780BA1C4A18982A3D51`.
Installer 0.2.27 dihapus setelah build sukses. ZIP ekstensi 0.2.28 tetap draft.
Installer belum dipasang; tidak ada commit, push, atau publikasi.

Rilis lokal 0.2.27 berhasil dibuat setelah pengguna meminta koreksi dropdown
langsung dimasukkan ke installer terbaru. Paket ini memuat satu dropdown
Mulai antrean dengan pilihan Mulai antrean dan Jeda antrean, tanpa kontrol
Antrean terpisah. Versi disinkronkan melalui `installer/release-version.ps1`;
build release workspace dan compiler installer berhasil. Metadata empat EXE
terverifikasi 0.2.27, ProductName Reverse Download Manager.
`dist/RDLM-Setup-0.2.27.exe` berukuran 11.989.785 byte, SHA256
`08E1DA53FA4A62AF776B45BECA469D6954F194FF9D3A81CFC84585CE66837A64`.
Installer 0.2.26 dihapus oleh cleanup setelah build sukses.
`dist/RDLM-extension-0.2.27-draft.zip` berukuran 303.489 byte dan tetap draft
lokal. Regresi GUI koreksi dropdown sebelumnya lulus 89/89; QA native terbaru
belum terverifikasi karena timeout. Installer belum dipasang atau diuji sebagai
paket terpasang. Tidak ada commit, push, atau publikasi. Catatan 0.2.26 di bawah
merupakan riwayat sebelum paket koreksi 0.2.27 ini.

Koreksi setelah build 0.2.26: pengguna menegaskan bahwa Mulai antrean sendiri
harus menjadi dropdown, bukan tombol Mulai antrean ditambah dropdown Antrean.
Sumber debug kini hanya menampilkan dropdown Mulai antrean dengan pilihan
Mulai antrean dan Jeda antrean. Kedua pilihan menutup menu setelah mengirim
perintah. Regresi GUI 89/89 lulus dan build debug berhasil; diff check kode
terkait lulus dengan peringatan LF/CRLF saja. Pemanggilan QA native terbaru
mengalami timeout tanpa laporan terminal, sehingga tidak diklaim lulus dan
screenshot baru belum terverifikasi. Installer 0.2.26 masih memuat bentuk lama;
koreksi dropdown tunggal ini belum dipaketkan.

Rilis lokal 0.2.26 dibuat pada 21 November 2026 setelah pengguna menyetujui
visual revisi antrean dan meminta dilanjutkan. Versi dinaikkan memakai
`installer/release-version.ps1`; build release workspace dan Inno Setup 6.7.4
berhasil. Empat EXE (GUI, CLI, server, native host) memiliki ProductVersion
0.2.26 dan ProductName Reverse Download Manager.
`dist/RDLM-Setup-0.2.26.exe` berukuran 11.990.275 byte, SHA256
`BF3EF2A3EB20C750181BDCA26CBEA2B6A77B50CD2A1630553EC0737AD3A54B49`.
Cleanup setelah build sukses menghapus installer 0.2.25 saja.
`dist/RDLM-extension-0.2.26-draft.zip` berukuran 303.489 byte, masih paket draft
lokal, bukan paket toko teruji. Installer ini memuat revisi toolbar/footer dan
antrean yang dijelaskan di bawah. Belum dipasang atau diuji sebagai installer;
tidak ada commit, push, atau publikasi. Catatan penilaian visual yang masih
ditunggu di bawah merupakan riwayat sebelum persetujuan dan build 0.2.26.

Revisi antrean 21 November 2026, setelah pengguna menyetujui alignment dasar:
`Atur batas antrean` dipindah ke bagian Antrean unduhan di Pengaturan;
Folder unduhan global dihapus, sedangkan Buka folder per item tetap tersedia.
Mulai antrean berada setelah Pilih HTTP/HLS pada jendela lebar, disertai dropdown
Antrean berisi Jeda antrean. Pada ruang sempit kelompok antrean turun satu baris.
Footer hanya menampilkan metadata dan status, tanpa tombol antrean/folder.

Verifikasi revisi ini: Rust `app::tests` 88/88 lulus dalam
`%LOCALAPPDATA%/Temp/opencode/rdlm-queue-final-tests.log`; tes unit runner
`test_desktop_row_actions.py` 17/17 lulus. `git diff --check` pada berkas GUI dan
runner yang disentuh lulus, dengan peringatan konversi LF/CRLF saja. Tidak ada
pemformatan ulang massal terhadap perubahan lama.

QA native dua tema 66/66 tercatat pada
`%LOCALAPPDATA%/Temp/opencode/rdlm-row-qa-t_064exk/report.json`.
Screenshot `light/layout-1100.png`, `dark/layout-1100.png`,
`light/layout-800.png`, dan `dark/layout-380.png` diperiksa. Screenshot sempit
diambil setelah fokus baris terakhir, bukan posisi scroll awal. Regresi Rust
`queue_dropdown_pauses_once_and_limits_live_in_settings` membuktikan dropdown
mengirim PauseQueue sekali dan Pengaturan membuka dialog batas sambil menutup
Pengaturan. Klik native khusus kedua kontrol baru belum diuji pada putaran ini.
Penilaian visual revisi antrean masih ditunggu; installer 0.2.25 belum memuatnya
dan installer pengganti belum dibuat.

Koreksi layout setelah kritik pengguna pada 21 November 2026 belum masuk
installer 0.2.25. Toolbar sebelumnya tetap memakai wrapping meskipun perhitungan
ruang menyatakan cukup; slot metadata footer juga menyusut mengikuti teks.
Sumber kini memakai baris toolbar tinggi 44 px tanpa wrap ketika cukup, lebar
kelompok navigasi eksplisit, dan slot metadata kiri berlebar tetap agar antrean
berada di ujung kanan. Regresi baru menuntut alignment kiri/kanan, satu baris,
dan batas tinggi toolbar; Rust `app::tests` lulus 87/87.

QA native sesudah koreksi lulus 66/66 dua tema pada laporan
`%LOCALAPPDATA%/Temp/opencode/rdlm-row-qa-fnst_q5d/report.json`.
Screenshot `light/layout-800.png`, `dark/layout-1100.png`, dan
`light/layout-380.png` diperiksa: layout lebar sejajar kiri/kanan; pada 380
metadata dan tombol footer membungkus karena ruang terbatas. Screenshot diambil
setelah fokus ke baris terakhir, sehingga viewport sempit dapat menggulir toolbar
keluar dari pandangan; ini bukan screenshot posisi scroll awal. Pemeriksaan zoom
pada putaran ini berupa regresi Rust, bukan screenshot native zoom baru.
Penilaian visual pengguna masih ditunggu; jangan mengklaim installer 0.2.25
memuat koreksi ini atau membuat installer pengganti sebelum penilaian tersebut.

Rilis lokal 0.2.25 dibangun pada 21 November 2026 melalui
`installer/release-version.ps1` dan `installer/build.ps1`, memakai Inno Setup
6.7.4 yang sudah tersedia pada folder compiler QA. Build release dan validasi
metadata empat EXE lulus. Installer `dist/RDLM-Setup-0.2.25.exe` berhasil dibuat;
`clean-dist.ps1` kemudian menghapus hanya installer lama 0.2.24 yang memenuhi
pola/versi. ZIP `dist/RDLM-extension-0.2.25-draft.zip` juga dibuat. Installer belum
dijalankan, ZIP belum diuji sebagai paket terpasang, dan tidak ada publikasi toko.

- Nama penerbit, kontak dukungan, visibilitas, dan wilayah belum ditentukan.
- Kebijakan privasi publik belum tersedia; perlu URL aktif sebelum pengajuan.
- Screenshot toko harus berasal dari build akhir yang diuji, bukan mock API.
- Ikon paket yang dirujuk manifest terverifikasi berukuran 16, 32, 48, dan 128 pixel.
- Akun dan listing Chrome Web Store, Edge Add-ons, serta Opera Add-ons belum dibuat.
- ID produksi dan URL listing di installer/browser-stores.json sengaja kosong.
- Brave memakai listing Chrome Web Store. QA Brave 157.0.8103.79 berhasil melalui registry Chrome HKCU, memakai nama host QA unik yang dibersihkan setelah uji. Native host Opera belum diverifikasi.
- Task installer toko dinonaktifkan sampai listing produksi dan pengujian tersedia.
- Penawaran registry eksternal Chrome/Edge belum diaktifkan. Tidak ada force-install atau perubahan profil.

## Bukti pengujian lokal 2026-11-17

Hasil lama Chromium 153 dan fixture 33.792 byte tidak menjadi bukti putaran terbaru.
Semua perintah di bawah dijalankan dari folder `rust`.

### Build dan regresi otomatis

- `cargo test --workspace`: 140 tes lulus, termasuk 74 tes GUI.
- `cargo build --workspace` dan `cargo build --release --workspace`: berhasil pada versi 0.2.21.
- `installer/release-version.ps1 -Check`: Cargo, manifest ekstensi, dan sumber installer sinkron.
- Keempat EXE release (`rdlm-gui`, `rdlm`, `rdlm-server`, `rdlm-native-host`) memiliki FileVersion dan ProductVersion 0.2.21 serta ProductName Reverse Download Manager.
- `node --test browser-extension/*.test.cjs qa/*.test.cjs`: 110 tes lulus. Tes Chrome memakai halaman ekstensi nyata, tetapi native API dan sebagian batas izin dimock; ini bukan bukti prompt izin browser nyata.
- Putaran akhir sempat 109/110 karena tes Chrome menganggap panggilan native pertama selalu `add`; pemeriksaan status paralel memakai payload `null`. Regresi kini memaksakan `status` sebelum dua `add` dan memeriksa kiriman menurut jenis aksi, dengan jumlah kiriman serta header tetap divalidasi. Kasus deterministik gagal sebelum patch, lalu suite penuh lulus 110/110.
- `python -m unittest discover -s qa -p 'test_*.py' -v`: 14 tes lulus. Lima mencakup detector visibilitas/ownership; sembilan menguji cleanup headed tanpa input desktop atau registrasi host nyata.
- Lima regresi cleanup terlebih dahulu gagal pada implementasi lama. Patch mencatat kegagalan registry, browser, driver, exit, dan server tanpa melewatkan langkah cleanup berikutnya; kegagalan menulis laporan tetap dilaporkan melalui stdout.
- Migrasi mempertahankan daftar situs lama dan pilihan nonaktif. Pengguna lama memilih akses global secara eksplisit; izin lama tidak otomatis memperluas penangkapan. Aktivasi satu situs tidak menyalakan kembali global yang dimatikan, dan perubahan setelan diproses berurutan.

### Native Windows: 222 pemeriksaan lulus

Runner: `qa/desktop-keyboard.py`. Laporan: `%LOCALAPPDATA%/Temp/opencode/rdlm-keyboard-qa-65_hn3tb/report.json`.

- Tema terang dan gelap, masing-masing pada `wide`, `narrow`, dan `zoom200`; DPI 120. Rasio tinggi kontrol pada zoom200 terukur 2.0.
- Tab/Shift+Tab mengikuti kelompok visual. Pilihan Urutkan/Filter menutup popup dan mengembalikan fokus; Escape menutup dialog serta memulihkan pembuka.
- Simpan pengaturan benar-benar mengubah berkas konfigurasi QA; Tutup catatan menghapus catatan.
- Satu siklus Tab pada setiap reflow melewati Mulai antrean yang nonaktif. Jeda membuat Mulai aktif; Mulai memulihkan status berjalan.
- 48 pemeriksaan pixel menunjukkan tepi atas dan bawah cincin fokus pada kontrol yang diperiksa. Detector yang sama memberi `{top:true,bottom:false}` pada screenshot Simpan lama dan `{top:true,bottom:true}` pada screenshot baru.
- Detector memeriksa bagian tengah tepi atas/bawah, bukan seluruh sisi kontrol. Suite ini belum merupakan click-through mouse seluruh kontrol.

### Headless: persetujuan UI ke host dan engine nyata

Runner: `qa/browser-capture-e2e.py`. Putaran release terbaru dijalankan dengan `--bin target/release --browsers chrome edge brave`.
Laporan release: `%LOCALAPPDATA%/Temp/opencode/rdlm-approval-ui-qa-ofj9rkz4/report.json`.
Laporan debug sebelumnya: `%LOCALAPPDATA%/Temp/opencode/rdlm-approval-ui-qa-lcprpm9e/report.json`.

| Browser | Versi | Hasil |
| --- | --- | --- |
| Chrome | 154.0.8037.93 | 15/15 |
| Edge | 157.0.4341.60 | 15/15 |
| Brave | 157.0.8103.79 | 15/15 |

- Profil, konfigurasi, folder, dan nama host QA terpisah. Headless memakai EXE dari `target/release` dengan lingkungan konfigurasi QA, bukan salinan biner per-run. Host QA dibersihkan dan engine dihentikan pada ketiga browser.
- Klik tautan membuka persetujuan sebelum native delivery. Folder tidak valid memblokir kiriman; nama/folder terpilih dan klik ganda menghasilkan satu file dengan isi tepat 514.052 byte.
- Penggantian tanpa consent terpisah tidak mengubah file; penomoran benturan mempertahankan file awal. Penggantian yang disetujui hanya menyentuh file QA.
- Batal menutup persetujuan tanpa unduhan. Fallback browser menyelesaikan satu file tepat tanpa recapture atau native send.
- Global mati bertahan setelah reload popup dan restart worker. Kiriman manual serta callback menu konteks membuka persetujuan tanpa menyalakan global; hanya klik persetujuan yang mengirim file.
- Worker yang dihentikan memulihkan persetujuan tertunda. Host native yang sengaja hilang menghasilkan error nyata, memblokir resend setelah reload, dan menyediakan satu pemulihan browser eksplisit.
- Batasan: unpacked QA, fixture origin Drive terkontrol, bukan akun Drive nyata atau pemasangan toko. Menu konteks memakai callback nyata, bukan klik menu shell. Izin global nyata, picker Windows, dan wake aplikasi tertutup tidak diuji headless (`RDLM_NO_WAKE=1`).
- Chromium putaran terbaru gagal sebelum pemeriksaan karena executable Playwright `chromium-1255/chrome-win64/chrome.exe` belum tersedia. Opera tidak terdeteksi; tidak ada hasil runtime/native Opera.
- Pembaruan: prerequisite Chromium dipulihkan lewat `python -m playwright install chromium`. Chromium 159.0.8154.6 kemudian lulus 15/15 dengan `--bin target/release --browsers chromium`; laporan `rdlm-approval-ui-qa-9jc_s62v/report.json` di direktori QA yang sama. File 514.052 byte, tanpa page errors, host QA terhapus dan engine berhenti. Kegagalan executable di atas adalah riwayat, bukan penghalang terbaru. Opera tetap belum diverifikasi.

### Headed: prompt, picker, dan wake nyata lulus

Hasil terbaru menggantikan keterbatasan headed pada riwayat di bawah:

| Browser | Versi | Hasil | Folder laporan di `%LOCALAPPDATA%/Temp/opencode/` |
| --- | --- | --- | --- |
| Chrome | 154.0.8037.93 | 6/6 | `rdlm-headed-qa-l_7605nm` |
| Edge | 157.0.4341.60 | 6/6 | `rdlm-headed-qa-lu5tj_mu` |
| Brave | 157.0.8103.79 | 6/6 | `rdlm-headed-qa-2op8o5u6` |

- Perintah: `python qa/browser-headed-e2e.py --browser <browser> --exclusive-desktop --cookie-first`.
- Setiap putaran membuktikan status pasif tanpa wake; penolakan permintaan host/cookie HTTPS nyata tanpa kiriman/wake; tangkapan HTTP membuka persetujuan tanpa wake; pembatalan picker mempertahankan folder ketikan; pemilihan `Downloads` dalam tree picker memperbarui tujuan tanpa kiriman/wake; persetujuan membangunkan GUI salinan QA dan menghasilkan tepat 514.052 byte, satu kiriman.
- Pemilihan `Downloads` hanya memverifikasi hasil picker. Sebelum pengiriman, folder diganti ke `picker-choice` dalam direktori QA; tidak ada file ditulis ke Downloads pribadi. Belum membuktikan pengiriman langsung ke folder yang dipilih picker.
- Cleanup otomatis ketiga putaran selesai: host QA terhapus, perintah exit berkode 0, marker port aplikasi hilang, tanpa `cleanup_errors`. Penghapusan `context.close()` sebelum cleanup menyelesaikan hang jalur sukses; cleanup menghentikan aplikasi sebelum browser/driver.
- Putaran Chrome terpisah `rdlm-headed-qa-5kn8wxbx` memakai `--skip-cookie-denial`: 7/7, termasuk tolak/izinkan global nyata serta picker/wake. Cookie sengaja dilewati dalam putaran itu, bukan diluluskan.
- Akar kegagalan cookie lama adalah urutan QA: akses global pernah disetujui sebelum meminta host HTTPS. Dokumentasi Chrome menyatakan permintaan izin yang dihapus biasanya diberikan kembali tanpa prompt; prompt muncul hanya jika warning baru diperlukan. Lihat [Permissions API](https://developer.chrome.com/docs/extensions/reference/api/permissions). Uji penolakan sekarang dilakukan sebelum persetujuan global pada profil baru, bukan dengan mengandalkan `permissions.remove()` untuk menghapus riwayat consent.
- Batasan tetap: unpacked QA, bukan pemasangan toko; host HTTPS `.invalid` untuk penolakan, bukan transfer HTTPS terautentikasi; biner debug disalin per-run. Click-through seluruh kontrol native belum selesai. Suite Python terbaru 16/16.

#### Riwayat diagnosis headed (bukan status terbaru)

Pembaruan lanjutan: Chrome membuktikan tiga pemeriksaan pada laporan `%LOCALAPPDATA%/Temp/opencode/rdlm-headed-qa-nq3ptel1/report.json`: status pasif tanpa wake, penolakan global tanpa akses luas, serta pemberian global tanpa wake/kiriman. Prompt nyata memakai tombol `Deny`, bukan `Cancel`; aktivasi baru berhasil setelah jeda 1,5 detik. Regresi label ditambahkan; suite Python menjadi 15/15.

Uji cookie belum lulus: setelah klik persetujuan HTTPS, prompt tambahan tidak ditemukan dan GUI QA terbangun dengan unduhan `archive.zip` gagal. Putaran `%LOCALAPPDATA%/Temp/opencode/rdlm-headed-qa-0zuujasv` mengulangi gejala meski izin host global dicabut lebih dulu. Jangan menganggap permintaan API cookie pasti menampilkan prompt browser. Cleanup tertahan saat GUI QA masih hidup; perintah `rdlm.exe exit` dengan `RDLM_CONFIG_DIR` putaran masing-masing membebaskan cleanup. Penyebab consent/prompt dan urutan cleanup masih perlu diselesaikan; bukan bukti rilis siap.

Urutan cleanup kemudian diubah agar exit aplikasi QA mendahului penutupan browser/driver; regresi urutan lulus, total suite Python 16/16. Ini belum membuktikan perbaikan hang secara headed saat GUI hidup. Opsi `--skip-cookie-denial` mengisolasi jalur HTTP picker/wake dan mencatat bahwa cookie dilewati, bukan diluluskan. Percobaan opsi ini (`rdlm-headed-qa-m6mbnlsi`) dihentikan guard saat membuka popup karena foreground PID 23276 di luar browser QA PID 2680; tidak ada pemeriksaan selesai, host QA terhapus dan marker aplikasi tidak ada. Tidak ada input lanjutan setelah fokus asing terdeteksi.

Runner: `qa/browser-headed-e2e.py`. Laporan terbaru: `%LOCALAPPDATA%/Temp/opencode/rdlm-headed-qa-mheozo5i/report.json`.
Laporan sebelumnya: `%LOCALAPPDATA%/Temp/opencode/rdlm-headed-qa-v7nab3ke/report.json`.

- Chrome 154.0.8037.93 membuktikan status popup tidak membangunkan RDLM tertutup.
- Setelah izin eksklusif diberikan lagi, putaran terbaru juga berhenti sesudah satu pemeriksaan: foreground menjadi Kybern (PID 15796), bukan browser QA (PID 23396). Inventaris proses mengonfirmasi PID 15796 sebagai `Kybern GPUIX.exe`; penyebab perpindahan fokus belum diketahui. Putaran sebelumnya berhenti dengan browser QA PID 33348.
- Runner menghentikan input; tidak merebut fokus atau mengambil screenshot aplikasi lain. Host QA dibersihkan; marker port aplikasi QA tidak ada setelah cleanup. Ketiadaan marker bukan inventaris seluruh proses aplikasi.
- Prompt global, penolakan izin cookie HTTPS, picker Windows, dan wake melalui klik persetujuan belum berhasil diverifikasi. Jangan menyebutnya lulus berdasarkan kode runner.
- Runner baru mencakup pembatalan picker dan folder yang diketik setelahnya. Pemilihan folder di dalam picker belum diimplementasikan atau dibuktikan.
- Patch cleanup kini sudah dijalankan headed pada jalur penghentian guard: laporan tersimpan, `qa_host_removed:true`, `isolated_app_stopped:true`, tanpa `cleanup_errors`. Jalur cleanup ketika aplikasi benar-benar terbangun belum tercakup putaran ini. Penggunaan desktop QA telah dihentikan; putaran berikutnya memerlukan izin eksklusif baru.
- Pemeriksaan terpisah sesudah cleanup mengonfirmasi key host unik putaran terbaru dan `config/app.port` tidak ada. Inventaris `Win32_Process` tidak menemukan proses dengan `ExecutablePath` di folder `bin` QA putaran ini; ini tidak membuktikan keadaan proses yang path-nya tidak dapat dibaca.

### Verifikasi akhir draft

- Syntax Python: sembilan berkas `qa/*.py` berhasil diparse. Ini bukan pemeriksaan tipe atau lint Python.
- `rustfmt --check` terarah pada `views.rs`, `focus.rs`, `dialogs.rs`, dan `tests/accessibility.rs`: lulus.
- `git diff --check`: lulus; Git hanya memperingatkan konversi LF/CRLF.
- `git diff --cached --check` menemukan whitespace akhir baris 21 pada dua salinan lisensi `branding/fonts/OFL-NunitoSans.txt` dan `browser-extension/fonts/OFL-NunitoSans.txt` yang sudah staged. Berkas lisensi dan staging sebelumnya tidak diubah; hasil unstaged tidak berarti seluruh index bersih.
- Cakupan persen tes tidak diukur. Build, unit, dan headless hijau bukan pengganti delivery gate produksi: click-through penuh dan headed masih belum selesai.

## Penghalang distribusi produksi (masih berlaku)

- Selesaikan click-through seluruh kontrol native pada tema/layout yang didukung, pengiriman langsung ke folder pilihan picker, dan bukti transfer HTTPS terautentikasi. Prompt penolakan host/cookie, pemilihan picker, serta wake telah lulus pada Chrome/Edge/Brave debug terisolasi; ini belum bukti distribusi produksi.
- Sediakan listing resmi, akun penerbit, ID produksi, URL privasi publik, dan verifikasi distribusi browser. Instalasi produksi tidak boleh bergantung pada Developer mode, Load unpacked, salin ID, atau registrasi host manual.
- Pertahankan Opera sebagai belum diverifikasi sampai browser dan jalur native yang didukung tersedia. Firefox di luar cakupan.
- Jangan bump versi atau menyatakan rilis siap hanya karena unit/headless hijau. Pengajuan toko memerlukan persetujuan pengguna terpisah; jangan commit atau push.

## Riwayat paket draft 2026-11-17

Gunakan installer/package-extension.ps1 untuk ZIP lokal. Skrip tidak mengunggah paket.
Versi manifest masih versi dasar; sebelum rilis gunakan installer/release-version.ps1 untuk menyinkronkan semua artefak.

- ZIP: `dist/RDLM-extension-global-draft-2026-11-17.zip`, 301.645 byte, 23 entri. Nama entri, CRC, dan SHA-256 tiap entri cocok dengan sumber packaging; tidak ada entri duplikat. Manifest 0.2.21.
  SHA-256 paket: `1011efee93223e25fa0114f6213044afa4ac412707888b43b6e98501defaf144`.
- Installer draft: `dist/RDLM-Setup-global-draft-2026-11-17.exe`, 8.880.585 byte, ProductVersion 0.2.21. Kompilasi Inno Setup 6.7.4 berhasil memakai override `/F` dan `/O`; installer ini belum dijalankan atau diuji install/uninstall.
  SHA-256 installer: `f0e6ecca9545755141a4155f0bda4d7cc59184ced507b6f38eef13c5cd3ebe5d`.
- `dist/RDLM-Setup-0.2.21.exe` dipertahankan. Draft tidak menjalankan `installer/build.ps1` atau `installer/clean-dist.ps1`, tidak menimpa installer rilis, dan belum dipublikasikan.
- Hapus installer rilis RDLM bernomor versi lebih lama hanya setelah rilis baru sukses. Pertahankan konfigurasi, registrasi aplikasi lain, serta perubahan lokal sebelumnya.
# Perubahan branding RDM

Nama manifest draft menjadi `RDM - Reverse Download Manager`. Gambar popup dan
materi listing masih perlu diperbarui serta ditinjau sebelum publikasi. Perubahan
ini belum diterbitkan; izin dan identitas native host tidak diubah.
