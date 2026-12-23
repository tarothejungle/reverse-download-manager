# Catatan teknis RDM

Folder data bawaan: `%LOCALAPPDATA%\rdm`. Data dari versi sebelum 0.2.57 tetap
di `%LOCALAPPDATA%\rdlm`, karena catatan unduhan menyimpan path lengkap. Hanya satu instans RDM yang bisa
berjalan untuk satu folder data. Port 15151 dicadangkan untuk aplikasi lain.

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
- Konfigurasi: `RDM_CONFIG_DIR` mengganti direktorinya (bawaan
  `%LOCALAPPDATA%\rdm`); pengaturan tersimpan di `settings.json` dengan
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
  headless.
- Host native meneruskan ke instans yang berjalan, ATAU membangunkan
  aplikasi di latar belakang (`RDM_NO_WAKE=1` menonaktifkan
  fitur wake). Wake memilih `rdm-gui.exe` lebih dulu, jatuh ke `rdm-server.exe` bila tidak ada.

## Semantik mesin

### HTTP multi-part

- Probe dengan `GET` + `Range: bytes=0-255`, bukan `HEAD`. Resume hanya bila probe menjawab `206` dengan
  total `Content-Range` yang bisa diparse — `Accept-Ranges` saja tidak
  dipercaya.
- Koneksi yang sudah selesai membantu part yang paling banyak sisanya. Permintaan
  bantuan harus diterima server dulu, baru rentangnya dipindah; kalau ditolak,
  unduhan lanjut seperti biasa.
- Satu file tujuan; setiap part menulis pada offset masing-masing. Ukuran yang diketahui melakukan pra-alokasi
  (atribut sparse di Windows, hole `ftruncate` selain itu); ukuran yang
  tidak diketahui memotong (truncate) lalu mengalir hingga EOF.
- Dua tingkat percobaan ulang: percobaan per-part (bawaan 10, jarak 1s,
  penghitung direset saat data pertama diterima) lalu percobaan tingkat
  job (bawaan aplikasi 3, jarak 3s). Di RDM, percobaan yang habis berakhir pada status `Error`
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
- Dukungan ekstensi belum-selesai (`.rdm`) + rename saat selesai.

### HLS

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
  tujuan (menghormati ekstensi `.rdm`), folder sementara dibersihkan,
  lalu ukuran item diisi dari hasil gabungan. `duration` = jumlah
  `#EXTINF`. Ukuran tidak diketahui selama pengunduhan.
- Percobaan ulang dua tingkat memakai knob yang sama dengan HTTP
  (`part_max_tries`/`part_try_delay`, lalu `max_retries`/`job_retry_delay`);
  habis menghasilkan `Error`; pembatalan menghasilkan `Paused`. Header item
  diteruskan ke permintaan playlist, tetapi
  tidak ke permintaan segmen.

### Batasan

- Belum ada mulai terjadwal, pembatas kecepatan, pengaturan per-host,
  proxy, penanganan challenge basic-auth, atau UI kustomisasi User-Agent.
  HLS dibatasi pada playlist media `.ts` tanpa enkripsi; pemilihan varian
  playlist master belum ada.
- Hanya memecah part yang menganggur (lihat di atas); kegagalan probe
  belum ditampilkan sebagai jenis error berbeda untuk UI.

