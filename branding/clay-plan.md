# Rencana clay RDLM, 2026-11-14

## Google Drive Save As, 0.2.15

- Screenshot pengguna memperlihatkan drive.usercontent.google.com masuk capture
  setelah Chrome memulai unduhan. Pencegatan cPanel sebelumnya tidak mencakup
  endpoint Drive tanpa ekstensi file.
- Tambah drive-download.js MAIN hook untuk iframe.src, iframe.setAttribute src,
  dan window.open. Batasi sumber drive.google.com HTTPS dan endpoint /download
  drive.usercontent.google.com atau /uc?export=download, dengan id, tanpa
  kredensial/port. ISOLATED bridge memvalidasi URL lagi; hanya membuka persetujuan.
- Link endpoint Drive juga dicegat sebelum navigasi. Host Drive diminta di
  manifest; onInstalled mendaftarkan penangkap awal. Reload tab Drive lama wajib.
- 72 tes JavaScript/Chrome/installer lulus, termasuk tiga regresi Drive dan
  Chrome runtime halaman Drive sintetis dengan iframe tertunda: persetujuan
  terbuka, nol request endpoint. Native browser dimock; bukan uji akun Drive asli.
- Build workspace release dan ISCC sukses. Empat EXE/Cargo/manifest/installer
  sinkron 0.2.15. Installer lama dibersihkan setelah sukses.
- SHA256: 296E9CDA5D03D066ABBCA5DBE5F37D55089DF9B9BDF6B5148382DC4FC30DB773.
- Evaluasi: akurasi 4 (tes sintetis, belum akun asli), kelengkapan 4 (varian
  navigasi langsung/POST masih fallback), kejelasan 4 (langkah reload eksplisit),
  kesiapan 4 (installer siap, instalasi pengguna tidak diubah), ringkas 4.
  Rata-rata 4.0. Pemeriksaan pengguna pada file Drive asli tetap diperlukan.

## Perbaikan startup 0.2.14

- EXE terpasang di `D:\Software\RDLM` gagal kode 2 dengan pesan
  `another instance is running (lock "app.lock")`, tanpa proses RDLM hidup.
- Reproduksi terisolasi dengan marker app.lock kosong menghasilkan kegagalan
  sama. Cabang file lama mengambil OS lock, lalu mengambil lock kedua pada
  handle sama. Windows menolak penguncian kedua.
- `lock::acquire` mengambil lock tepat sekali pada jalur file baru maupun lama.
  Tes `stale_instance_lock_can_be_reacquired` gagal sebelum patch, lulus sesudah;
  lock instance hidup tetap ditolak, dan lock dapat dipakai ulang setelah exit.
- 95 tes Rust lulus. Release GUI berhasil membuka jendela dengan app.lock
  prabuat, lalu keluar RPC kode 0, stderr kosong. Probe terisolasi:
  `%LOCALAPPDATA%/Temp/opencode/rdlm-native-b-f6444207/`.
- Cargo, Cargo.lock, empat EXE, ekstensi dan installer sinkron 0.2.14.
  SHA256 installer: DDD449256D911641F23132AC3D45519FBF36DE1515A74EF678543B4DFDB5B67A.
  Installer 0.2.13 dibersihkan setelah kompilasi sukses. Instalasi pengguna dan
  database unduhan tidak diubah; pengguna perlu menjalankan installer baru.
- Evaluasi perbaikan: akurasi 4 (repro EXE terpasang dan tes red/green),
  kelengkapan 4 (belum instal ulang pada folder pengguna), kejelasan 4 (penyebab
  dan langkah upgrade terpisah), kesiapan 4 (installer siap), ringkas 4
  (catatan bukti terbatas startup). Rata-rata 4.0; verifikasi pascainstal tetap
  perlu dari pengguna.

Status: revisi kritik pengguna dipaketkan sebagai 0.2.13, gaya Clay Presisi dan
susunan B dipertahankan.

## Revisi kritik, 0.2.13

- Bilah status/API/Folder unduhan menampung tombol antrean supaya daftar tidak
  kehilangan ruang untuk panel kedua. Batas menjadi jendela tersendiri, dirender
  setelah panel utama agar tidak merusak alokasi footer. Tutup dan Escape bekerja.
- Catatan desktop dan popup hilang setelah lima detik. Tes desktop memeriksa
  batas waktu dan reset saat teks pesan berubah.
- Popup hanya memuat toggle situs, kirim manual, serta pilihan tema. Sesi HTTPS
  otomatis pada klik kirim/persetujuan, HTTP tanpa cookie. Izin Chrome dan
  persetujuan penggantian file tetap wajib. Cookie kosong bukan kegagalan URL publik.
- Capture default aktif; onInstalled memigrasikan nilai lama false ke true.
- Toggle aktif langsung memasang ISOLATED bridge dan MAIN hooks ke tab aktif
  yang host-nya diperiksa ulang. Registrasi document_start berlaku untuk navigasi
  selanjutnya. Toggle mati memerlukan reload untuk melepas hooks yang sudah ada.
- Pencegahan Save As berlaku pada link/iframe/cPanel yang didukung dan situs
  dengan izin. Fallback setelah onCreated tidak dapat meniadakan Save As Chrome;
  batas ini dijelaskan di README, bukan klaim semua jalur selesai.
- Verifikasi: 94 tes Rust lulus; 69 tes JavaScript/Chrome/installer lulus.
  Chrome membuktikan klik trusted dan iframe tertunda membuka persetujuan dengan
  nol request endpoint unduhan. Native pada browser dimock, cookie HttpOnly asli.
- Screenshot release `rdlm-native-b-c324bfc1` di folder Temp/opencode: batas utuh,
  footer tetap terlihat. Probe keluar kode 0, stderr kosong. Ukuran 380x480
  diverifikasi regresi headless untuk semua kontrol batas dan Escape.
- Delivery gate: fungsi PASS (tes antrean, Tutup/Escape, toggle, kirim HTTP/HTTPS);
  layout PASS (368px popup, batas desktop normal/sempit); tema PASS (screenshot
  terang/gelap, tes kontras palet); identitas PASS (logo/font/clay tetap, tanpa aset
  baru). ENERGY 2 / RHYTHM 2 / MOTION 1, sesuai arah desain B sebelumnya.
- Evaluasi: akurasi 4 (browser native dimock), kelengkapan 4 (Save As fallback
  tetap batas platform), kejelasan 4 (README merinci batas), kesiapan 4 (installer
  siap, install/uninstall instalasi pengguna tidak dijalankan), ringkas 4 (laporan
  memisahkan bukti dan batas). Rata-rata 4.0. Peningkatan utama: pengujian situs
  pengguna dan instalasi terisolasi; tidak mengklaim E2E penuh.

## Penerapan susunan B, 2026-11-14

### Hasil akhir paket 0.2.12

- Installer: `dist/RDLM-Setup-0.2.12.exe`, kompilasi ISCC berhasil.
  Cargo, Cargo.lock, empat EXE Windows, installer dan manifest ekstensi sinkron.
  Installer 0.2.11 dibersihkan melalui `clean-dist.ps1` setelah kompilasi sukses.
- SHA256: `E0007C8D9AF7A85B29ABA3AD818C60CB23D3609FCD6B734077F516E793B15199`.
- Workspace Rust: 92 tes lulus, termasuk 29 GUI/bridge/theme. JavaScript,
  runtime Chrome dan pemeriksaan installer: 68 tes lulus.
- Capture native diperbaiki memakai Win32 PrintWindow, bukan tangkapan layar
  desktop yang bisa tertutup aplikasi lain. Release 0.2.12 dijalankan melalui
  probe dengan konfigurasi terisolasi, keluar lewat RPC kode 0, stderr kosong.
- Screenshot debug final terang/gelap diperiksa pada
  `%LOCALAPPDATA%/Temp/opencode/rdlm-native-b-c83e98c1/`.
  Capture release tersedia pada `rdlm-native-b-1d954d13/` dalam folder sama.
- Scroll sempit memiliki regresi wheel, Home/End dan batas horizontal.
  Lebar grup Urutkan/Tindakan dikunci agar tidak menjadi teks vertikal;
  lebar row dihitung sebelum layout horizontal; panel antrean memakai susunan
  vertikal pada layar sempit. Screenshot native membuktikan kontrol antrean
  bawah dapat dicapai pada client 380 x 480 logical pixels.
- Click-through popup Chrome: tema light/dark/system, kedua details buka/tutup,
  capture on/off tersimpan, add/ping/early-enable/early-disable mengirim aksi
  sesuai handler, sesi HTTP ditolak. Batas native, permission prompt dan tab
  dimock untuk click-through ini; pengujian cookie Chrome memakai cookie asli.
- Tidak menjalankan install/uninstall terhadap instalasi pengguna. Klik tray
  via notification area dan ukuran popup toolbar Chrome asli belum terverifikasi;
  bukan klaim kelulusan E2E penuh. Paket siap dicoba, bukan bukti semua variasi OS.

- Desktop: filter horizontal, heading tabel tetap, cell dengan lebar terkunci,
  label heading rata kiri, kontrol antrean satu baris bila ruang cukup.
- Koreksi native: `allocate_ui_with_layout` tetap menyusut sesuai isi; setiap
  cell sekarang memakai `set_width`. Regresi memeriksa posisi nama/ukuran
  terhadap heading pada tema terang dan gelap, termasuk nama pendek/panjang.
- Ukuran sempit memakai scroll seluruh workspace agar filter tidak mengunci
  akses ke daftar dan antrean. Verifikasi visual scroll sempit belum tuntas.
- Popup: penangkap di depan, URL manual berikutnya, koneksi dilipat; lebar
  halaman ekstensi asli 368 px, scrollWidth 368 px. Tombol kirim berakhir pada
  557.34 px dalam viewport 720 px. Bukan pengukuran popup toolbar Chrome asli.
- Tes: workspace Rust lulus; 28 tes GUI termasuk alignment B lulus; 68 tes
  JavaScript/Chrome/installer lulus. Native probe memakai konfigurasi unik dan
  RPC exit, keluar kode 0 tanpa stderr.
- Screenshot native sebelum pemadatan label terakhir menunjukkan kolom sejajar
  pada dua tema. Dua capture berikutnya tertutup aplikasi lain, tidak dipakai
  sebagai bukti kelulusan visual build terakhir.
- Gerbang rilis belum lolos: capture final native, scroll ukuran minimum,
  click-through seluruh kontrol, klik tray native dan install/uninstall penuh
  masih perlu verifikasi. Installer 0.2.11 tidak memuat perubahan B terbaru.
- Alasan: tabel datar memudahkan pemindaian; teal membedakan tindakan utama;
  Nunito Sans mempertahankan identitas lembut; clay hanya menaikkan panel
  antrean/penangkap, bukan setiap baris. ENERGY 2 / RHYTHM 1 / MOTION 1.

## Baseline

- Desktop egui: `crates/rdlm-gui/src/theme.rs`, `app/views.rs`, `app/dialogs.rs`.
- Tema desktop terang/gelap eksplisit, font Segoe UI. Sistem belum menjadi pilihan.
- Ekstensi: `browser-extension/popup.css`, `confirm.css`. Aksi persetujuan masih dalam alur dokumen.
- Installer: `installer/rdlm.iss`, wizard native Inno Setup.
- Logo tetap, tidak ditambah bayangan pada simbol.

## Keputusan pengguna

Seluruh permukaan termasuk installer. Clay seimbang, mineral putih kapur/arang
dengan teal. Toolbar atas, baris ringkas adaptif, prioritas pemindaian dan popup
minim scroll. Tema terang/gelap/sistem disimpan terpisah pada desktop dan ekstensi.
Font baru lembut dibandingkan sebelum dipilih. ENERGY 2 / RHYTHM 1 / MOTION 1.
Installer mengikuti batas native, tidak dijanjikan kesetaraan tema.

## Konsep

`clay-concepts.html`: A Clay Presisi (Nunito Sans), B Clay Lembut (Rubik).
Font remote hanya untuk preview. Produksi harus memakai font lokal dengan lisensi.
Sumber lisensi diperiksa: google/fonts, ofl/nunitosans/OFL.txt dan ofl/rubik/OFL.txt,
keduanya SIL OFL 1.1. Logo memakai aset asli. Semua data mockup berlabel simulasi.
Prototipe HTML bukan bukti kemampuan renderer egui atau hasil uji aplikasi native.

## Urutan setelah konsep disetujui

1. Perbarui interface.md dan guidelines.md menjadi sumber desain yang konsisten.
2. Kunci token warna, tipe, kedalaman, radius, spacing, fokus dan status.
3. Bundel font terpilih beserta lisensi; prototipe clay pada renderer egui.
4. Terapkan desktop: dasar tema, daftar, detail, dialog, pengaturan dan integrasi.
5. Terapkan popup ekstensi/persetujuan, tema, aksi tetap terlihat, error jelas.
6. Selaraskan installer, artwork menunggu persetujuan.
7. Verifikasi keyboard, kontras, layout, performa dan regresi unduhan.
8. Audit antislop after, temuan bernomor untuk persetujuan pengguna.
9. Sinkronkan versi dan build release setelah verifikasi; bersihkan installer lama
   hanya sesudah kompilasi berhasil.

## Target penerimaan

Desktop 1100x760 dan 380x480, popup 520x640, skala Windows 100/125/150/200%.
Nama panjang menjaga ekstensi. Aksi utama tetap terjangkau, tidak semua informasi
harus muat tanpa scroll. Kontras dihitung sebelum token dikunci. Status tidak
hanya warna. Gerak non-esensial menghormati reduced motion. Periksa idle repaint.
Regresi Drive/cPanel, sesi, acknowledgment, konflik nama, fallback Chrome wajib
lulus. Mesin HTTP/HLS dan registrasi host aplikasi lain tetap dipertahankan.

## Bukti tahap konsep

Preview HTML 728 px konsep A terang dan 390 px konsep B gelap: font termuat,
gambar tersedia, tidak ada overflow horizontal yang terdeteksi. Belum ada
click-through otomatis penuh, pengukuran kontras lengkap, atau verifikasi native.
Kontrol mockup memiliki handler simulasi; tidak menjalankan unduhan atau native host.
Pemilihan konsep bukan persetujuan rilis.

## Penerapan awal

Nunito Sans dan lisensi dibundel lokal pada desktop dan ekstensi. Tema desktop
sistem/terang/gelap, permukaan mineral, rounding dan shadow panel diterapkan.
Baris desktop lebar memisahkan kolom aksi; nama panjang dipotong di tengah
dengan ekstensi dipertahankan dan nama lengkap pada hover. Ekstensi mendapat token clay, tema tersimpan terpisah, dan area
aksi persetujuan di luar area isi yang scroll. 64 tes JS/Chrome lulus setelah
perubahan, termasuk penyimpanan tema ekstensi. Executable tes GUI yang ada:
23 lulus termasuk tes baru nama Unicode/ekstensi serta tema sistem/manual,
sehingga freshness terhadap perubahan terbaru terbukti. Workspace sebelumnya
84 tes lulus; dua tes GUI baru membawa total kandidat menjadi 86, belum semua
workspace diulang setelah edit baris. Chrome memverifikasi tiga aksi persetujuan
tetap dalam viewport 360x560 pada kedua tema saat opsi lanjutan terbuka.
Installer mendapat latar mineral tanpa artwork baru; Segoe UI native dipertahankan
karena font bundel belum terpasang saat wizard dibuka. Kompilasi installer,
validasi visual native, skala Windows dan audit menyeluruh belum selesai.
Tidak ada release baru.

## Pemeriksaan native 14 November 2026

Desktop debug dijalankan dengan `RDLM_CONFIG_DIR` sementara dan API nonaktif.
Dependensi QA dipasang pada virtual environment sementara, bukan Python global.
UI Automation membaca tombol, input, filter dan nama kontrol egui. Invoke native
mengubah terang ke gelap, membuka dialog tambah, dan Escape menutup dialog.
Proses keluar normal dengan kode 0, stderr kosong.

Screenshot native tersedia di direktori sementara `rdlm-native-clay-qa`:
`desktop-light.png`, `desktop-dark.png`, `dialog-dark.png`,
`desktop-narrow.png`, `dialog-narrow.png`. Skala monitor 125%; client sempit
475x600 piksel fisik setara 380x480 poin logis. Dialog sempit menampilkan
bagian atas form; aksi bawah perlu scroll sesuai rancangan dialog sebelumnya.
Header/footer menyita banyak tinggi pada ukuran minimum, sehingga kegunaan
daftar sempit perlu diperiksa lebih lanjut. Belum mengklaim kelulusan visual penuh.

Klik awal berbasis koordinat tidak andal karena occlusion jendela; bukti tema
dan dialog memakai UIA Invoke, bukan screenshot dari percobaan klik awal.
Skala 100/150/200%, daftar berisi unduhan, dan click-through lengkap belum
diverifikasi native. Audit antislop after serta release tetap tertunda.

## Pemeriksaan native lanjutan 14 November 2026

Daftar diisi empat item uji melalui `download_db/list` pada konfigurasi
sementara (dijeda, selesai HLS, gagal dengan token di error, antrean).
UIA membuktikan baris, jumlah filter (Semua 4), status, ukuran, dan pesan
gagal tanpa URL. Filter Gagal/Dijeda/Semua berfungsi lewat Invoke. Screenshot
baru: `rows-wide-scrolled.png` (kolom aksi kanan), `row-error-wide.png`,
`row-paused-wide.png`, `row-truncate.png` (900 px logis), `keyboard-focus.png`
(cincin fokus Tab pada Terbaru), `desktop-narrow.png` versi kompak.

Layout kompak: header memangkas margin ke 10, ikon 30, subjudul disembunyikan;
footer margin 8; heading hint disembunyikan dan jarak dirapatkan di bawah
500 px. Capture 380x480 logis menampilkan header 3 baris tombol dan konten
masih dapat digulir. Em dash audit: nol pada seluruh string UI; temuan lama
didaftarkan di `anti-slop/audit-001-2026-11-14.md`.

Pop up ekstensi: warisan `popup.css` menata warna pada `:root`, sehingga
clay token mengambil alih; aturan `body` baru menjadi penjaga permukaan dan
regresinya ada di `appearance.test.cjs`. Kontras token ekstensi diukur
WCAG: minimum light 6.11 (muted/canvas), minimum dark 7.39 (muted/card).

Judul desktop kini memakai instansi statis `NunitoSans-SemiBold.ttf`
(wght 600, 113 KB, dibuat dengan fonttools instancer) karena egui tidak
membaca sumbu variabel; `heading_font_renders_bolder_than_body` membuktikan
lebar glif berbeda. Capture native menunjukkan judul semibold. 86 tes
workspace Rust lulus serial, 24 tes GUI lulus, 65 tes JS/Chrome lulus.
Audit after menemukan 4 temuan bernomor menunggu persetujuan. Installer
belum dikompilasi; skala 100/150/200% dan click-through penuh belum native.
Tidak ada release baru; `0.2.10` tetap rilis terakhir.

## Perbaikan temuan audit, 14 November 2026

Temuan audit 1-3 diperbaiki berurutan; rincian dan bukti ada di
`anti-slop/audit-001-2026-11-14.md`.

Gulir keyboard: PageUp/PageDown/Home/End kini menggulir daftar unduhan.
State scroll ditulis sebelum layout dan dijepit terhadap tinggi konten frame
sebelumnya, sehingga tidak ada frame overshoot; Home/End hanya dijaga saat
kotak cari memegang fokus. Bar progres custom: track penuh dengan stroke
batas dan fill aksen; 0% membiarkan track kosong, bukan titik menyerupai
ujung slider. Em dash dibersihkan dari komentar `main.rs` dan judul
`guidelines.md`; temuan 4 (threshold kompak) sudah tercatat di interface.md.

Verifikasi: 89 tes workspace Rust lulus serial (26 GUI, termasuk dua tes
baru `page_keys_scroll_the_download_list` dan
`progress_fill_width_handles_empty_full_and_tiny_fractions`), 65 tes
JS/Chrome lulus, build debug sukses, dan probe native keluar kode 0 dengan
capture `keyboard-home.png`, `keyboard-pgdn.png`, `keyboard-end.png`.
Installer masih belum dikompilasi; tidak ada release baru.

## Integrasi Windows dan paket 0.2.11, 14 November 2026

Shortcut Daftarkan Chrome yang menunjuk executable sama dihapus dari installer;
upgrade menghapus shortcut lama. Tray memakai logo asli, menu buka/jeda/lanjut/keluar,
dan X menyembunyikan jendela tanpa menghentikan engine. Uninstaller bawaan Inno
Setup diberi shortcut eksplisit dan nama produk; sebelum penghapusan meminta
shutdown normal melalui `rdlm.exe exit`. Unduhan, konfigurasi, dan aplikasi lain tidak
masuk daftar penghapusan baru.

Build release 0.2.11 dan kompilasi Inno Setup sukses. Directive lama
WizardFontName tidak dikenali compiler 6.7.4, sehingga dihapus; font wizard
mengikuti bawaan native. Empat executable terverifikasi ProductVersion 0.2.11
dan ProductName Reverse Download Manager. Installer lama dibersihkan melalui
clean-dist.ps1 setelah kompilasi berhasil.

67 tes JS/Chrome/installer lulus. Suite Rust workspace selesai tanpa kegagalan,
dengan regresi baru pemetaan aksi tray ke perintah antrean dan shutdown.
Probe native membuktikan X menyembunyikan jendela dan RPC exit menutup instance
tersembunyi dengan kode 0. Area notifikasi tidak terekspos melalui UIA pada desktop
otomasi; klik tray/menu belum terverifikasi native. Siklus install/uninstall penuh
belum dijalankan agar instalasi pengguna tidak berubah tanpa pemeriksaan terisolasi.
