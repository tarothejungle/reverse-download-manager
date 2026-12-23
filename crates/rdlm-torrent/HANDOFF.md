# Handoff pengembangan Torrent

## 2026-12-02, RDM 0.2.37

- Label eksperimental dihapus dari tombol **Buka torrent** di **Pengaturan**
  setelah uji pemulihan penyimpanan, rotasi jurnal, transfer publik, instalasi
  bersih, dan upgrade lulus pada kandidat 0.2.36. Build 0.2.37 mengubah label
  dan metadata versi; perilaku Torrent tetap sama.
- [RDM-Setup-0.2.37.exe](../../dist/RDM-Setup-0.2.37.exe) lolos verifikasi
  arsip dan ketujuh hash payload. AppId, jalur instalasi bawaan, PNG wizard,
  dan ketujuh gambar ikon sesuai. Setup tidak dijalankan. Ukuran 12.098.097
  byte, `NotSigned`; SHA-256:
  `f5ea0aaf526f5fcd18fc44b587653c9c79ca3611847e18bee383dd7207fe0eac`.
  Laporan: `rdm-installer-0.2.37-payload-d1369784/report.json` di temp opencode.
- Regresi Windows: 306 tes Rust, 47 Python, dan 135 Node lulus. Dua uji Rust
  yang membutuhkan peer publik atau disk NTFS penuh berada di luar suite
  bawaan; bukti kedua skenario ada di bagian 0.2.36. Tes GUI memeriksa teks
  **Buka torrent** di tema terang dan
  gelap. Tes Node memakai native host hasil ekstraksi 0.2.37. Uji iframe
  cPanel di Chrome headless gagal dua kali, lalu lulus pada perbandingan
  manifest 0.2.36/0.2.37 dan pada suite lengkap.
  Log: `rdm-0.2.37-workspace.log` dan `rdm-node-7c857ea8/suite.log` di temp opencode.
- Asosiasi `.torrent`/`magnet:`, dukungan Torrent di native host dan ekstensi,
  serta DHT masih di luar cakupan rilis ini. Kehilangan daya belum diuji.

## 2026-12-02, kandidat lokal RDM 0.2.36

- [RDM-Setup-0.2.36.exe](../../dist/RDM-Setup-0.2.36.exe) memuat rotasi jurnal.
  Ukuran 12.100.392 byte, `NotSigned`; SHA-256:
  `b0f2fad26f24fad30743282a887dbe5856b79816de132a1b35e1064c141ac834`.
  Arsip, metadata versi, dan SHA-256 ketujuh file payload cocok. PNG wizard
  dan ketujuh gambar ICO identik dengan aset proyek. AppId dan jalur instalasi
  lama tetap dipakai. Setup dijalankan manual hanya di Sandbox untuk uji di
  bawah. Laporan ekstraksi di temp opencode:
  `rdm-installer-0.2.36-payload-20261202-052619/report.json`.
- Regresi Windows: 306 tes Rust, 47 Python (venv desktop) dan 133 Node lulus.
  Tes Node mencakup native host dari payload 0.2.36, memakai HTTP dan cookie
  fixture loopback. Uji peer publik dan NTFS penuh dijalankan terpisah dari
  suite Rust bawaan.
- Uji panel egui dan worker Windows menyelesaikan *Big Buck Bunny* dari folder
  kosong via `.torrent` (34,33 detik, puncak 76 peer) dan magnet dengan tracker
  `udp://tracker.opentrackr.org:1337` (39,20 detik, puncak 80 peer). Waktu adalah
  durasi skenario uji. Masing-masing selesai 276.445.467 byte; SHA-256 ketiga
  file cocok dengan baseline independen, notifikasi selesai tercatat, dan
  seeding tetap mati. Kasus `.torrent` dibangun dengan versi 0.2.35 setelah
  rotasi masuk; kasus magnet memakai 0.2.36. Ini uji panel tanpa jendela desktop.
  Laporan: `rdm-torrent-panel-metainfo-20261202-052230/report.json` dan
  `rdm-torrent-panel-magnet-20261202-052230/report.json` di temp opencode.
- QA GUI native dari payload 0.2.36 memulai `.torrent` publik lewat keyboard
  setelah izin baru. Consent, inspeksi tiga file, penambahan dalam keadaan
  paused, dan seeding mati secara bawaan teruji. Guard menghentikan batch
  setelah Start saat fokus pindah, tanpa merebut fokus. Audit baca-saja
  menemukan 775 dari 1.055 hash potongan cocok (203.045.147 byte dari
  276.445.467). Subtitle dan poster cocok SHA-256; video masih parsial.
  Checkpoint tetap di generasi awal; status selesai belum teruji dan magnet
  native tidak dijalankan. Bukti: `rdlm-torrent-native-_usqtdpf/report.json`
  dan `offline-audit.json` dalam folder yang sama di temp opencode.
- Batch GUI native berikutnya memastikan inspeksi tetap nonaktif sebelum
  persetujuan. Fokus berpindah saat path `.torrent` diketik; guard langsung
  menghentikan input tanpa merebut fokus. Batch belum mencapai inspeksi
  metadata dan tidak membuat checkpoint atau folder payload. Skenario magnet
  tidak dimulai. Bukti: `rdlm-torrent-native-srjbtzfg/report.json` di temp opencode.
- Untuk batch desktop berikutnya, `qa/torrent-native.py` mendukung
  `--public-metainfo <fixture-terverifikasi>` dan
  `--public-magnet udp://tracker.opentrackr.org:1337`. Kedua mode memakai
  folder baru dan memeriksa peer aktif, penyelesaian tanpa seeding, pelepasan
  file, serta SHA-256, tanpa membuka payload lewat aplikasi lain.
- Uji disk penuh sungguhan lulus pada VHD NTFS sementara 128 MiB berlabel
  `RDM-QA`. Volume 133.099.520 byte menyisakan 4.096 byte ketika Windows
  menolak penulisan checkpoint dengan `ERROR_DISK_FULL` (112). Seluruh
  generasi lama tetap ada, isi checkpoint terakhir tidak berubah, dan recovery
  memilih generasi 256. Setelah ruang dibebaskan, generasi 257 terbit, staging
  bersih, dan jurnal kembali ke 256 generasi sambil mempertahankan pendahulu
  valid. VHD sudah dilepas dan dihapus.
  Laporan: `rdm-ntfs-volume-20261202-092351-39c543c6/report.json` di temp
  opencode. Rust melaporkan 1 tes lulus dan stderr kosong; runner PowerShell
  menandai gagal karena tidak membaca kode keluar proses, sehingga log tes
  dan pembersihan diverifikasi langsung.
  Untuk mengulang, arahkan `RDLM_JOURNAL_QA_VOLUME` ke akar drive uji dan
  jalankan `cargo test -p rdlm-torrent --locked --offline full_ntfs_volume_preserves_checkpoints_and_allows_retry -- --ignored --nocapture`.
- Windows Sandbox sudah diaktifkan dengan UAC dan Windows meminta restart.
  Konfigurasi ada di temp opencode (`rdm-sandbox-qa-20261202-094045-ecd2c059`):
  `RDM-Transfer-Publik.wsb` menjalankan batch GUI native dengan jaringan aktif.
  `RDM-Instalasi-Offline.wsb` dan `RDM-Upgrade-Offline.wsb` mengamati Setup
  manual dengan jaringan mati. Ketiganya hanya memetakan input QA baca-saja
  dan folder hasil tersendiri, dengan berbagi clipboard mati.
  Konfigurasi, hash fixture dan biner, serta impor paket Python diuji di host.
  Setelah restart, Windows mengonfirmasi fiturnya aktif dan launcher tersedia.
  Status aktivasi fitur tercatat di
  `rdm-windows-sandbox-1ab7ceb8/feature-status.json` di temp opencode.
- Transfer publik lewat GUI native 0.2.36 **lulus** di Windows Sandbox untuk
  `.torrent` tanpa webseed dan magnet dengan tracker `udp://tracker.opentrackr.org:1337`.
  Keduanya memakai folder kosong dan tidak memasukkan peer manual. Masing-masing
  lulus 7 pemeriksaan: persetujuan sebelum inspeksi, tiga file terpilih, Add
  dalam keadaan paused, seeding mati, peer aktif, status Selesai 100%, dan
  ketiga file dilepas dengan ukuran serta SHA-256 cocok (276.445.467 byte).
  Bukti: `public-retry-results/batch-4234yr1t/{metainfo,magnet}/report.json`
  dan `public-complete.png` di masing-masing folder skenario.
  Batch Sandbox pertama berhenti sebelum RDM dibuka karena PyWin32 tidak
  menemukan `mfc140u.dll`. Menambahkan DLL bertanda tangan Microsoft ke
  runtime lokal QA menyelesaikan masalah tersebut; laporan kegagalan awal
  ada di `public-results/batch-swklut3c` dalam folder QA Sandbox.
- **Instalasi bersih 0.2.36 lulus** di Sandbox offline. Sebelum Setup manual,
  folder instalasi, folder data, dan entri uninstall belum ada. Setelah Setup,
  AppId lama mencatat versi 0.2.36, uninstaller tersedia, dan tujuh file
  terpasang di `%LOCALAPPDATA%\Programs\RDLM` dengan SHA-256 cocok. GUI dari
  instalasi itu terbuka dan menggunakan `%LOCALAPPDATA%\rdlm`. Bukti:
  `installer-results/clean-install.json` dalam folder QA Sandbox.
- **Upgrade 0.2.35 → 0.2.36 lulus** dalam satu Sandbox offline. Setup manual
  mengganti ketujuh file pada jalur bawaan dengan AppId dan uninstaller yang
  sama. Checkpoint paused pulih dari `%LOCALAPPDATA%\rdlm`; identitas NTFS,
  SHA-256 payload, record, dan kedua generasi checkpoint tetap sama. Torrent
  tetap offline dan **Mulai / lanjutkan** nonaktif tanpa persetujuan baru.
  **Verifikasi ulang offline** mengaktifkan **Buka file** dan melepas file
  tanpa menulis checkpoint baru. Bukti: `upgrade-results/recovery/upgrade.json`
  dan `upgrade-offline-verified.png` dalam folder QA Sandbox.
  Percobaan pertama habis waktu sebelum pemeriksa mendeteksi Setup 0.2.35;
  tahap checkpoint belum berjalan (`upgrade-results/upgrade.json`).
  `Mulai-Ulang-Pemeriksa-Upgrade.cmd` mengaktifkan ulang pemeriksa di Sandbox
  yang sama dan menyimpan hasil terpisah di `upgrade-results/retry/`.
  Percobaan ulang memverifikasi payload instalasi 0.2.35 dan membuat checkpoint,
  tetapi Windows menolak akses tulis ke fixture setelah pemeriksa melihat
  `app.port` hilang. `Lanjutkan-Uji-Upgrade.cmd` memakai checkpoint itu,
  memeriksa identitas file sebelum menulis, dan hanya mencoba ulang jika Windows
  melaporkan konflik berbagi file. Hasilnya masuk ke `upgrade-results/recovery/`.

## Perubahan jurnal dan pemulihan setelah 0.2.35

- Jurnal sekarang merotasi checkpoint lama setelah generasi baru terbit.
  Targetnya 256 generasi; pembersihan yang tertunda dicoba lagi saat menyimpan.
  Jurnal lama bisa dipakai tanpa migrasi. Generasi valid sebelumnya tetap
  disimpan walau generasi lain yang lebih baru rusak.
- Uji Windows mematikan proses uji saat staging baru berisi sebagian data
  dan setelah penghapusan pertama saat rotasi. Recovery masing-masing memilih
  generasi lama dan generasi baru; penyimpanan berikutnya berhasil dan kembali
  ke 256 generasi. Uji juga mencakup dua penulis dan penghapusan yang terhalang
  lock. Injeksi disk penuh saat menulis staging juga mempertahankan generasi
  lama dan memungkinkan percobaan ulang. Uji VHD di atas menambah bukti dari
  volume NTFS sungguhan. Kehilangan daya belum diuji.
- Uji worker GUI Windows membuktikan restart tetap offline saat payload
  dipindah atau terkunci. File pengganti berukuran sama tidak ditimpa. Setelah
  file asli dikembalikan dan lock dilepas, verifikasi offline berhasil tanpa
  checkpoint baru. Start tetap memerlukan persetujuan sebelum menyimpan lagi.
- Regresi workspace di Windows: 306 tes lulus, termasuk 165 GUI dan 54 backend
  Torrent. Tes harness desktop Python: 36 lulus.

## 2026-12-01, RDM 0.2.35

- Installer Windows lokal: [RDM-Setup-0.2.35.exe](../../dist/RDM-Setup-0.2.35.exe),
  12.099.482 byte, tanpa tanda tangan (`NotSigned`). SHA-256:
  `c296243f55327037beb18a01ab0415ea0c24bd727d3407e28d95b61ab127e6dd`.
  Arsip dan hash ketujuh file payload cocok; PNG wizard dan ketujuh ukuran
  ICO identik dengan logo proyek. Setup tidak dijalankan. Bukti ada di
  `rdm-installer-0.2.35-payload/report.json` dalam folder temp opencode.
- **Kelola > Verifikasi ulang offline** membaca hash potongan yang dibutuhkan
  file terpilih dari checkpoint v1 atau v2. Saat seluruh pilihan cocok,
  **Buka file** tersedia tanpa consent atau sesi peer. Jika ada potongan yang
  tidak cocok, status **Data belum lengkap** menunjukkan byte yang lolos.
  File yang hilang, ukuran/identitas yang berubah, atau sharing violation
  dilaporkan sebagai kegagalan pemeriksaan; tidak ada perbaikan otomatis.
- Pemeriksaan tidak menulis payload/checkpoint, tidak memulai seeding, dan
  tidak mengulang notifikasi selesai. Tombol batal dan keluar dari RDM
  menghentikan pemeriksaan sebelum melepas kendali. Hasil tidak dipersistenkan;
  **Mulai / lanjutkan** tetap membutuhkan persetujuan koneksi.
- `cargo test --workspace --locked --offline -- --test-threads=4`: 300/300 lulus
  (164 GUI, 49 backend Torrent), log `rdm-0.2.35-final-workspace.log`.
  Tes loopback multifile memeriksa restart dan verifikasi tanpa permintaan
  tambahan ke tracker atau generasi checkpoint baru. Perubahan file dengan
  ukuran tetap menghasilkan progres parsial. Tes GUI juga mencakup Tab dan
  Enter pada layout sempit serta pembatalan dan verifikasi ulang.
- Regresi Node ekstensi/installer/integrasi: 132/132. Tes Python QA: 36/36.
  Native host dari payload 0.2.35 lulus tes HTTP loopback: 524.288 byte cocok;
  nama pilihan pengguna, konflik nama, dan penolakan respons login teruji
  dengan kredensial fixture (`rdm-0.2.35-native-session.log`).
- QA desktop dari payload 0.2.35: 14 pemeriksaan lulus sebelum guard menghentikan
  batch karena foreground keluar dari RDM, tanpa merebut fokus. Picker Windows,
  transfer loopback 262.144 byte dengan batas 32 KiB/s (8,27 detik), pelepasan
  file untuk baca-tulis, restart tanpa seeding otomatis, serta seeding opt-in
  dan **Pause dan simpan** pada interval pertama teruji. Setelah pause, peer
  terputus dan total unggah checkpoint cocok dengan byte yang diterima fixture.
  Laporan: `rdlm-torrent-native-d_aprgrm/report.json` di temp opencode.
  Resume seeding interval berikutnya tidak diulang dalam QA desktop ini.
- QA lanjutan dari payload 0.2.35, tema terang dan ukuran jendela bawaan:
  dua skenario lulus (masing-masing 7 pemeriksaan). Setelah restart, RDM menahan
  **Mulai / lanjutkan** sampai persetujuan baru. Verifikasi lewat keyboard
  menemukan 0 dari 35 byte cocok pada fixture kosong berukuran tetap. Setelah
  byte fixture diperbaiki, klik **Verifikasi ulang offline** mengaktifkan
  **Buka file** tanpa koneksi atau perubahan checkpoint. File bisa dibuka
  baca-tulis; **Buka file** membuka teks fixture di Notepad++, dan **Buka folder**
  membuka direktori fixture yang tepat di Explorer. Laporan:
  `rdlm-torrent-native-yyd1w8b1/report.json` dan
  `rdlm-torrent-native-7urc63zo/report.json` di temp opencode.
- Backend rilis 0.2.35 menyelesaikan torrent publik
  [Big Buck Bunny](https://webtorrent.io/free-torrents) dengan seeding setelah
  selesai nonaktif. Verifikasi independen mencocokkan 1.055 hash potongan dari
  metadata asli untuk ketiga file (276.445.467 byte total). Unduhan kedua dari
  folder kosong selesai tanpa webseed atau peer manual; ketiga SHA-256 cocok
  dengan hasil awal. Laporan di temp opencode:
  `rdm-0.2.35-webtorrent/20261201-191523/report.json` dan
  `rdm-0.2.35-webtorrent/peers-only-xjh_rlg1/report.json`.
  Tracker Debian port 6969 tidak terjangkau pada percobaan terpisah.
  Transfer peer publik diuji lewat contoh backend, tanpa alur GUI.

## 2026-12-01, RDM 0.2.34

- Installer Windows lokal: [RDM-Setup-0.2.34.exe](../../dist/RDM-Setup-0.2.34.exe),
  12.079.212 byte, tanpa tanda tangan (`NotSigned`). SHA-256:
  `6a9202627451d737239a1e94bc359743b13894d3e1019bc557e555d83d38d956`.
- Integritas arsip, metadata, dan SHA-256 ketujuh file payload cocok dengan build
  dan source. Gambar wizard identik dengan `branding/rdlm-icon.png`; ketujuh
  ukuran gambar di `branding/rdlm.ico` ditemukan utuh di EXE installer.
  `qa/installer-payload.ps1` dijalankan dengan PowerShell 7; laporan ada di
  `rdm-installer-0.2.34-payload/report.json` di folder temp opencode.
  Setup tidak dijalankan. `RDLM-Setup-0.2.33.exe` dihapus setelah verifikasi.
- `cargo test --workspace --locked --offline -- --test-threads=4`: 298/298 lulus
  (163 GUI dan 48 backend Torrent), log `rdm-0.2.34-final-workspace.log`.
  Tes mencakup navigasi Browser pada layout sempit, fokus **Kelola** lewat
  **Lihat Torrent**, notifikasi selesai, pemilihan file multifile, dan akses
  baca-tulis ke fixture Windows setelah selesai atau setelah **Pause dan simpan**.
  Tes Node ekstensi/installer/integrasi: 132/132. Tes Python QA: 36/36.
  Native host dari payload installer juga lulus tes HTTP loopback: 524.288 byte
  cocok, pilihan nama pengguna dan konflik nama ditangani.
- Selepas restart, daftar memuat catatan secara offline dan menjelaskan bahwa
  data belum diverifikasi ulang. **Buka file** tersedia untuk file terpilih yang
  selesai diverifikasi dan dilepas dalam sesi aplikasi saat ini. Jika seeding
  diaktifkan, **Pause dan simpan** menyimpan checkpoint dan melepas file tanpa
  menutup aplikasi. AppId, lokasi instalasi/data, dan ID native host lama
  dipertahankan untuk kompatibilitas upgrade.
- QA desktop native untuk 0.2.34 masih menunggu izin desktop eksklusif, termasuk
  aksi membuka Explorer dan file fixture lewat Windows. Transfer Torrent publik
  sampai selesai belum terverifikasi. Asosiasi Windows `.torrent`/`magnet:` dan
  kiriman Torrent dari ekstensi/native host belum tersedia; CLI/RPC/REST hanya
  menyerahkan sumber untuk ditinjau di GUI.

## Lanjutan 2026-11-28, RDLM 0.2.33

- Perubahan lanjutan masih lokal dan belum siap rilis: `Pause dan simpan`
  melepas backend setelah checkpoint, dan penyelesaian tanpa seeding melepas
  backend setelah checkpoint. Tes fixture Windows akses baca-tulis setelah
  pause dan transfer loopback selesai lulus. Status setelah restart tetap
  belum diverifikasi; consent tetap diperlukan untuk memulai ulang.
  Tes backend 48/48 dan suite GUI torrent 65/65 lulus. Tes terarah tombol
  Buka folder membuktikan folder torrent diteruskan dari panel; pembukaan
  Explorer sesungguhnya belum diuji native.
  Buka file, QA native, dan installer baru belum selesai.

- Investigasi laporan file terkunci: reproduksi tes Windows dengan fixture
  terisolasi menunjukkan `Pause` menyimpan checkpoint tetapi aplikasi lain
  yang meminta akses baca-tulis mendapat sharing violation. Akses baca saja
  berhasil. Pelepasan sesi saat pause perlu menjaga status selesai, upload,
  perubahan file eksternal, verifikasi ulang, dan jalur resume; percobaan
  awal melepas sesi mematahkan asumsi tes dan belum dipertahankan. Belum ada
  perbaikan produk atau installer baru untuk masalah ini.

- Inspeksi HTTPS dari situs aktif lulus lewat backend release (`inspect_https`):
  URL `.torrent` resmi Ubuntu 26.04.1 Server menghasilkan metadata ISO
  2.927.861.760 byte. Folder kosong setelah inspeksi; tidak ada transfer ISO.
- Percobaan controls berikutnya berhenti sebelum inspeksi karena input keyboard
  tercatat terpotong menjadi `fixture.tor` (`rdlm-torrent-native-s7r9w53l`).
  Harness memperlambat input path; pemeriksaan nilai lengkap tetap wajib.
- Pengembangan dilanjutkan atas permintaan pengguna. Installer diekstrak
  tanpa dijalankan; integritas dan hash tujuh file payload cocok. Laporan:
  `rdlm-installer-0.2.33-torrent-verified/report.json` di temp opencode.
- Fixture `local_fixture` release dibangun dengan `--locked --offline`.
- Batch native berhenti pada skenario multifile, sebelum inspeksi atau
  transfer. Harness timeout menunggu fokus input folder di Pengaturan;
  guard kemudian mendeteksi foreground di luar RDLM dan tidak merebut fokus.
  Laporan: `rdlm-torrent-native-tp3yj6wi/report.json`. Tujuh skenario lain
  belum dijalankan. Belum ada bukti regresi transfer.
- Ulang dengan izin baru: multifile lulus 14/14 dari payload installer
  (`rdlm-torrent-native-v28zjg2c/report.json`). Kedua file terpilih cocok
  byte-per-byte, output file yang dilewati tidak dibuat, dan checkpoint v2
  lolos restart offline. Controls tema terang lulus 9 pemeriksaan, termasuk
  transfer 262.144 byte dengan cap 32 KiB/s, sebelum guard mendeteksi fokus
  keluar saat akan mengaktifkan seeding (`rdlm-torrent-native-8fcu25_5/report.json`).
  Pada percobaan itu, enam skenario sesudahnya belum dijalankan.
- Setelah koreksi input harness, tujuh skenario tersisa lulus. Digabung
  dengan multifile sebelumnya: **8 skenario, 117 pemeriksaan lulus** dari
  payload installer 0.2.33, semua transfer memakai peer loopback.

| Skenario | Pemeriksaan | Folder laporan di temp opencode |
| --- | ---: | --- |
| Multifile | 14 | `rdlm-torrent-native-v28zjg2c` |
| Kontrol terang | 20 | `rdlm-torrent-native-kx9pxmst` |
| Kontrol gelap | 20 | `rdlm-torrent-native-jiodnodu` |
| Picker | 12 | `rdlm-torrent-native-j8g5xbah` |
| Keluar saat transfer aktif | 12 | `rdlm-torrent-native-xlgj3xbn` |
| Coba ulang checkpoint keluar | 11 | `rdlm-torrent-native-eh67dv1o` |
| Transfer terinterupsi | 12 | `rdlm-torrent-native-h_osism5` |
| Multifile + keluar saat aktif | 16 | `rdlm-torrent-native-y8cx7rha` |

Inspeksi URL publik sudah lulus di backend. Regresi backend terbaru:
`cargo test --locked --offline -p rdlm-torrent`, 48/48 lulus, termasuk TLS
lokal bertanda tangan, penolakan redirect, dan resolusi magnet loopback.
Regresi panel dan worker tanpa desktop: `cargo test --locked --offline
-p rdlm-gui torrent -- --test-threads=1`, 63/63 lulus, termasuk pembatalan
magnet, coba ulang setelah timeout, dan penahanan review saat picker aktif.

Runner `rust/qa/torrent-native.py` punya dua mode inspeksi saja:
`--inspect-ubuntu` untuk URL resmi Ubuntu dan `--inspect-magnet` untuk
tracker/peer loopback multifile, pembatalan, serta coba ulang. Seeder release
dibangun ulang dan terbukti menerbitkan info hash dan alamat loopback.
Batch desktop dari payload installer terverifikasi lulus **6 skenario / 28
pemeriksaan**. Pemeriksaan awal Ubuntu sempat salah menganggap folder kerja
torrent yang belum dibuat sebagai gagal; runner kini menerima folder tidak
ada atau kosong. GUI menampilkan nama ISO dan ukuran pembulatan `2.7 GiB`.
Inspeksi tidak membuat file payload atau checkpoint.

| Skenario | Pemeriksaan | Folder laporan di temp opencode |
| --- | ---: | --- |
| HTTPS Ubuntu terang | 4 | `rdlm-torrent-native-qfi05c0m` |
| HTTPS Ubuntu gelap | 4 | `rdlm-torrent-native-kiwc4lqu` |
| Magnet loopback terang | 6 | `rdlm-torrent-native-l9ystc51` |
| Magnet loopback gelap | 6 | `rdlm-torrent-native-b2dr8j8x` |
| Kiriman saat picker terang | 4 | `rdlm-torrent-native-8flnho4i` |
| Kiriman saat picker gelap | 4 | `rdlm-torrent-native-t3n5p8qu` |

`--review-during-picker` membuktikan kiriman CLI masuk saat picker masih
memegang foreground. `Pakai` tertahan, pembatalan mempertahankan draf,
dan setelah panel ditutup `Pakai` membuka draf dengan consent baru wajib.
HTTPS bertanda tangan lulus di backend dengan root TLS fixture yang
diinjeksikan pada klien tes; belum diuji lewat GUI payload rilis dengan
trust bawaan. Transfer peer publik belum diuji.

## Status historis 2026-11-19, RDLM 0.2.22

## Rujukan utama

- [README backend](README.md): kontrak, storage, jaringan, batas dan bukti historis.
- [README aplikasi](../../README.md): status rilis dan QA desktop.
- `qa/torrent-native.py`, `qa/torrent_observer.py`, `qa/test_torrent_observer.py`.
- `crates/rdlm-torrent/examples/local_fixture.rs`: seeder/probe loopback.

## Kondisi tersimpan

Backend terpisah memakai librqbit 9.1.0/rust-tls. Panel menyediakan consent,
inspeksi lokal/HTTPS/magnet, seleksi file/folder, Add paused, Start/Pause,
caps payload, statistik dan seeding opt-in. CLI/RPC/REST hanya mengirim sumber
untuk review, bukan memulai jaringan. Inbox satu slot serta satu saved draft.
Restart selalu offline; policy tersimpan bukan consent jaringan.

Checkpoint v2 memakai `.rdlm-piece-cache/<index>.bin` untuk file tak dipilih;
path keluaran aslinya tidak dibuat. Cache berukuran logis seluruh file tak
dipilih dan panjangnya ditetapkan sebelum receipt pertama. Layout v1 tetap
dibaca tanpa migrasi. Restore memverifikasi identitas dan ukuran pada writable
handle retained, tanpa overwrite. Jangan melonggarkan oracle untuk menerima
receipt cache nol, pengganti berukuran sama atau checkpoint terbaru rusak.

Generasi checkpoint diterbitkan lewat create-new/sync_all/hard-link. Perubahan
setelah 0.2.35 merotasi generasi lama setelah publikasi. Caller wajib
`stop().await`; Drop hanya best-effort.
DHT/LAN discovery nonaktif; tracker metadata dapat dipakai setelah Start.
Caps 0 tanpa batas; nonnol 16–4.194.303 KiB/s, berlaku Start berikutnya,
bukan batas keras burst/protokol. Total unggah bukan accounting crash-proof.

## Bukti terakhir, pisahkan debug dan rilis

- Workspace versi 0.2.22: `cargo test --workspace --all-targets --locked --offline`,
  268/268 tanpa ignored. Log temp opencode `rdlm-workspace-0.2.22.log`.
- Python 30/30. Debug 0.2.21: delapan run native, 117 pemeriksaan lulus:
  multifile, controls light/dark, pickers, active-exit, exit-retry,
  interrupt-transfer, multifile + active-exit. Daftar artefak ada di README.
- Debug dan payload installer: masing-masing 222 pemeriksaan keyboard/layout
  dua tema × wide/narrow/zoom200 lulus. Payload report:
  `rdlm-keyboard-qa-eqyh15ld/report.json` di temp opencode.
- Magnet multifile dua tema lulus pada panel egui/worker nyata tanpa desktop.
  HTTPS memakai TLS loopback, CA hanya pada builder tes, enam regresi nyata
  lulus termasuk timeout 30 detik. Bukan login situs nyata atau HTTPS native.
- Installer `dist/RDLM-Setup-0.2.22.exe`, 11.982.601 byte, unsigned.
  SHA-256: `80a626ca439befd836b2964dedde4eba17c0dfbfb9849b8f4e579a629ecba265`.
  Integrity/extraction dan hash empat EXE/tiga file integrasi lulus melalui
  `qa/installer-payload.ps1`, tanpa mengeksekusi installer.
- Native host/CLI/server dari payload lulus HTTP loopback 524.288 byte dengan
  sesi dan konflik nama. Ini bukan bukti transfer torrent rilis.
- **Transfer torrent payload installer BELUM lulus.** Run pertama multifile
  berhenti sesudah dua pemeriksaan karena foreground keluar dari fixture.
  Guard menghentikan batch, tanpa focus reclaim. Artefak:
  `rdlm-torrent-native-53ca9gwo/report.json` dan
  `rdlm-payload-0.2.22-multifile.json` di temp opencode. Tujuh skenario berikutnya
  tidak dijalankan. Jangan menyebut 117 pemeriksaan debug sebagai bukti rilis.

## Langkah saat pengguna meminta melanjutkan

1. Baca file ini dan kedua README; periksa perubahan lokal serta AGENTS.md.
2. Minta izin desktop eksklusif baru sebelum input native. Jangan sentuh RDLM
   pengguna, profil browser, atau registrasi pengelola unduhan lain.
3. Verifikasi hash installer/payload; jalankan delapan skenario native secara
   serial memakai `--bin-dir` payload dan `--fixture-exe` release local_fixture.
   Hentikan seluruh batch jika guard kehilangan foreground; jangan rebut fokus.
4. Gunakan fixture loopback untuk regresi. Untuk QA peer publik yang diminta
   pengguna, gunakan sumber resmi atau berlisensi terbuka dan folder terisolasi.
5. Lanjutkan gate yang belum dibuktikan sesuai prioritas pengguna di bawah,
   bukan mengklaim dukungan torrent produksi selesai.

## Gate terbuka

- QA native torrent rilis penuh; magnet native terbaru; HTTPS/login native.
- Delivery review saat picker aktif dan matriks penuh panel torrent native.
- Volume uji benar-benar penuh dan power-loss tepat saat syscall jurnal,
  accounting crash-proof,
  storage adversarial menyeluruh, Unicode collision, handle budget agregat,
  serta caller drop tanpa stop.
- Association `.torrent`/`magnet:`, jalur torrent native host/ekstensi belum ada.
- Listing toko browser/ID/URL publik kosong; tidak ada publikasi.
- `cargo fmt --all -- --check` melaporkan format source GUI yang sudah ada;
  jangan reformat massal atau menimpa staging/perubahan pengguna.

## Lingkungan QA

Temp: `%LOCALAPPDATA%\Temp\opencode`.
Python: subfolder `rdlm-desktop-qa-venv\Scripts\python.exe`.
Payload: subfolder `rdlm-installer-0.2.22-payload\extracted\{app}`.
Fixture: `rust/target/release/examples/local_fixture.exe`.
Izin desktop sesi sebelumnya sudah berakhir; bukan izin untuk sesi berikutnya.
