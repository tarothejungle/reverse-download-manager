# RDM - Reverse Download Manager

Aplikasi desktop dan mesin unduhan mandiri dalam Rust, dengan dukungan HTTP,
HLS, Torrent, dan integrasi browser. Android di luar cakupan.

Versi source: `0.2.55`. Installer Windows dibuat lokal ke folder `dist/`, yang
tidak disimpan di repositori.

## Kredit

RDM adalah proyek independen dan tidak berafiliasi dengan AB Download Manager.
Sebagian perilaku mesin unduhan dan protokol integrasinya mengacu pada
[proyek tersebut](https://github.com/amir1376/ab-download-manager) (Apache-2.0).
UI dan identitas RDM dikembangkan sendiri. RDM dilisensikan di bawah
[Apache-2.0](LICENSE).

Di halaman unduhan, **+ Tambah unduhan** menyediakan pilihan Torrent.
Jika ada Torrent tersimpan, **Lihat Torrent** mengarah ke daftarnya. Setelah
torrent selesai dan file dilepas, **Kelola** menyediakan **Buka file** dan
**Buka folder**. Seeding bersifat opt-in; **Pause dan simpan** menghentikan
sesi dan melepas file. Sesudah restart, **Verifikasi ulang offline** dapat
memeriksa file tanpa koneksi. Untuk melanjutkan transfer, berikan persetujuan
koneksi baru.

Ekstensi diperbarui terpisah dari installer desktop. Listing toko belum
tersedia. Lihat [verifikasi browser](browser-extension/README.md#verifikasi)
dan [handoff Torrent](crates/rdlm-torrent/HANDOFF.md).

### Riwayat 0.2.24

Installer 0.2.24 berhasil dikompilasi 2026-11-19, unsigned.
Verifikasi ekstraksi/integritas tanpa menjalankan installer lulus; tepat empat
EXE dan tiga file integrasi cocok hash source/build serta metadata 0.2.24.
Report temp opencode: `rdlm-installer-0.2.24-payload/report.json`.
Installer lama 0.2.23 dihapus setelah kompilasi sukses sesuai aturan proyek;
catatan QA 0.2.22 di bawah tetap bukti historis, bukan pengujian ulang torrent.

Fix 0.2.24: native host memeriksa kepemilikan lock OS, bukan keberadaan
`app.port`, sebelum membangunkan aplikasi pada kiriman yang disetujui.
Repro host terpasang 0.2.22 dengan port basi gagal sekitar 11 detik; host dan
server hasil ekstraksi installer 0.2.24 berhasil wake, menerima kiriman, dan
mengunduh fixture loopback empat byte tepat (`rdlm-stale-wake-u5fouuzi`).
Popup menampilkan progres sebelum permintaan izin Chrome serta peringatan
koneksi. Ukuran belum diketahui tidak menghalangi kiriman. Tes ekstensi
109/109 lulus; ZIP 0.2.24 berisi 23 file identik source. GUI auto-wake dan
unduhan Tailscale asli belum dibuktikan oleh tes loopback ini.
ZIP hasil ekstraksi dan payload installer 0.2.24 lulus 57/57 pemeriksaan E2E
Chrome/Edge/Brave, tanpa error tercatat (`rdlm-approval-ui-qa-u9e1wtcn/report.json`).
Termasuk cancel tanpa transfer, klik ganda kirim sekali, konflik nama,
fallback sekali, global off/restart worker, dan pemulihan host hilang.
Registrasi host QA dibersihkan dan ketiga engine terisolasi dihentikan.
Ini bukan pemasangan toko, pengujian dialog OS, atau Tailscale asli.

Regresi workspace 0.2.23: `cargo test --workspace --all-targets --locked --offline`
lulus 268/268, tanpa ignored. Ini menjalankan suite yang sudah ada, bukan
melanjutkan pengembangan atau QA desktop torrent yang ditahan.
Tes ekstensi Node 108/108 dan installer/integrasi 3/3 juga lulus.
ZIP ekstensi 0.2.23 yang diekstrak bersama biner release 0.2.23 lulus 57/57
pemeriksaan E2E Chrome/Edge/Brave, termasuk kiriman native sekali dan fallback.
Report temp opencode: `rdlm-approval-ui-qa-ccp_pgen/report.json`.
Opera tidak tersedia; Meridian asli dan dialog Save As OS belum diuji.

## Torrent pada installer lokal

Unduhan memiliki bagian HTTP/HLS dan Torrent terpisah. Pilih **Torrent** di
**+ Tambah unduhan** atau **Buka torrent** di **Pengaturan** untuk membuka
panel inspeksi, persetujuan jaringan, dan seleksi file serta folder.
Pilih **Kelola** pada baris Torrent untuk mengatur
transfer atau menjeda sesi. Seleksi massal dan antrean HTTP/HLS tidak mengendalikan
Torrent. Restart tetap offline sampai pengguna memberi persetujuan koneksi baru
dan memilih **Mulai / lanjutkan**.

Dari **Kelola**, pilih **Verifikasi ulang offline** untuk memeriksa file
terpilih tanpa koneksi BitTorrent. Jika semua potongan yang diperlukan cocok,
**Buka file** tersedia kembali. Jika data belum lengkap, RDM menunjukkan jumlah
byte terpilih yang cocok. File hilang, dipindah, atau terkunci dapat menyebabkan
verifikasi gagal. Pemeriksaan bisa dibatalkan dan tidak mengubah file atau checkpoint.

Pengiriman untuk ditinjau juga tersedia lewat `rdlm torrent <sumber>`, RPC
`submitTorrentForReview`, dan REST `POST /torrent-reviews`. REST selalu memerlukan
`X-API-Key`. Request hanya `{"source":"..."}`; receipt
`{"status":"pendingReview","networkStarted":false}` bukan ID transfer.
Submission memvalidasi sintaks tanpa membuka file, mengambil metadata, DNS,
atau memulai sesi torrent. Inbox satu slot tetap penuh sampai **Pakai/Buang**.
CLI membuat path relatif absolut secara leksikal dan tidak menyediakan opsi Start.
Native host dan ekstensi browser belum menyediakan jalur torrent.

Torrent baru menyimpan data file tak dipilih
di `.rdlm-piece-cache`, bukan path keluaran aslinya. Cache dibutuhkan untuk
hash/resume dan tidak boleh dihapus selama torrent akan dilanjutkan. Checkpoint
versi 2 memakai layout ini; versi 1 tetap memakai layout lama tanpa migrasi.
Seleksi folder grup tersedia, termasuk
subfolder dan status pilihan sebagian. Inspeksi dapat dibatalkan lalu dicoba
ulang; keluar dari aplikasi membatalkan inspeksi atau verifikasi offline sebelum
menunggu penyimpanan.
Transfer `.torrent` dan magnet dari peer publik, instalasi bersih 0.2.36,
serta upgrade 0.2.35 ke 0.2.36 lulus di Windows Sandbox. Karena uji itu dan
uji pemulihan penyimpanan lulus, label eksperimental dihapus pada 0.2.37. Asosiasi
`.torrent`/`magnet:` dan DHT belum tersedia. Lihat
[handoff Torrent](crates/rdlm-torrent/HANDOFF.md) untuk bukti uji.

## Cara menjalankan (panduan cepat)

Semua pekerjaan lewat **4 program** yang di-build ke `rust/target/debug/`
(atau `rust/target/release/` untuk build rilis):

| program | perannya |
|---|---|
| `rdlm-gui.exe` | **cara paling mudah** — membuka jendela aplikasi (daftar unduhan, dialog tambah, pengaturan) sekaligus meng-host semua mesin dan API |
| `rdlm-server.exe` | versi tanpa GUI — berjalan di latar belakang, mengunduh file, dan adalah pemilik daftar unduhan |
| `rdlm.exe` | "alat kendali"-nya — berbicara ke `rdlm-gui` **atau** `rdlm-server` yang sedang berjalan |
| `rdlm-native-host.exe` | host untuk ekstensi Chrome; normalnya tidak perlu dijalankan manual |

### Cara A — GUI (disarankan)

```powershell
cd rust
cargo build                 # cukup satu kali
.\target\debug\rdlm-gui.exe    # buka jendela Reverse Download Manager
```

Di jendela: **+ Tambah Unduhan** (tautan, nama, folder, langsung-mulai),
tombol **Mulai/Jeda/Hapus** per baris, **Pengaturan** (port API,
kunci/auth API, folder bawaan unduhan). CLI `rdlm.exe` tetap bisa dipakai
di terminal berdampingan — ia menemukan GUI lewat folder konfigurasi yang sama.

Panel **Antrean utama** mengatur mulai/jeda antrean, batas unduhan aktif, dan
koneksi bawaan. Antrean tersimpan menunggu **Mulai antrean** setelah restart.
Di **Detail unduhan**, pilih koneksi per-item setelah item dijeda dan worker
benar-benar berhenti. Pilihan berlaku pada job berikutnya, termasuk semua retry
dalam job itu.

```powershell
# Terminal pertama, dari rust/:
$env:RDLM_CONFIG_DIR = "D:\folder\bebas"
.\target\debug\rdlm-gui.exe
# Terminal kedua, juga dari rust/; env var tidak dibagikan otomatis antar terminal:
$env:RDLM_CONFIG_DIR = "D:\folder\bebas"
.\target\debug\rdlm.exe ping
.\target\debug\rdlm.exe add "https://…"
.\target\debug\rdlm.exe list
```

Tautan yang berakhiran `.m3u8` otomatis diperlakukan sebagai **HLS**:
segmen `.ts` diunduh (paralel), lalu digabung menjadi satu file tujuan.
Hanya playlist media tanpa enkripsi yang didukung.

### Cara B — server tanpa GUI

```powershell
# Jalankan server (di terminal tersendiri):
.\target\debug\rdlm-server.exe
# di terminal lain:
.\target\debug\rdlm.exe ping                 # true = server hidup
.\target\debug\rdlm.exe add "https://example.com/file.iso"
.\target\debug\rdlm.exe list                 # daftar unduhan beserta id-nya
.\target\debug\rdlm.exe resume <id>          # mulai / lanjutkan satu unduhan
.\target\debug\rdlm.exe pause <id>           # jeda satu unduhan
.\target\debug\rdlm.exe remove <id>          # hapus satu unduhan
.\target\debug\rdlm.exe exit                 # hentikan server dengan bersih
```

**Catatan penting: hanya satu instans RDM pada satu folder konfigurasi.**
GUI dan `rdlm-server` berbagi kunci instans-tunggal yang sama
(`app.lock`) — kalau salah satu sudah berjalan, yang lain keluar dengan
pesan. `rdlm.exe` (`ping`, `add`, `list`, `resume`, `pause`, `remove`,
`exit`) mengenali siapa pun yang sedang berjalan; `rdlm exit` menghentikan
GUI *maupun* server dengan bersih (jendela akan tertutup).

**Folder konfigurasi** — tempat penyimpanan pengaturan + database unduhan:

- bawaan: `%LOCALAPPDATA%\rdlm`
- bisa diganti untuk pengujian (inilah yang dipakai uji smoke):
  ```powershell
  $env:RDLM_CONFIG_DIR = "D:\folder\bebas"; .\target\debug\rdlm-server.exe
  ```
- isinya: `settings.json` (port + pengaturan api + `downloadDir` folder
  bawaan unduhan), `download_db\` (daftar unduhan), `Downloads\` (file
  hasil unduhan mendarat di sini secara bawaan), `app.lock`/`app.port`
  (penanda instans tunggal, dikelola otomatis — jangan diedit).

**Port integrasi:** RDM memakai loopback **15152**; port **15151** dicadangkan
untuk aplikasi lain dan tidak dipakai. Konfigurasi lama yang menyebut 15151 dinormalisasi saat dibaca.
Jika port pilihan sibuk atau ditolak Windows (misalnya `os error 10013`), RDM
mencoba port loopback bebas yang dipilih OS. Port aktual ditampilkan di GUI
dan RPC `getIntegrationPort`. Port pilihan dapat diubah lewat **Pengaturan**.
Jika fallback juga gagal, aplikasi melaporkan kegagalan integrasi; tidak perlu
menutup atau mengubah konfigurasi aplikasi lain. Native host menemukan RPC melalui
`app.port`, bukan lewat port HTTP tetap.

Yang penting diingat: unduhan hanya berjalan **selama salah satu program
utama masih hidup** (`rdlm-gui.exe` dengan jendelanya, atau
`rdlm-server.exe` tanpa jendela; hentikan dengan `rdlm exit` — Ctrl+C juga
bisa untuk versi server). Status unduhan dan daftarnya tetap tersimpan
di folder konfigurasi, jadi tidak hilang antar sesi.

## Struktur

### Riwayat desktop dan pemasangan (11 November 2026)

Hitungan uji dalam riwayat ini merujuk tahap masing-masing, bukan hasil
pengembangan terbaru di bagian [Status uji](#status-uji).

Konflik tujuan: tambah manual dari GUI membuka dialog ketika nama tujuan
sudah ada di disk atau daftar unduhan. Pilihan: salinan bernomor, lihat daftar,
buka folder, timpa dengan persetujuan penghapusan, atau batal. Penomoran
menjaga ekstensi dan memesan nama dari item yang belum mulai. Timpa menolak
item aktif; jeda dulu. Penghapusan menunggu worker berhenti sebelum menyentuh
file. Jendela auto-capture Chrome juga menyediakan pilihan konflik sebelum
kirim (bawaan salinan bernomor), timpa wajib checkbox konfirmasi.
Field opsional RDLM `conflictPolicy` pada kredensial RPC memakai `numbered`,
`replace`, atau bawaan reject; model wire lama tetap diterima. HTTP/CLI dan
kiriman manual ekstensi tetap reject jika tidak memilih kebijakan.
Pembaruan link/kredensial pada item lama tanpa menghapus progres belum tersedia.

Ekstensi mendapat **auto-capture opt-in** dengan izin downloads opsional dan
jendela persetujuan tersendiri: kirim ke RDLM, lanjut Chrome, atau batal.
Chrome dijeda, baru dibatalkan setelah native host mengakui kiriman. Tutup
jendela/timeout 5 menit melanjutkan Chrome. Nama file dapat diedit, ukuran
ditampilkan bila Chrome mengetahuinya, folder mengikuti pengaturan RDLM.
Lihat [panduan dan batas auto-capture](browser-extension/README.md).
**10 uji JavaScript lulus**, termasuk gagal host, gagal jendela, timeout dan
pencegahan kirim ganda. API Chrome dimock; pengujian Chrome end-to-end belum
dilakukan. Nonaktifkan auto-capture ekstensi lain saat mengaktifkan auto-capture RDLM.

Perbaikan tema terang: latar putih/hijau pucat, teks gelap, aksen semantik
khusus tema terang. Kontras teks semantik diuji minimal 4,5:1 pada tiga latar.
Tema gelap dipertahankan. Ini bukan audit aksesibilitas seluruh tampilan.

Perbaikan HTTP: respons HTML perantara/login ditolak untuk URL file, termasuk
redirect Google Drive ke accounts.google.com. HTML yang disengaja lewat URL
`.html`/`.htm` atau attachment tetap diizinkan di luar alur Drive. Penolakan
diterapkan pada probe dan transfer. Kesalahan HTTP tersimpan pada item dan
ditampilkan di kartu; HTML perantara langsung berstatus Gagal, bukan Selesai.
Popup Chrome punya opsi sesi Drive dengan izin cookie opsional; lihat
[panduan sesi](browser-extension/README.md). Kredensial header hanya dalam
memori, bukan database. Penyelesaian otomatis halaman konfirmasi/kuota Drive
belum tersedia. Pengguna telah mengonfirmasi unduhan Drive asli berhasil;
konfirmasi itu bukan pengujian otomatis semua alur Drive atau Chrome.

Verifikasi pembaruan ini: **29 uji Rust + 3 uji JavaScript lulus**; build release
dan installer berhasil. Uji mencakup HTML login, sesi probe/transfer, header
rahasia tidak tersimpan, pembatasan host sesi, dan kontras teks tema terang.

Registrasi Chrome tersedia langsung di sidebar **Integrasi Chrome**:
buka folder ekstensi, muat lewat `chrome://extensions`, tempel ID RDLM,
lalu klik **Daftarkan Chrome untuk akun Windows ini**. Hasil muncul di
bagian bawah aplikasi. Tidak perlu menu Start Windows atau PowerShell.
Registrasi hanya mengubah HKCU host `com.rdlm.native_host`, bukan host aplikasi lain.
Uji koneksi tetap melalui popup ekstensi; registrasi bukan bukti koneksi.

Penyempurnaan berikutnya: palet arang/toska/jingga, pemisahan navigasi
Pustaka/Aplikasi, filter gagal, coba ulang semua gagal, urutan terbaru/
terlama/nama/ukuran, progres selebar kartu, detail folder/URL, dan tema
tersimpan. **25 uji workspace lulus**, termasuk dua uji validasi ID Chrome.
Release dan installer dibangun ulang. GUI berhasil dibuka; pemeriksaan
visual terhalang tangkapan layar hitam pada sesi Windows. Chrome end-to-end
dan alur install/uninstall penuh belum diverifikasi.

- RDLM memakai port bawaan **15152**; port **15151** dicadangkan untuk aplikasi lain.
  Konfigurasi lama yang masih memakai 15151 dinormalisasi saat dibaca.
  Jika port pilihan sibuk/ditolak Windows, aplikasi memilih port loopback
  bebas otomatis. Port aktual terlihat di GUI/RPC; integrasi native Chrome
  tidak bergantung pada port HTTP tetap.
- UI: sidebar/filter status, pencarian nama/URL, kartu ringkasan,
  tema gelap/terang, mulai/jeda semua, buka folder, salin URL, dan
  konfirmasi hapus yang bisa dibatalkan. Perubahan folder bawaan
  membutuhkan buka ulang aplikasi; tema tersimpan antar sesi.
- Biner portable: `target/release/rdlm-gui.exe`. Installer dibuat lewat
  `powershell -File installer/build.ps1` dengan Inno Setup 6 terpasang;
  rilis terakhir `dist/RDLM-Setup-0.2.10.exe` (hasil verifikasi pada bagian Status uji).
  Installer per-user menyediakan
  shortcut Start/Desktop dan uninstaller. Data unduhan tidak dihapus
  oleh uninstaller. Build belum ditandatangani secara digital.
- Integrasi Chrome opt-in: lihat [panduan Chrome](browser-extension/README.md).
  Ekstensi dimuat melalui **Load unpacked**, lalu native host didaftarkan
  memakai ID ekstensi. Registrasi tidak mengubah host/ekstensi lain.
  Distribusi lewat Chrome Web Store belum tersedia.
- Verifikasi otomatis pembaruan: **83 uji workspace lulus**, termasuk
  port sibuk tetap bisa bind loopback dan port 15151 selalu dihindari.
  Pemeriksaan sintaks JavaScript ekstensi lulus.

| crate | peran | status |
|---|---|---|
| `rdlm-storage` | penyimpanan transaksional | tersedia, persistensi JSON |
| `rdlm-core` | mesin unduhan HTTP/multi-part + HLS `.ts` | tersedia, termasuk recovery dan antrean bersama |
| `rdlm-server` | HTTP API integrasi + RPC instans tunggal + host native-messaging + CLI | tersedia, memakai engine bersama |
| `rdlm-gui` | aplikasi desktop `egui/eframe` | GUI dasar tersedia; desain dan uji visual belum selesai |

Biner (di `rust/target/{debug,release}/`):

| biner | peran |
|---|---|
| `rdlm-gui.exe` | aplikasi desktop: jendela daftar unduhan + dialog tambah + pengaturan; meng-host mesin + HTTP API integrasi + RPC instans tunggal |
| `rdlm-server.exe` | instans tanpa GUI: mesin + HTTP API integrasi + RPC instans tunggal; berhenti pada Ctrl+C atau `rdlm exit` |
| `rdlm.exe` | klien CLI lewat RPC instans tunggal (`ping`, `list`, `add`, `start`, `pause`, `resume`, `remove`, `exit`) |
| `rdlm-native-host.exe` | host native-messaging untuk ekstensi peramban (JSON berbingkai 4-byte LE di stdio); membangunkan instans yang belum berjalan — memilih `rdlm-gui.exe` bila ada, bila tidak `rdlm-server.exe` |

## Protokol integrasi

- HTTP loopback (bawaan `127.0.0.1:15152`, dengan fallback port bebas, `apiEnabled=true`,
  `apiAuthEnabled=false` secara bawaan; kunci API 24 karakter alfanumerik
  dibuat saat run pertama): `POST /add` (amplop `{items, options}` **atau**
  fallback array polos dari versi lama), `GET /queues`, `POST /ping`,
  `POST /start-headless-download` (selalu dicek kuncinya, bahkan saat auth
  dimatikan). Header auth: `X-API-Key`. Tidak berizin → `401` dengan body kosong.
- Instans tunggal: `<dir_konfig>/app.lock` (file kunci eksklusif) +
  `<dir_konfig>/app.port` (port RPC, dihapus saat keluar).
- RPC instans tunggal di `ws://127.0.0.1:<port>/single-instance`.
  Protokolnya JSON polos `{id, method, params}` →
  `{id, result|error}` dengan metode (`isReady`,
  `exit`, `getIntegrationPort` (-1 nonaktif / -2 tidak diketahui),
  `showUserThatAppIsRunning`, `addDownloadByGui`, `addDownload`,
  `pauseDownload`, `resumeDownload`, `removeDownload`, `showDownload`,
  `listQueues`; `watchDownload` mengembalikan error — alur push
  membutuhkan GUI).
- Native messaging: prefiks panjang 4-byte dalam **urutan bawaan** (LE) +
  JSON UTF-8 dengan amplop `{id: "B_*"|"N_*", content: {action, isError,
  payload}}`; `ping` → `"true"`, `add` → diparse sebagai amplop `/add` dan
  diteruskan lewat RPC; error membawa payload `{"errorType", "message"}`.
- Konfigurasi: `RDLM_CONFIG_DIR` mengganti direktorinya (bawaan
  `%LOCALAPPDATA%\rdlm`); pengaturan tersimpan di `settings.json` dengan
  field `apiEnabled`, `port`, `apiAuthEnabled`, `apiKey`, dan `downloadDir`
  (folder bawaan unduhan; kosong/null → `<dir_konfig>/Downloads`).

### Perilaku saat ini

- Kredensial bertipe HLS (`"type": "hls"`) dipetakan ke mesin HLS;
  hanya playlist media tanpa enkripsi dengan segmen `.ts` yang didukung
  (lihat bagian HLS di bawah). Playlist master (multi-varian) belum
  diekspansi.
- `GET /queues` dan RPC `listQueues` mengembalikan antrean utama
  (`id: 1`, `name: "Antrean utama"`). Semua pintu masuk memakai admission
  FIFO dan batas aktif bersama di engine.
- `showDownload` dengan `ids` kosong menampilkan **semua** item
  (CLI `list` membutuhkan daftar penuh).
- `addDownloadByGui` menambah secara headless (tanpa membuka dialog) —
  dialog tambah di GUI sudah ada, tetapi pintu integrasi tetap
  headless seperti Milestone 2.
- Host native meneruskan ke instans yang berjalan, ATAU membangunkan
  aplikasi di latar belakang (`RDLM_NO_WAKE=1` menonaktifkan
  fitur wake). Wake memilih `rdlm-gui.exe` lebih dulu, jatuh ke `rdlm-server.exe` bila tidak ada.

## Semantik mesin

Milestone 1 (mesin HTTP multi-part):

- Probe dengan `GET` + `Range: bytes=0-255`, bukan `HEAD`. Resume hanya bila probe menjawab `206` dengan
  total `Content-Range` yang bisa diparse — `Accept-Ranges` saja tidak
  dipercaya.
- Satu file tujuan; setiap part menulis pada offset masing-masing. Ukuran yang diketahui melakukan pra-alokasi
  (atribut sparse di Windows, hole `ftruncate` selain itu); ukuran yang
  tidak diketahui memotong (truncate) lalu mengalir hingga EOF.
- Dua tingkat percobaan ulang: percobaan per-part (bawaan 10, jarak 1s,
  penghitung direset saat data pertama diterima) lalu percobaan tingkat
  job (bawaan aplikasi 3, jarak 3s). Di RDLM, percobaan yang habis berakhir pada status `Error`
  yang dipersistenkan; jeda atau pembatalan eksplisit tetap `Paused`.
- Validasi resume: perubahan ETag atau ukuran mereset part; server yang
  kehilangan dukungan range di tengah unduhan multi-part juga mereset.
- Pemecahan part awal dilakukan sebelum transfer agar koneksi paralel benar-benar
  terpakai bila ukuran dan dukungan range diketahui. Pemecahan dinamis:
  slot yang selesai memecah part menganggur
  terbesar yang tersisa, tidak pernah melewati batas bawah `min_part_size`
  (bawaan 512 KiB; boleh 1 KiB..2 GiB). Part yang
  *sedang berjalan* tidak diperkecil agar penulisan konkuren tetap terisolasi.
- Recovery memvalidasi ukuran dan ETag sebelum menyimpan metadata baru. ETag
  yang menghilang, ukuran berubah, atau dukungan range hilang mereset part.
  Output yang hilang atau terpotong tidak dianggap selesai hanya karena part
  tersimpan berstatus selesai; byte yang dibutuhkan diunduh ulang.
- Persistensi: file JSON per-item/per-part, tulis ke-temp + replace atomik,
  penghitung `last_id.txt`, status
  runtime-saja diturunkan menjadi `Paused` saat boot.
- Dukungan ekstensi belum-selesai (`.rdlm`) + rename saat selesai.

Milestone 4 (mesin HLS):

- Playlist media diambil sekali saat item belum punya segmen tersimpan;
  resume memakai daftar segmen yang sudah dipersistenkan (tidak mengambil
  ulang playlist).
- Gerbang tipe konten: `application/x-mpegurl` atau
  `application/vnd.apple.mpegurl` (perbandingan prefiks, abaikan
  kapitalisasi); bila tidak cocok, body tetap diterima hanya jika
  `Content-Length <= 2 MiB`. Playlist tanpa segmen, segmen pertama yang
  bukan `.ts`, dan `#EXT-X-KEY` dengan `METHOD != NONE` ditolak sebagai
  tidak didukung (setelah percobaan ulang habis: `Error`).
- Segmen diunduh paralel sesuai jumlah koneksi item/bawaan, berurutan
  indeks, masing-masing ke `<db_root>/<id>/<segmentIndex>` (file selalu
  ditulis ulang dari byte 0; `current` hanya runtime). Segmen selesai bertahan saat jeda selama file
  sementaranya masih ada; file hilang diunduh ulang.
- Setelah semua segmen selesai, file digabung berurutan indeks ke file
  tujuan (menghormati ekstensi `.rdlm`), folder sementara dibersihkan,
  lalu ukuran item diisi dari hasil gabungan. `duration` = jumlah
  `#EXTINF`. Ukuran tidak diketahui selama pengunduhan.
- Percobaan ulang dua tingkat memakai knob yang sama dengan HTTP
  (`part_max_tries`/`part_try_delay`, lalu `max_retries`/`job_retry_delay`);
  habis menghasilkan `Error`; pembatalan menghasilkan `Paused`. Header item
  diteruskan ke permintaan playlist, tetapi
  tidak ke permintaan segmen.

Batasan yang disengaja, untuk ditinjau ulang:

- Belum ada mulai terjadwal, pembatas kecepatan, pengaturan per-host,
  proxy, penanganan challenge basic-auth, atau UI kustomisasi User-Agent.
  HLS dibatasi pada playlist media `.ts` tanpa enkripsi; pemilihan varian
  playlist master belum ada.
- Hanya memecah part yang menganggur (lihat di atas); kegagalan probe
  belum ditampilkan sebagai jenis error berbeda untuk UI.

## Build / uji

```powershell
cargo build --workspace             # dari dalam rust/
cargo test --workspace              # server uji lokal, port loopback efemeral
cargo fmt --all -- --check
```

Membutuhkan toolchain Rust yang bekerja; target Windows GNU
(`x86_64-pc-windows-gnu`) sudah sepenuhnya cukup (tanpa Visual Studio —
MSVC Build Tools tidak ada di mesin pengembang ini).

Catatan toolchain windows-gnu (mesin pengembang): penanganan response-file
milik rustc memecah argumen linker setiap kali *path apa pun* yang terlihat
oleh linker mengandung spasi, jadi home toolchain dan toolchain MinGW
keduanya harus tinggal di direktori tanpa spasi. Setup yang saat ini
berfungsi: `RUSTUP_HOME=C:\rust-home\rustup`, `CARGO_HOME=C:\rust-home\cargo`,
MinGW-w64 (WinLibs UCRT) di `C:\rust-home\mingw64`, semuanya di PATH user
(`RUSTUP_HOME`/`CARGO_HOME` adalah env var user yang persisten).

## Status uji

### Installer lokal 0.2.22, 2026-11-19

- Versi Cargo, ekstensi, empat EXE dan installer sinkron. Build release workspace
  serta Inno Setup lulus (`rdlm-build-0.2.22.log` di temp opencode). Sesuai aturan
  proyek, installer versi 0.2.21 dihapus setelah kompilasi sukses; kedua draft
  2026-11-17 tetap disimpan. Installer berukuran 11.982.601 byte, belum ditandatangani.
- `cargo test --workspace --all-targets --locked --offline` setelah kenaikan versi:
  **268/268**, tanpa ignored (`rdlm-workspace-0.2.22.log`). Suite Python **30/30**;
  regresi ekstensi/installer **107/107**, termasuk fixture registrasi dengan root
  HKCU QA tersendiri, bukan registrasi browser produksi.
- `qa/installer-payload.ps1` memakai innounp 2.71.3 untuk memeriksa integritas dan
  mengekstrak arsip tanpa menjalankan installer. Keempat EXE serta tiga file
  integrasi cocok SHA-256 dengan build release/source; metadata EXE cocok 0.2.22.
  Oracle sengaja diuji dengan installer lama dan baseline CLI yang diubah satu
  byte: keduanya ditolak. Bukti: `rdlm-installer-0.2.22-payload/report.json`,
  `rdlm-installer-0.2.22-version-negative/report.json` dan
  `rdlm-installer-0.2.22-hash-negative/verification/report.json` di temp opencode.
- Native host, CLI dan server **hasil ekstraksi installer** lulus transfer sesi
  HTTP loopback 524.288 byte, Cookie/Referer pada probe dan transfer, nama dari
  server, salinan bernomor, reject conflict, nama pilihan pengguna, serta penolakan
  HTML login tanpa sesi (`rdlm-payload-session-0.2.22.log`). Ini bukan tes browser
  atau login HTTPS situs nyata.
- `cargo fmt --all -- --check` masih melaporkan perbedaan format pada source GUI
  yang sudah ada. Tidak ada reformat massal atau perubahan perilaku untuk menutup
  laporan tersebut. Kompilasi skrip Python/PowerShell lulus; coverage persen
  dan audit keamanan produksi tidak diukur pada putaran packaging ini.
- Instalasi/uninstall Windows, association torrent/magnet dan registrasi browser
  produksi tidak dijalankan. Paket ini tidak mengklaim integrasi toko sudah siap:
  katalog Chrome/Edge/Brave/Opera masih kosong. Pada 0.2.22, Torrent masih
  berlabel eksperimental.

### Source build 0.2.21, 2026-11-18

- `cargo check --workspace --all-targets --locked --offline`: lulus.
- `cargo test --workspace --all-targets --locked --offline`: **268/268**,
  tanpa ignored: core 51, GUI 136, server 32, storage 1, torrent 48.
- Fixture server memakai counter atomik selain timestamp agar tes paralel
  Windows tidak berbagi DB/port. Suite review ingress lulus 30 run beruntun.
  Socket tracker fixture GUI diubah eksplisit ke blocking sebelum read timeout.
- Cache v2 menolak file hilang atau pengganti berukuran sama tanpa menimpanya.
  Regresi multifile v1 memastikan layout lama tetap utuh tanpa migrasi ke v2.
- Rehash cache v2 lintas proses diuji dengan merusak byte file terpilih dan
  cache tanpa mengganti identitas/ukuran: proses baru memulihkan dalam status
  paused dan belum lengkap, lalu Start eksplisit memperbaiki byte lewat peer
  loopback. Path file tak dipilih tetap tidak dibuat.
- Tes baru membunuh proses transfer multifile setelah progress parsial nyata,
  lalu restore checkpoint awal di proses baru: paused selama 300 ms, Start
  eksplisit, byte terpilih cocok dan path file tak dipilih tidak dibuat.
  Tes terfokus lulus lima run beruntun. Bug cache 0 byte pada receipt awal
  diperbaiki dengan menetapkan panjang seluruh file non-padding saat init baru;
  verifikasi identitas/ukuran pada restore tetap ketat. Ini bukan kill tepat
  saat syscall checkpoint atau simulasi kehilangan daya.
- `python -m unittest discover -s qa -p 'test_*.py'`: **22/22**.
- `cargo build -p rdlm-gui -p rdlm-server --bins --locked --offline`: lulus;
  executable debug tersedia di `target/debug`, tanpa membuat installer.
- Regresi folder memeriksa batas komponen (`data` bukan `database`), subfolder,
  status sebagian dan kontrol disabled saat busy. Matriks keyboard metadata
  mencakup kontrol folder baru. Worker nyata membatalkan inspeksi magnet setelah
  request tracker loopback, memastikan koneksi ditutup, tanpa metadata/payload,
  dan menerima retry berikutnya tanpa restart worker.
- Timeout magnet 60 detik diuji dengan durasi nyata pada worker dan tracker
  loopback diam: error timeout, koneksi ditutup, tanpa payload, retry diterima.
  Panel egui dengan worker nyata juga menguji cancel serta exit saat tracker
  sudah menerima request, lalu inspeksi file lokal sukses setelah cancel.
  Ini tes tanpa desktop, bukan QA window native.
- Panel egui dan worker nyata juga lulus alur magnet sukses pada kedua tema:
  tanpa consent tidak menghubungi tracker; consent, inspeksi, seleksi, Add paused,
  Start, byte terpilih cocok, exit, lalu restart Saved/offline. Seeder/tracker
  hanya loopback. Ini bukan QA jendela native terbaru.
- Enam regresi HTTPS memakai server TLS loopback sungguhan dan builder client
  produksi dengan CA khusus hanya pada tes: consent sebelum koneksi, token query
  sampai parser torrent tanpa payload, penolakan root/hostname salah, redirect
  HTTPS/HTTP, batas respons biasa/chunked 16 MiB, login/error, dan redaksi token.
  Body yang berhenti diuji dengan deadline total 30 detik nyata. Tes TLS dan
  redirect sengaja dibuat merah dengan melonggarkan masing-masing policy,
  kemudian policy dipulihkan dan keenam tes lulus. Tidak ada trust store atau
  profil browser yang diubah. Ini bukan login situs atau forwarding cookie
  browser, bukan alur HTTPS panel native, dan bukan verifikasi situs nyata.
- Regresi GUI memeriksa Tab/Shift+Tab kedua daftar sebelum seluruh footer,
  mode tabel/kartu, dua tema, lima viewport termasuk zoom 200%, containment
  fokus dan tinggi kontrol minimum 44 px. Footer 380 px memang membungkus:
  Mulai/Jeda/Atur batas berada sebelum Folder unduhan secara visual.
- RPC loopback nyata menguji submission review dan `exit`; inbox ditutup dan
  GUI menahan viewport Close sampai acknowledgment `ExitReady`. Worker torrent
  pada tes ini dimock; tes worker/backend terpisah bukan RPC-to-disk E2E.
- Tidak ada input desktop, packaging, publikasi, perubahan versi, atau
  penghapusan installer pada putaran ini. QA desktop historis tidak diulang
  dan bukan bukti installer draft berisi perubahan terbaru.

### Percobaan awal QA native 0.2.21, 2026-11-19

- Build ulang `cargo build --workspace --bins --locked --offline` dan fixture
  `cargo build -p rdlm-torrent --example local_fixture --locked --offline`: lulus.
- Oracle multifile `qa/torrent-native.py` diselaraskan dengan cache v2: skipped
  output harus tidak ada, cache dan tiga entri receipt harus berukuran tepat, seleksi
  tetap sama pada setiap checkpoint. Enam regresi oracle ditambahkan; suite
  Python lengkap lulus **28/28**, kompilasi tiga skrip Python juga lulus.
- Pada tiga percobaan awal belum ada run native yang lulus. Percobaan multifile pertama berhenti
  karena runner memberi consent sebelum mengetik sumber, padahal edit sumber
  memang mereset consent (`rdlm-torrent-native-60ib47qq/report.json`). Runner
  kini memeriksa reset dan meminta consent baru setelah sumber diisi/dipilih.
- Percobaan kedua belum membuka panel lewat klik
  (`rdlm-torrent-native-u1i6f75i/report.json`); aktivasi opener diganti Enter.
  Verifikasi perubahan runner belum selesai: percobaan ketiga berhenti sebelum
  pemeriksaan pertama karena foreground bukan jendela fixture
  (`rdlm-torrent-native-braimnmf/report.json`). Semua artefak berada di temp
  opencode. Tidak ada input atau perebutan fokus setelah guard gagal.
- Saat itu seluruh batch native ditahan, termasuk kontrol dua tema, picker, exit/retry,
  kill/restore dan matriks keyboard/layout. Proses RDLM pengguna PID 21112 tetap
  terbuka; proses fixture dibersihkan. Untuk melanjutkan perlu izin desktop
  eksklusif baru. Tidak ada perubahan versi, packaging, instalasi, registrasi
  browser, publikasi, commit/push, atau penghapusan installer.

### QA native debug setelah izin desktop baru, 2026-11-19

- Delapan run `qa/torrent-native.py` lulus **117 pemeriksaan**: multifile,
  controls terang/gelap, picker file/folder, active-exit, exit-retry,
  interrupt-transfer, serta multifile + active-exit. Semua transfer hanya loopback.
- Selector Saved dipersempit ke `^Tersimpan, belum terhubung \| ` agar status
  daftar utama tidak dianggap baris panel. Dua regresi ditambahkan; suite Python
  lengkap kembali lulus **30/30**. Full workspace kembali lulus **268/268**,
  tanpa ignored (`rdlm-installer-readiness-full.log` di temp opencode).
- Multifile memverifikasi 262.144 + 196.613 byte terpilih, tidak adanya
  `nested/skip.bin`, cache/receipt 98.307 byte sejak awal, dan seleksi/layout
  checkpoint yang sama sampai shutdown. Controls membuktikan caps unduh
  32 KiB/s, unggah setelah restore 16 KiB/s, dua interval Pause/resume,
  seeding opt-in dan total unggah 262.144 byte. Restart selalu offline.
- Picker menguji cancel/pilih file dan folder. Exit/retry menguji error simpan
  dan retry; active-exit serta kill/restore menuntaskan byte yang cocok.
- Artefak di temp opencode: `rdlm-torrent-native-uh51sb6b`, `-qnbvjgkq`,
  `-gjdusigj`, `-b2k_smc1`, `-8fnmdcl8`, `-jkzql4bq`, `-tn2of5ij`, `-dmhe7ya_`.
- Matriks keyboard/layout debug lulus **222 pemeriksaan**, tema terang/gelap
  pada wide, narrow 380 px dan zoom 200%. Tab/Shift+Tab, popup, Escape,
  simpan pengaturan, tutup catatan, antrean dan kedua sisi fokus terlukis
  diverifikasi (`rdlm-keyboard-qa-pofimpjo/report.json`). Label bulk runner
  diselaraskan dengan `Tindakan semua HTTP/HLS`.
- Ini bukti biner debug 0.2.21, bukan bukti payload installer 0.2.22.
  Tidak ada profil browser atau registrasi produksi yang diubah.

### Riwayat rilis dan QA sebelumnya

Rilis `0.2.10`: endpoint bernama `download` atau `uc` tidak lagi
dianggap nama file pada penangkapan awal. Jika anchor tidak membawa nama,
kolom nama tetap kosong dengan petunjuk otomatis dari server saat diunduh.
Ini mencegah nama endpoint menimpa `Content-Disposition` beserta ekstensi.
Nama yang diketik pengguna dan nama dari query file cPanel tetap dipertahankan.
Nama asli belum ditampilkan di popup sebelum persetujuan; tidak ada request
metadata baru yang memakai sesi tanpa persetujuan.

63 tes JS/Chrome lulus. Tes regresi mereproduksi nilai salah `download`
sebelum fix dan memastikan nama otomatis tidak menjadi override native.
Tes native memakai biner release `0.2.10`:
endpoint `/download?id=fixture&export=download` menghasilkan `app.zip`
dari server dengan isi 524288 byte cocok. Build dan dua tes E2E biner release
`0.2.10` berhasil, termasuk transfer Chrome/native/engine 262144 byte cocok.
Installer `dist/RDLM-Setup-0.2.10.exe`, 8249870 byte, SHA-256
`706ABB4225F9E0045038A3A39090141D9A032D3BA9347FED8BC831C07D8D758B`.
Installer `0.2.9` dihapus setelah kompilasi berhasil. Tes Rust tidak diulang.
Pengujian ulang nama file pada Drive asli tetap diperlukan.

Revisi `0.2.9`: penangkap awal kini mencakup anchor `download` HTTP/HTTPS
di dokumen iframe kosong same-origin (`about:blank` atau `about:srcdoc`).
Pola ini mengikuti sumber Drive yang diberikan pengguna: callback `load`
membuat anchor lalu memanggil `.click()`. Hook pemasangan iframe memasang
listener sebelum callback itu berjalan. Bridge MAIN hanya meminta popup;
pengiriman native tetap membutuhkan persetujuan pengguna. Iframe biasa,
URL dengan kredensial, `blob:`, dan klik dengan tombol modifier tidak diambil.

61 tes JS/Chrome lulus (60 unit dan satu runtime Chrome). Fixture pola Drive
membuka popup tanpa request endpoint file Chrome; regresi cPanel tetap lulus.
Ini reproduksi mekanisme, bukan verifikasi langsung akun Google Drive pengguna.
Build installer dan dua tes E2E biner release `0.2.9` berhasil. Transfer
Chrome/native/engine 262144 byte cocok; transfer sesi 524288 byte cocok,
termasuk nama server, konflik nama, dan penolakan HTML login.
Installer `dist/RDLM-Setup-0.2.9.exe`, 8246541 byte, SHA-256
`1A042A3AF2318F7B12496124480620C02B7454E37B72D156F70544B9CA110625`.
Installer `0.2.8` dihapus setelah kompilasi berhasil; hanya installer `0.2.9`
tersisa di dist. Tes Rust tidak diulang untuk perubahan ekstensi ini.

Setelah memperbarui ekstensi, aktifkan kembali penangkap awal di
`drive.google.com` agar daftar skrip MAIN terdaftar ikut diperbarui, lalu muat
ulang tab Drive. Reload ekstensi saja tidak memperbarui daftar skrip dinamis
yang sebelumnya sudah disimpan. Dukungan bukan universal: POST, iframe
cross-origin, dan pemicu skrip lain tetap dapat memakai fallback Chrome.

Revisi `0.2.8`: persetujuan awal dibuka sebagai popup 520 × 640 melalui
background, tidak lagi mengganti tab sumber. Popup ditutup setelah respons
sukses; pengiriman gagal atau belum pasti tetap terlihat. Tautan HTTP/HTTPS
dengan atribut `download` atau ekstensi file umum dapat ditangkap pada situs
sumber yang telah diberi izin, termasuk tujuan lintas host dan `_blank`.
Klasifikasi berdasarkan ekstensi bersifat heuristik: PDF dan media dapat
sebenarnya dimaksudkan untuk dilihat di browser. Matikan penangkap awal situs
tersebut jika perilaku ini tidak diinginkan. Tautan tanpa petunjuk file, POST,
blob, subframe, dan tombol skrip umum tidak dijamin tertangkap sebelum Save As;
auto-capture Chrome tetap jalur fallback untuk unduhan HTTP/HTTPS yang memenuhi
syarat. Bukan dukungan universal semua situs.

59 tes JS/Chrome lulus: popup terpisah, tab sumber tidak berubah, nol request
endpoint cPanel sebelum persetujuan, otomatis tutup setelah acknowledgment
native yang dimock, penolakan pengirim tanpa izin, dan tautan file lintas host.
Build installer dan dua tes E2E biner release `0.2.8` berhasil: arsip Chrome
ke native host ke engine 262144 byte cocok; transfer berautentikasi 524288 byte
cocok, termasuk nama server, konflik, dan penolakan HTML login. Popup pada
lebar 360 px tidak mengalami overflow horizontal dalam tema terang/gelap.
Installer `dist/RDLM-Setup-0.2.8.exe`, 8248993 byte, SHA-256
`2D13DB441D029C0E15670AC8FBBE480DB6FD1EC88074AE3300A34209ABB27E6E`.
Installer `0.2.7` dihapus setelah build baru berhasil. Tes Rust tidak diulang
untuk rilis ini; perubahan fungsi terbatas pada ekstensi dan tes JS/Chrome.
Referensi resmi melalui Context7: [windows](https://developer.chrome.com/docs/extensions/reference/api/windows),
[downloads](https://developer.chrome.com/docs/extensions/reference/api/downloads),
[permissions](https://developer.chrome.com/docs/extensions/reference/api/permissions),
[scripting](https://developer.chrome.com/docs/extensions/reference/api/scripting).

Rilis `0.2.7`: sumber cPanel yang diberikan pengguna menunjukkan
`downloadFile()` menambahkan iframe tersembunyi `download_box_*`, kemudian
mengisi `src` dengan endpoint unduhan. Hook lama hanya mencakup `window.open`.
Hook MAIN sekarang menahan setter `HTMLIFrameElement.src` untuk pola iframe
tersebut, hanya pada halaman filemanager HTTPS Jupiter/paper_lantern, dengan
gesture aktif dan endpoint unduhan origin/sesi sama. Navigasi iframe lain tetap
diteruskan. Pesan bridge tetap hanya membuka persetujuan, bukan mengizinkan
pengiriman native.

Regresi sebelum fix gagal karena `src` tetap terisi URL unduhan. Setelah fix,
54 tes unit JS dan 1 tes Chrome runtime lulus. Tes Chrome memakai halaman HTTPS
tiruan pada port 2083, klik tepercaya dan timer 100 ms seperti alur double-click
cPanel: script produksi MAIN dan ISOLATED membuka halaman persetujuan dengan
nol request ke endpoint unduhan sebelum persetujuan. Native API pada tes ini
dimock. Penutupan dialog Save As Windows dan situs cPanel pengguna belum diuji
langsung; script penangkapan awal harus aktif dan halaman dimuat ulang.

Build release dan installer berhasil. Dua tes E2E terhadap `target/release`
lulus: Chrome ke native host ke engine menghasilkan arsip 262144 byte yang
cocok; transfer native berautentikasi menghasilkan 524288 byte yang cocok,
mempertahankan nama server dan memeriksa konflik serta penolakan HTML login.
Seluruh 84 tes Rust lulus dengan `--test-threads=1`. Run paralel sebelumnya
gagal sekali pada tes GUI `add_input_downloads_through_real_bridge_and_engine`
ketika membaca file hasil; run tunggal dan suite serial lulus. Penyebab timing
tersebut belum ditentukan dan tidak diperbaiki dalam rilis ini.

Installer `dist/RDLM-Setup-0.2.7.exe`, 8248012 byte, SHA-256
`2329470AA9FBBBC4C2753E217428F1F28644F277F4FA640966C80C6BB851268E`.
`clean-dist.ps1` menghapus installer `0.2.6` setelah kompilasi installer baru
berhasil. Registrasi native host yang terpasang tidak diubah oleh tes QA.

Rilis `0.2.6`: perbaikan parsial alur Save As. Jika pengguna membatalkan
dialog Chrome (`interrupted`, `USER_CANCELED`), persetujuan RDLM tetap aktif
dan dapat mengirim URL ke engine sekali. Pilihan lanjut Chrome memulai salinan
baru hanya atas klik eksplisit. Unduhan yang dilanjutkan di luar persetujuan
tetap menonaktifkan persetujuan, mencegah transfer ganda.

Reproduksi sebelum perbaikan: tes `closing Chrome Save As` gagal dengan
`Unduhan tidak lagi dijeda`. Setelah perbaikan: 52 tes unit JS dan 3 tes
runtime Chrome/native lulus, native memakai `target/release`.
Pencegahan Save As cPanel pengguna BELUM berhasil: screenshot menunjukkan
jalur fallback masih aktif. Pemicu aktual perlu diperiksa; hook `window.open`
di `0.2.5` bukan bukti cakupan cPanel tersebut.
Installer `dist/RDLM-Setup-0.2.6.exe`, 8248763 byte, SHA-256
`0C030C09C897B43C094FEDC2C882C969D4BBEFCE6885C276A17F4BD7B790DA20`.

Rilis `0.2.5`: penangkapan awal cPanel untuk tautan endpoint download dan
`window.open` dari aksi pengguna aktif. Batas: HTTPS, halaman filemanager
Jupiter/paper_lantern, host dan cpsess yang sama, parameter `file` wajib.
POST, iframe, navigasi lewat `location`, dan tombol skrip lainnya tetap memakai
fallback Chrome; belum diverifikasi pada cPanel pengguna.

Aktifkan lewat popup ekstensi: penangkap tautan situs, izinkan akses situs,
lalu muat ulang halaman cPanel. Ini mendaftarkan content script ISOLATED dan
MAIN pada `document_start`. Pesan MAIN tidak bisa mengirim ke native host;
halaman persetujuan dan klik pengguna tetap wajib. Tidak mengubah pengaturan
Save As Chrome secara global. Pilihan lanjut Chrome baru memulai unduhan.

Verifikasi `0.2.5`: 50 tes unit JS dan 1 tes Chrome runtime lulus; registrasi
MAIN/document_start diperiksa di Chrome. Dua tes native/Chrome ke engine
lulus menggunakan `RDLM_QA_BIN=target/release`. Intersepsi `window.open` dan
penolakan host/sesi lain diuji dengan fixture VM, bukan cPanel pengguna.
Installer: `dist/RDLM-Setup-0.2.5.exe`, 8249142 byte.

Rilis `0.2.4` (2026-11-13) memperbaiki penyebab sebenarnya kegagalan sesi
cPanel: pola izin host yang dibawa ke Chrome mengandung port.

- `chrome.permissions.request({ origins: ['https://host:2083/*'] })` diterima
  dan tersimpan, tetapi Chrome mencocokkan host tanpa port. Akibatnya
  `chrome.cookies.getAll({ url })` mengembalikan daftar kosong walau cookie
  login ada, dan RDLM melaporkan "Cookie sesi ... tidak ditemukan".
- Dibuktikan dengan Chrome headless: pola `https://host/*` membaca cookie pada
  URL berport `2083`; pola `https://host:2083/*` mengembalikan kosong. Uji
  regresi menjaga kedua jalur.
- Kegagalan sebelum pengiriman (izin/cookie) kini ditandai `preSend` di
  `background.js`; `capture.js` mempertahankan fase `approval` sehingga tombol
  **Unduh lewat RDLM** bisa dicoba lagi setelah login/izin diperbaiki. Sebelumnya
  semua kegagalan dianggap "status kiriman belum pasti" dan tombol terkunci.

Perubahan `0.2.4`:
- Semua pola host untuk `cookies`, `scripting`, dan `permissions.request`
  memakai `protocol//hostname/*` tanpa port (`background.js`, `confirm.js`,
  `popup.js`, `early-capture.js`).
- Pesan cookie kosong menyebut host dan menyarankan login di Chrome serta izin
  host tanpa port.

Rilis `0.2.4`: `dist/RDLM-Setup-0.2.4.exe`, 8246935 byte, SHA-256
`2A862C5A41F37FA9D0BE461E6A08C86D8AEB1987BA4AAFF9BFF17F034D09880F`.
Verifikasi: 84 tes Rust lulus, `cargo fmt --all -- --check` lulus, **49/49 uji
JavaScript/runtime** lulus berurutan, termasuk Chrome headless yang membaca
cookie HttpOnly pada port `2083` dengan izin host tanpa port, serta alur Chrome
→ native → engine dan native sesi memakai `RDLM_QA_BIN=target/release`.
`clean-dist.ps1` menghapus `RDLM-Setup-0.2.3.exe`; `dist` hanya berisi `0.2.4`.

Rilis `0.2.3` (2026-11-13) memperbaiki alur sesi browser yang membuat unduhan
cPanel gagal berulang. Akar masalah dibuktikan dari data mesin, bukan tebakan:

- Semua item percobaan pengguna menyimpan `headers` kosong. Jalur capture
  Chrome selalu mengirim `Referer` saat opsi sesi aktif, jadi kosong berarti
  sesi tidak pernah aktif.
- Riwayat unduhan Chrome menunjukkan server yang sama mengirim
  `application/zip` berukuran `329661527` byte untuk URL itu, jadi tautan dan
  sesi browser valid.
- Opsi **Gunakan sesi browser untuk host unduhan** berada di dalam
  `<details>` "Opsi lanjutan" yang tertutup. Setiap percobaan berjalan tanpa
  cookie, lalu server membalas halaman login (HTML).

Perubahan `0.2.3`:
- Opsi sesi dipindah keluar dari bagian lanjutan sehingga terlihat langsung
  untuk URL HTTPS.
- Origin yang pernah disetujui diingat di `chrome.storage.local` dan opsi
  tercentang otomatis pada unduhan berikutnya dari origin yang sama.
- Jalur early-capture dan tautan `download` meneruskan halaman sumber sebagai
  `Referer` same-origin; popup meneruskan URL tab aktif. Sebelumnya hanya
  jalur `downloads.onCreated` yang membawa Referer.
- Penolakan halaman HTML menulis rincian aman ke `last_error`: status,
  content-type, jumlah cookie terkirim, ada/tidak Referer, dan penanda halaman
  (login cPanel / token tidak valid / diblokir / judul). Nilai cookie dan isi
  halaman tidak pernah disimpan.

Rilis `0.2.3` (2026-11-13): `installer/build.ps1` lulus pemeriksaan versi
sinkron (Cargo, EXE, installer, ekstensi), build `--release`, verifikasi
metadata `ProductVersion`/`ProductName` keempat EXE, dan Inno Setup. Artefak:
`dist/RDLM-Setup-0.2.3.exe`, 8245169 byte, SHA-256
`E282CE796BF97A177D3142876841909ADF6AF2C80953B5472544AEC02E855607`.
`clean-dist.ps1` menghapus `RDLM-Setup-0.2.2.exe` setelah rilis baru valid;
`dist` kini hanya berisi `0.2.3`.

Verifikasi rilis `0.2.3`: `cargo test --workspace` lulus **84 tes Rust**
(7 core unit, 24 engine HTTP, 5 HLS, 15 antrean, 21 GUI, 2 konfigurasi server,
9 integrasi server, 1 storage), `cargo fmt --all -- --check` lulus, dan
**45/45 uji JavaScript/runtime** lulus berurutan. Uji native serta alur
Chrome dijalankan ulang dengan `RDLM_QA_BIN=target/release`, sehingga bukti
berlaku untuk biner yang dipaketkan, bukan hanya build debug: nama `app.zip`
dari `Content-Disposition` (termasuk `filename*` UTF-8), konflik bernomor dan
tolak, nama pengguna, Referer same-origin dengan sesi, penolakan HTML login,
serta 262144 byte alur Chrome utuh.

Rilis `0.2.2`: `dist/RDLM-Setup-0.2.2.exe`, 8232530 byte, SHA-256
`2F5ABA48D4C89B2D16B8809F493366DA955C661F9F2C07447B791A2EEE8FCA66`.

Dua uji runtime tambahan tersedia di `qa/native-session.test.cjs` dan
`qa/chrome-session.test.cjs`. Jalankan setelah build:

```powershell
node --test --test-concurrency=1 browser-extension/background.test.cjs browser-extension/capture.test.cjs browser-extension/confirm.test.cjs browser-extension/early-capture.test.cjs browser-extension/direct-links.test.cjs qa/native-session.test.cjs qa/chrome-session.test.cjs qa/chrome-native-e2e.test.cjs
```

Hasil: 45/45 lulus pada eksekusi berurutan. Eksekusi paralel sebelumnya
mengalami timeout CDP; ini bukan bukti stabilitas pengujian paralel.
Kedua uji native menerima `RDLM_QA_BIN` untuk menunjuk `target/release`.
Uji Chrome memakai Chrome terpasang dengan profil sementara, salinan ekstensi
dan izin fixture saat pemasangan. Cookie HttpOnly/path berasal dari API Chrome
nyata, dengan host fiktif HTTPS port 2083. Izin prompt pengguna tidak diuji;
`sendNativeMessage` diganti perekam dalam worker uji, tanpa registrasi host.
Uji native terpisah menjalankan EXE host dan server nyata dengan config sementara,
framing stdio, RPC, dan server HTTP loopback. Cookie+Referer diwajibkan pada probe
GET range serta transfer; seluruh 524288 byte cocok. Kiriman tanpa sesi berakhir
Error dan tidak menghasilkan ZIP login. Profil dan config uji dibersihkan;
konfigurasi RDLM pengguna serta registrasi aplikasi lain tidak disentuh.

Catatan historis sebelum perbaikan penamaan: bila kiriman tidak membawa `suggestedName`,
endpoint `/download` masih memakai nama URL `download`, bukan Content-Disposition
server `app.zip`. Uji native lama memasok `suggestedName: app.zip`, sehingga
cacat penamaan header otomatis tidak terlihat. Itu bukan bukti penamaan server.
Alur Chrome dengan host terdaftar kini ada di `qa/chrome-native-e2e.test.cjs`
(lihat di bawah), tetapi akses hosting pengguna dan pencegahan Save As pada
tombol cPanel berbasis skrip tetap terbuka.

Perbaikan penamaan server: unduhan HTTP baru tanpa nama eksplisit menandai
resolusi nama untuk probe pertama, sebelum file atau bagian transfer dibuat.
`Content-Disposition` mendukung `filename` bertanda kutip dan `filename*`
UTF-8; nama melewati sanitasi tujuan Windows. Nama pengguna tetap prioritas.
Resolusi dan reservasi nama memakai lock penambahan bersama. Konflik memakai
salinan bernomor hanya bila kebijakan itu dipilih; kebijakan lain menolak
konflik nama server, tidak menghapus file yang belum dikonfirmasi sebagai target.
Unduhan lama dan byte resume tidak diganti namanya. Uji runtime native kini
tidak memasok `suggestedName` untuk kasus pertama, sehingga benar-benar
memeriksa nama `app.zip` dari server, konflik bernomor, serta nama pilihan pengguna.
Alur ujung-ke-ujung tunggal: `qa/chrome-native-e2e.test.cjs` memuat ekstensi
salinan di Chrome terpasang (profil sementara, manifest `key` agar ID
deterministik), mendaftarkan host QA bernama unik di HKCU hanya selama uji,
menjalankan `rdlm-native-host.exe` dan `rdlm-server.exe` nyata, lalu mengunduh
dari server loopback. Hasil: 262144 byte cocok di `Downloads/app.zip` dengan
nama dari `Content-Disposition`, dan `ping` native dijawab. Kunci registry QA
dihapus di cleanup; kunci `com.rdlm.native_host` dan milik aplikasi lain
tidak disentuh. Cookie sesi HTTPS tidak diuji dalam alur tunggal ini karena
server fixture memakai HTTP; jalur cookie tetap diuji terpisah.

Regresi tanpa nama kiriman gagal sebelum fix: payload selesai tetapi tersimpan
sebagai `download`. Sesudah fix, pengujian proses nyata mencocokkan file
`app.zip` dan `app (1).zip`, mempertahankan `pilihan-pengguna.zip`, menolak konflik
dengan kebijakan reject, dan tetap menolak halaman login tanpa sesi.
Verifikasi workspace setelah penambahan parser mencakup 83 tes Rust, termasuk
`server_content_disposition_name_is_resolved_before_creating_output` yang
membuktikan urutan resolusi, salinan bernomor, penolakan konflik, dan
prioritas nama pengguna tanpa browser.

Pembaruan 2026-11-13: opsi sesi browser tidak lagi dibatasi Google Drive.
URL HTTPS non-Google dapat memakai cookie setelah persetujuan pengguna dan
izin cookies serta origin tujuan. Lookup memakai URL file persis, cookie
partitioned dikecualikan, dan kiriman tanpa opsi sesi tidak membaca cookie.
HTTP dan URL berkredensial ditolak untuk sesi. Regresi pembatasan non-Google
dibuktikan gagal sebelum perbaikan, lalu lulus. Uji engine
`authenticated_file_download_uses_session_on_probe_and_transfer` juga lulus.
Pesan HTML sekarang menyebut kemungkinan halaman perantara, sesi tidak ikut,
atau URL kedaluwarsa, bukan selalu menyarankan Google Drive.
Ini menggantikan keterangan historis di bawah yang membatasi sesi ke Drive.
Kasus pengguna `app.zip` belum direproduksi terhadap sumber aslinya; penerusan
Referer, Authorization browser, resolusi dan halaman perantara
belum dinyatakan selesai. Tidak ada klaim dukungan semua situs.

Kasus cPanel 2026-11-13: URL port 2083 dengan path sesi memerlukan konteks
autentikasi; URL sesi bukan pengganti cookie. URL asli pengguna tidak diminta
melalui jaringan dan tidak disalin ke fixture. Regresi memakai host dan sesi
fiktif. Pengiriman auto-capture kini menyertakan Referer dari DownloadItem hanya
jika opsi sesi dipilih dan origin Referer sama persis dengan URL file, termasuk
port. Fragment Referer dibuang; Referer lintas origin tidak diteruskan.
Tes JS cPanel sebelumnya gagal pada Referer yang hilang lalu lulus. Tes engine
lokal mewajibkan Cookie dan Referer pada probe serta transfer, lalu mencocokkan
seluruh payload 524288 byte. Ini bukti fixture, bukan keberhasilan akses cPanel
pengguna. Link sesi yang sudah dibagikan sebaiknya dibatalkan melalui logout.
dan `cargo fmt --all -- --check` lulus. Termasuk 21 uji biner GUI untuk
input egui, perintah bridge, dialog konflik/penghapusan, sinkronisasi antrean,
privasi URL, kontras palet, batas dialog pada lebar 380/700/1100, serta
toolbar tanpa overflow/tumpang tindih pada lebar 320/380/700/1100 di kedua tema.
Uji roda gulir egui pada 380×600 membuktikan tombol bawah dialog tambah dan
pengaturan kembali memiliki area klik terlihat setelah digulir.
Regresi zoom 125%/150%/200% memeriksa toolbar dan dialog pada kedua tema serta
penutupan dengan Escape. Uji integrasi mengetik URL melalui event egui dan
mengklik tambah, memakai bridge dan engine nyata, lalu memeriksa status selesai
dan seluruh 262.144 byte dari server HTTP lokal. Ini bukan input desktop native.
Regresi ekstensi mencakup persetujuan kedaluwarsa ketika Chrome tidak lagi
dijeda: pembacaan status menolak persetujuan lama, UI menonaktifkan aksi dan
mengganti pesan jeda yang sudah tidak benar. Kiriman berstatus tidak pasti
memblokir pengiriman ulang; kiriman yang sudah diakui hanya menawarkan
pembatalan salinan Chrome, tanpa meminta ulang izin cookie atau persetujuan
penggantian file. Jalankan `node --test background.test.cjs capture.test.cjs
confirm.test.cjs` dari folder `browser-extension`.
Persetujuan ekstensi diringkas: opsi konflik dan sesi berada di Opsi lanjutan,
sesi hanya ditampilkan untuk host Drive HTTPS yang didukung. Default konflik
tetap salinan bernomor. Nama generik `download` tidak dipaksakan; nama dari
penentuan filename Chrome dipertahankan beserta ekstensi dan diperbarui selama
kolom belum diedit. Regresi `.rar` lulus. Dialog memeriksa ulang status tiap
detik. Tampilan baru belum diverifikasi secara visual pada Chrome nyata.
Intersepsi masih memakai `downloads.onCreated`: dialog Save As milik Chrome
belum dapat dicegah oleh perubahan ini. Tidak ada pengaturan Chrome global
yang diubah. RDLM mempertahankan unduhan Chrome sampai pengakuan penerimaan
native, bukan membatalkannya lebih dulu.

Menahan `onDeterminingFilename` juga bukan solusi persetujuan lima menit:
`chrome/browser/extensions/api/downloads/downloads_api.cc` pada sumber Chromium
menetapkan `determine_filename_timeout_` sebesar 15 detik. State machine
`chrome/browser/download/download_target_determiner.cc` memang memberitahu
ekstensi sebelum meminta lokasi file, tetapi timeout membuat penahanan callback
tidak menjamin Save As tetap tertutup. Observer RDLM tetap memanggil `suggest()`
sekali tanpa mengubah saran nama ekstensi lain.

Regresi tambahan menguji event filename sebelum pembuatan persetujuan, event
pembuatan ganda, metadata yang datang saat pengiriman native, penutupan popup
saat pengiriman, polling kedaluwarsa, polling tumpang tindih, respons polling
lama, dan nama yang diedit atau dikosongkan pengguna. Operasi satu ID unduhan
diserialkan agar metadata tidak mengembalikan status accepted menjadi approval.
Cache nama awal hanya dalam memori dan dibatasi 128 entri. Ini belum verifikasi
runtime Chrome atau perbaikan pencegahan Save As.

Jalur intersepsi awal eksperimental tersedia melalui **Tangkap tautan langsung
di situs ini** pada popup ekstensi. Izin `scripting` dan akses situs diminta
untuk origin yang dipilih saja, bukan otomatis seluruh situs. Muat ulang situs
setelah mengaktifkan atau mematikan penangkap. Jalur ini hanya menangkap klik
utama asli pada tautan HTML origin yang sama beratribut `download`, tanpa modifier dan tanpa
target jendela lain. Navigasi dialihkan ke persetujuan sebelum unduhan Chrome
dimulai. Tautan biasa, form POST, blob, dan tombol Drive berbasis skrip tetap
di luar cakupan. Ini bukan perbaikan menyeluruh untuk kasus Drive screenshot.

Persetujuan awal memakai nama atribut download atau komponen URL, belum metadata
header server. **Lanjut di Chrome** meminta izin downloads lalu memulai unduhan
melalui API ekstensi sehingga jalur auto-capture tidak menangkap ulang.
Menutup atau kembali dari persetujuan awal tidak otomatis mengunduh. Pengiriman
native tidak pasti memblokir kirim ulang; pengguna tetap dapat memilih Chrome
secara eksplisit setelah memeriksa RDLM. URL sumber berada dalam fragment, dan
halaman menggunakan referrer policy no-referrer. Tidak ada cookie baru dibaca
tanpa opsi sesi Drive serta izin terpisah.

Jalankan `node --test background.test.cjs capture.test.cjs confirm.test.cjs
early-capture.test.cjs direct-links.test.cjs`. Total 35 uji lulus. Tampilan HTML
dibuka di browser untuk inspeksi layout, tetapi dengan data contoh manual dan
tanpa API ekstensi, bukan Chrome extension E2E. Registrasi content script,
klik asli situs, native host, dan Save As masih perlu uji runtime terisolasi
sebelum fitur ini dinyatakan siap rilis.
Uji yang sama mengirim URL kedua kali, memeriksa lokasi konflik persis,
memilih **Beri nomor**, mencocokkan kedua file, lalu menghapus kedua entri
melalui konfirmasi tanpa menghapus file hasil. File pertama tetap utuh.
Uji egui ini bukan Windows end-to-end. Screenshot native Windows pada kedua
tema berhasil diambil melalui `PrintWindow` dengan konteks DPI-aware, memakai
konfigurasi sementara terisolasi dan API nonaktif. Skrip `qa/native-smoke.ps1`
lulus delapan pemeriksaan native melalui UI Automation: keadaan kosong,
pergantian tema dan penyimpanan preferensi, blokir latar modal dan validasi URL
kosong, buka/tutup batas antrean, buka/tutup pengaturan tanpa menyimpan,
navigasi Chrome dan kembali tanpa registrasi, buka/batal dialog pada jendela
sempit, serta kembali ke tema terang pada jendela sempit. Ini bukan bukti klik
melalui pesan mouse mentah. Audit seluruh kontrol native, gulir dialog, zoom,
unduhan nyata melalui GUI, Chrome end-to-end, dan pemasangan/upgrade/uninstall
tetap belum selesai.

Pemeriksaan gulir native eksperimental tersedia melalui
`qa/native-smoke.ps1 -VerifyNativeScroll` (sertakan `-AppPath` dan
`-ArtifactDir` baru). Pemeriksaan ini menggerakkan kursor sementara, hanya
mengirim roda saat jendela QA berada di depan dan tidak tertutup, lalu
memulihkan posisi kursor. Percobaan native sempat membuka kedua tombol bawah,
tetapi screenshot menunjukkan batas pemeriksaan terlalu longgar: tombol masih
bisa terpotong di tepi dialog. Runner kini menunggu posisi stabil dan memakai
margin bawah sesuai DPI. Versi pemeriksaan yang diperketat belum lulus:
Windows menolak membawa jendela QA ke depan (`Timeout: QA foreground before
wheel input`). Input roda tidak dikirim saat pengaman ini gagal. Mode standar
tetap delapan pemeriksaan di atas; kelulusannya tidak menyatakan gulir native
sudah lulus. Tidak ada perubahan GUI yang dianggap perlu berdasarkan kegagalan
otomatisasi ini saja.

Percobaan unduhan desktop tersedia melalui `-NodePath <node.exe>` pada runner
native. Server `qa/http-fixture.cjs` hanya mendengarkan `127.0.0.1` dengan port
pilihan OS dan dihentikan setelah uji. Jalur ini belum lulus: UIA ValuePattern
tidak dapat menulis kolom, dan pesan karakter belum terbukti masuk ke input.
Kegagalan dicatat sebelum pengiriman unduhan; hasil integrasi egui di atas
tidak menggantikan verifikasi desktop ini.

Clippy belum dapat dijalankan: komponen `cargo-clippy.exe` tidak terpasang untuk
toolchain `stable-x86_64-pc-windows-gnu`. Ini bukan hasil lint yang lulus.
Persentase cakupan kode belum diukur.

Antrean menyimpan urutan, batas aktif, dan koneksi bawaan dalam `queue.json`.
Antrean tersimpan yang tidak kosong menunggu **Mulai antrean** setelah restart.
Jeda antrean mempertahankan keanggotaan; jeda item mengeluarkannya dari FIFO.
Slot aktif baru dilepas setelah worker selesai, bukan saat pembatalan diminta.
Menurunkan batas aktif tidak membatalkan job berjalan. Koneksi bawaan berlaku
pada job berikutnya; jumlah koneksi dibekukan saat admission dan tetap sama
sepanjang retry HTTP maupun HLS. Override per-item tersedia lewat RPC
`setConnections` dan pemilih koneksi pada **Detail unduhan** di GUI setelah
worker berhenti. Pilihan `null` memakai bawaan antrean; angka 1–32 disimpan
sebagai override. GUI menampilkan snapshot yang sudah tersimpan, bukan pilihan
yang gagal ditulis. Batas yang diubah melalui RPC ikut tersinkron ke GUI tanpa
menimpa edit pengguna yang belum diterapkan.

RPC antrean: `getQueue`, `startQueue`, `pauseQueue`, `configureQueue`
(`maxActive`, `defaultThreads`: 1–32), `reorderQueue` (`order`: seluruh ID
antrean tepat sekali), dan `setConnections` (`id`, `threads`: null atau 1–32).
`queueId` selain `1` ditolak; `queueId: 1` memasukkan item ke antrean,
`startQueue: true` juga mengaktifkan antrean. Kegagalan simpan pengaturan tidak
mengubah konfigurasi memori; kegagalan pembersihan FIFO menghentikan admission.
ID hilang, terminal (`Completed`/`Error`), dan duplikat dibersihkan sebelum
admission baru. Kesalahan antrean tetap terlihat di GUI melalui `last_error`;
perbaiki penyimpanan lalu klik **Mulai antrean**. Item `Error` tidak dicoba
ulang diam-diam setelah perbaikan; gunakan **Coba ulang gagal** atau **Mulai**
pada item tersebut. Kegagalan ini juga dikembalikan melalui HTTP/RPC.

Shutdown menutup admission secara permanen untuk instans engine tersebut dan
menunggu worker berhenti. Penghapusan juga menunggu worker serta menghalangi
mulai yang datang terlambat. Metadata item dihapus terakhir; kegagalan
pembersihan sebelumnya tetap mempertahankan metadata dan output untuk
diperbaiki lalu dihapus ulang. File hasil tetap dipertahankan kecuali pengguna
secara eksplisit memilih penghapusan file.

Regresi terbaru mencakup HTTP/HLS dalam antrean yang sama, jeda antrean lalu
langsung mulai kembali tanpa worker ganda, header HTTP/HLS yang tertahan,
koneksi yang tetap sepanjang retry, shutdown/penghapusan dengan cleanup yang
tertunda, dan kegagalan penyimpanan lewat dua tes command-channel bridge GUI
serta RPC. Tes bridge ini bukan pengujian klik atau visual jendela GUI.

Rincian historis milestone awal berikut bukan hitungan verifikasi terbaru:

`cargo test` pada milestone awal — 21 uji, semuanya lulus:

Mesin (5) + storage (1):

- `multipart_download_completes_with_correct_content` — unduhan 1 MiB
  dipecah menjadi ≥ beberapa part, cek konten byte-tepat.
- `falls_back_when_server_ignores_ranges` — server plain-200 tetap
  menyelesaikan unduhan sebagai satu aliran tunggal.
- `part_level_retries_recover_from_dropped_connection` — permintaan part
  pertama menerima header 206 lalu koneksi diputus; percobaan ulang
  per-part berhasil memulihkan.
- `pause_then_resume_completes_correctly` — jeda di tengah transfer secara
  deterministik lewat server uji ber-gate, lalu resume hingga selesai
  dengan konten byte-tepat.
- `persisted_state_survives_engine_restart` — item/part dimuat oleh engine
  baru dari constructor kedua; resume menuntaskan unduhan.

HLS (4 uji parser + 4 uji end-to-end):

- `hls::tests::*` (4) — parser playlist lenient (media sequence, EXTINF),
  deteksi `#EXT-X-KEY`, resolusi segmen relatif/absolut, dan pencocokan
  prefiks tipe konten.
- `hls_download_merges_segments_in_order` — tiga segmen `.ts` digabung
  berurutan, konten byte-tepat, `size`/`duration` terisi, folder sementara
  dibersihkan.
- `hls_lenient_content_type_is_accepted` — playlist `text/html` berukuran
  kecil diterima lewat fallback 2 MiB.
- `hls_encrypted_playlist_is_unsupported` — playlist `AES-128` ditolak tanpa
  file output; status pengembangan terbaru adalah `Error`.
- `hls_resume_skips_completed_segments` — segmen hilang membuat job gagal;
  setelah segmen dilengkapi dan engine dibuat ulang, resume tidak
  mengunduh ulang segmen yang sudah selesai dan hasil gabungan benar.

Server integrasi (7):

- `http_endpoints_and_auth` — rute, 404, amplop `/add` + fallback array
  polos, header dipertahankan, `hls` diterima, semantik `silentStart`,
  endpoint headless 401 tanpa/salah kunci dan 200 dengan kunci.
- `auth_enforced_semantics` — saat `apiAuthEnabled=true`, endpoint
  opsional juga wajib pakai kunci.
- `rpc_surface_works` — tersambung lewat `app.port`, `isReady`,
  `getIntegrationPort`, `addDownload`, bentuk `showDownload` (status
  camelCase), error metode-tak-dikenal, `listQueues` (dulu `[]`, kini antrean utama),
  `removeDownload`.
- `rpc_exit_shuts_down` — metode RPC `exit()` membatalkan token shutdown
  instans.
- `single_instance_lock_is_exclusive` — akuisisi `app.lock` kedua gagal
  selagi yang pertama masih memegang.
- `native_host_ping_and_add` — round-trip framing/amplop, ping →
  `"true"`, penerusan add, JSON tidak valid → dibalas error in-band ber-id
  `N_`, action tidak dikenal → error dengan id yang dicantumkan.
- `native_host_reaches_running_instance` — dispatcher RPC nyata: frame
  `add` dari host mendarat di mesin milik instans yang sedang berjalan.

Sudah di-smoke-test dengan biner asli:

- Server: menyala (lock, `app.port`, `settings.json`, DB engine), CLI
  `ping`/`add`/`list`/`resume`/`pause`/`remove`/`exit`, transfer loopback
  nyata 3 MiB selesai byte-identik (cocok SHA-256) dan memuat ulang
  keadaan dari run sebelumnya; semantik auth REST diverifikasi dari luar;
  frame ping/add/error-`N_`/EOF-bersih host native diverifikasi dengan
  mem-pipe pesan berbingkai.
- HLS: tiga segmen `.ts` (total 360 kB) disajikan server HTTP lokal;
  `rdlm add "<playlist>.m3u8" --start` lewat RPC menandai item `kind=hls`,
  menggabungkannya menjadi file tujuan byte-identik (SHA-256 cocok),
  mengisi `size` dari hasil gabungan dan `duration` dari `EXTINF`, lalu
  `rdlm exit` menutup instans dengan bersih.
- GUI: jendela menyala dan menulis `app.port`; sepenuhnya dikendalikan
  lewat CLI (ping/list/add --start/resume/pause/remove/exit); unduhan
  loopback nyata 3 MiB selesai (status `Finished`, SHA-256 cocok, default
  folder bawaan `Downloads` dihormati); `rdlm exit` menutup jendela dan
  `app.port` terhapus dari folder konfigurasi.

Pada milestone awal, `cargo test` tetap 21 (GUI belum punya uji sendiri; lapisan bridge GUI
dilatih langsung oleh uji smoke biner).

## Pengembangan berikutnya

- Desain UI/UX RDLM yang konsisten dan orisinal, serta kit wordmark/lockup
  lengkap untuk logo B (Jalur Balik) yang sudah disetujui.
- Verifikasi alur GUI nyata, persetujuan/auto-capture Chrome, dan
  pemasangan/upgrade/uninstall Windows.
- Penjadwalan dan pembatas kecepatan; kategori serta aturan folder setelahnya.
- Dukungan playlist HLS master/pemilihan varian dan pembaruan tautan/kredensial
  item tanpa membuang progres memerlukan pekerjaan terpisah.

Antrean bersama, batas aktif, kontrol koneksi, registrasi native host Chrome,
dan ikon aplikasi sudah tersedia; bukan pekerjaan milestone yang masih kosong.
Rilis berikutnya dibuat setelah verifikasi: naikkan dan sinkronkan Cargo,
empat EXE, installer, serta ekstensi lewat `installer/release-version.ps1`.
Setelah rilis berhasil, gunakan `installer/clean-dist.ps1` untuk menghapus
hanya installer RDLM dengan versi lebih lama. Jangan menghapus rilis lama
ketika build atau verifikasi gagal.
