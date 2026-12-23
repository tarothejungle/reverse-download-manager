# Backend BitTorrent RDM

Di RDM 0.2.35, **Kelola > Verifikasi ulang offline** memeriksa hash potongan
BitTorrent v1 yang mencakup file terpilih. Pemeriksaan memakai layout checkpoint
v1 atau v2 yang sudah ada, termasuk byte pendukung pada batas file dan padding.
File dibuka hanya untuk dibaca, lalu dilepas sebelum hasil tampil. Pemeriksaan
tidak membuka sesi BitTorrent, tidak mengubah checkpoint, dan bisa dibatalkan.
Hasil berlaku untuk sesi aplikasi ini. Bila hasil lengkap, **Buka file** aktif;
file yang terdeteksi berubah kemudian harus diperiksa ulang sebelum dibuka.

CLI, RPC, dan REST menerima sumber untuk ditinjau di GUI. Native host, ekstensi,
asosiasi `.torrent`/`magnet:`, dan DHT belum tersedia untuk Torrent. Lihat
[catatan handoff](HANDOFF.md) untuk hasil pengujian per versi dan batasnya.

## Review sebelum jaringan

### Layout seleksi baru

Torrent baru memakai checkpoint versi 2. File terpilih tetap memakai path
metadata; file non-padding tak dipilih memakai `.rdlm-piece-cache/<index>.bin`.
Byte pendukung tetap disimpan agar hash piece dan rehash/resume benar, tetapi
path keluaran file yang tidak dipilih tidak dibuat. Cache memakai retained
handles dan pemeriksaan identitas yang sama; jangan hapus cache sebelum selesai
memakai torrent. Nama top-level `.rdlm-piece-cache` dicadangkan dan ditolak
case-insensitive agar metadata tidak berbenturan dengan storage internal.

Checkpoint versi 1 tetap dibaca dengan layout historis tanpa migrasi atau
penghapusan file diam-diam. Cache berukuran logis seluruh file tak dipilih,
bukan cache ringkas byte batas saja; ini belum optimasi ruang disk. Init baru
menetapkan panjang semua file non-padding sebelum receipt pertama, termasuk
cache. Checkpoint v2 lama yang merekam cache nol lalu file-nya sudah tumbuh
tetap ditolak saat restore; tidak ada migrasi atau recovery otomatis yang
melonggarkan pemeriksaan identitas/ukuran.
Fixture multifile lintas piece memverifikasi byte file terpilih, tidak adanya
`nested/skip.bin`, restore selesai/paused, dan penolakan restore ketika file
cache hilang tanpa membuat ulang atau menulis path keluaran yang dilewati.
Catatan QA historis di bawah menggambarkan layout lama sebelum perubahan ini.

`rdlm torrent <sumber>`, RPC `submitTorrentForReview`, dan REST
`POST /torrent-reviews` hanya menerima sumber untuk ditinjau di GUI. REST selalu
memerlukan `X-API-Key`; body ketat hanya `{"source":"..."}`. Receipt
`{"status":"pendingReview","networkStarted":false}` bukan ID transfer. CLI
tidak menyediakan opsi Start/folder/policy, dan membuat path relatif absolut
secara leksikal. Validasi submission tidak memeriksa keberadaan file,
canonicalization, DNS, metadata, atau sesi jaringan.

Inbox satu slot tetap penuh selama polling. **Pakai/Buang** membebaskan slot;
close/drop menolak kiriman berikutnya. Pakai tidak menginspeksi otomatis.
Draf aktif dapat disimpan pada satu slot pemulihan; pemulihan mempertahankan
sumber/folder/peer/policy/seleksi, mereset consent, dan mewajibkan inspeksi ulang.
Preview menyembunyikan path/query HTTPS dan parameter magnet. Daftar torrent,
ID, kontrol, dan selection/bulk tetap terpisah dari HTTP/HLS.

## Verifikasi otomatis terbaru, 2026-11-18

- `cargo check --workspace --all-targets --locked --offline`: lulus.
- `cargo test --workspace --all-targets --locked --offline`: **268/268**,
  tanpa ignored: core 51, GUI 136, server 32, storage 1, backend torrent 48.
- Cache v2 menolak pengganti berukuran sama tanpa menimpa byte pengganti.
  Checkpoint multifile v1 tetap memakai layout lama, termasuk file tak dipilih;
  capture berikutnya tetap v1 dan tidak membuat cache atau migrasi diam-diam.
- Proses baru me-rehash file terpilih dan cache v2 yang sengaja diubah byte-nya
  tanpa mengganti identitas/ukuran. Restore tetap paused dan mendeteksi progress
  parsial; Start eksplisit menyelesaikan ulang lewat peer loopback, byte keluaran
  cocok dan path file tak dipilih tetap tidak ada.
- Proses transfer multifile benar-benar dibunuh setelah progress parsial nyata.
  Proses berikutnya memulihkan checkpoint awal tanpa Start otomatis selama
  observasi 300 ms, lalu Start eksplisit menuntaskan byte terpilih lewat loopback.
  Ukuran receipt awal tidak berubah saat transfer; path file yang dilewati tetap
  tidak dibuat. Tes terfokus lulus lima run beruntun. Ini bukan kill tepat saat
  syscall publikasi checkpoint atau bukti ketahanan kehilangan daya.
- Build GUI/CLI/server debug lulus lewat
  `cargo build -p rdlm-gui -p rdlm-server --bins --locked --offline`.
- Seleksi folder grup mencakup seluruh turunannya dengan status sebagian;
  prefix nama lain tidak ikut terpilih. File/folder tidak dapat diubah saat busy.
- Tombol Batalkan inspeksi membatalkan operasi tanpa menghentikan worker.
  Admission tetap terkunci sampai acknowledgment; retry tersedia sesudahnya.
  Worker nyata diuji menutup tracker loopback, tanpa metadata/payload, lalu
  menerima retry. Exit membatalkan inspeksi sebelum antrean simpan dijalankan.
- Timeout magnet 60 detik diuji durasi nyata dengan tracker loopback diam:
  koneksi ditutup, tanpa metadata/payload, worker menerima retry. Panel egui
  dengan worker nyata menguji cancel dan exit saat request tracker berlangsung,
  lalu inspeksi lokal sukses setelah cancel. Ini bukan QA desktop.
- Panel egui dengan worker nyata menguji magnet sukses pada tema terang/gelap:
  consent sebelum tracker, inspeksi tanpa payload, seleksi multifile, Add paused,
  Start, byte terpilih cocok, exit, restart Saved tanpa jaringan atau consent.
  Seeder/tracker hanya loopback. Ini tidak menggantikan QA jendela native terbaru.
- Enam tes HTTPS memakai TLS loopback dengan CA yang dipasang hanya pada
  builder client tes, tanpa bypass validasi sertifikat atau perubahan trust store.
  Builder produksi/fetch/parser yang sama memeriksa consent sebelum koneksi,
  endpoint token query tanpa akhiran `.torrent`, metadata asli tanpa payload,
  root tak dipercaya, hostname salah, redirect ke HTTPS/HTTP, serta ketiadaan
  Cookie/Authorization/Referer. Cookie dari redirect tidak dibawa request berikutnya.
  Respons declared/chunked di atas 16 MiB ditolak, kandidat tepat 16 MiB diterima
  transport tetapi tetap wajib lolos parser; login/error dan token tidak bocor.
  Body berhenti memicu deadline total 30 detik nyata. Regresi TLS/redirect gagal
  ketika policy masing-masing sengaja dilonggarkan, lalu lulus setelah dipulihkan.
  Ini bukan login situs nyata, forwarding cookie browser, atau HTTPS panel native.
- Suite Python lengkap: **22/22**, tanpa input desktop.
- GUI mencakup urutan Tab/Shift+Tab kedua daftar dan footer pada mode
  tabel/kartu, dua tema, lima viewport termasuk zoom 200%; fokus kembali ke
  pencarian digulir ke layar, dan judul panel memakai tinggi minimum kontrol.
- Tes loopback memakai bridge/RPC nyata untuk review dan exit. GUI menahan
  Close sampai `ExitReady`; worker torrent pada tes tersebut tetap dimock.
  Ini bukan RPC-to-disk E2E atau pengulangan QA native historis di bawah.
- Startup, Start, dan Configure memvalidasi checkpoint semantik yang sama;
  checkpoint invalid tidak boleh menerbitkan default atau memakai generasi lama.
  Startup dengan payload terkunci dan tracker loopback diuji tetap offline.

Versi tetap 0.2.21. Tidak ada packaging/publikasi atau QA desktop baru pada
putaran ini; seluruh batas produksi dan bukti historis di bawah tetap berlaku.

## Percobaan awal QA native, 2026-11-19

Build ulang debug GUI/CLI/server dan `local_fixture` lulus, versi tetap 0.2.21.
Oracle multifile native kini menuntut checkpoint v2, dua seleksi, path file tak
dipilih tidak ada, serta panjang cache/receipt 98.307 byte sejak checkpoint awal. Seluruh
checkpoint diverifikasi ulang saat shutdown. Enam regresi oracle menangkap
receipt nol, cache hilang/terpotong, skipped output, versi/seleksi salah dan
receipt duplikat. Suite Python lengkap lulus **28/28**; kompilasi skrip lulus.

Pada tiga percobaan awal belum ada run native yang lulus. Run pertama
`rdlm-torrent-native-60ib47qq` membuktikan runner lama memberi consent terlalu
awal: mengedit sumber mereset consent dan menonaktifkan Periksa metadata. Runner
diubah agar memeriksa reset lalu memberi consent baru setelah edit/picker.
Run kedua `rdlm-torrent-native-u1i6f75i` berhenti karena panel tidak terbuka lewat
klik; opener sekarang memakai Enter. Perubahan tersebut belum terverifikasi
native: run ketiga `rdlm-torrent-native-braimnmf` mendeteksi foreground asing
sebelum pemeriksaan pertama. Report JSON disimpan di temp opencode.

Tidak ada input atau focus reclaim setelah guard gagal. Fixture dibersihkan,
RDLM pengguna PID 21112 tidak disentuh. Saat itu seluruh batch native berikutnya ditahan
sampai ada izin desktop eksklusif baru. Bukti native historis di bawah tidak
menjadi bukti build cache v2 terbaru; installer dan gate produksi tetap tertunda.

## QA native debug setelah izin desktop baru, 2026-11-19

Delapan run biner debug 0.2.21 lulus **117 pemeriksaan**: multifile,
controls terang/gelap, picker file/folder, active-exit, exit-retry,
interrupt-transfer, serta multifile + active-exit. Selector Saved memakai
`^Tersimpan, belum terhubung \| ` dan dua regresi baru, sehingga teks daftar utama
tidak memenuhi wait panel. Suite Python lengkap lulus **30/30**; full workspace
kembali lulus **268/268**, tanpa ignored.

Multifile membuktikan 262.144 + 196.613 byte terpilih cocok, skipped output
tidak ada, cache/receipt 98.307 byte sejak awal dan layout/seleksi seluruh
checkpoint tetap sama. Controls memverifikasi caps unduh 32 KiB/s dan unggah
restore 16 KiB/s, seeding opt-in, dua Pause/resume dan total unggah 262.144 byte.
Restart mempertahankan policy tetapi mereset consent dan tetap offline.
Picker menguji cancel/pilih; exit/retry, exit aktif dan kill/restore menuntaskan
transfer loopback serta shutdown bersih. Ini bukan kill tepat saat syscall
jurnal, tes kehilangan daya, HTTPS/login native atau magnet native terbaru.

Report di temp opencode: `rdlm-torrent-native-uh51sb6b`, `-qnbvjgkq`,
`-gjdusigj`, `-b2k_smc1`, `-8fnmdcl8`, `-jkzql4bq`, `-tn2of5ij`, `-dmhe7ya_`.
Matriks keyboard/layout daftar/pengaturan debug juga lulus 222 pemeriksaan
dua tema pada wide/narrow/zoom200 (`rdlm-keyboard-qa-pofimpjo/report.json`).
Semua bukti ini masih biner debug, bukan payload installer 0.2.22.

## Sudah tersedia

- Backend `librqbit` 9.1.0, Apache-2.0; terpisah dari engine HTTP.
- Pembuatan sesi memerlukan consent dan folder absolut.
- Inspeksi metadata `.torrent` dari byte, batas 16 MiB, tanpa payload download.
- Pengambilan metadata dari URL HTTPS dinamis, tanpa syarat akhiran `.torrent`.
  Timeout koneksi 10 detik, total 30 detik, batas respons 16 MiB. HTML/JSON,
  status non-2xx, URL berkredensial, dan redirect ditolak. Kandidat bencode
  tetap harus lolos parser torrent dan validasi path melalui `inspect_url`.
  Cookie browser, Authorization, serta Referer tidak diteruskan otomatis.
- API `inspect_magnet`: consent terpisah sebelum resolusi,
  batas input 16 KiB dan timeout 60 detik, list-only tanpa payload. Metadata
  hasil resolusi melewati inspeksi/path policy yang sama. DHT tetap nonaktif;
  magnet tanpa tracker/peer yang dapat ditemukan mungkin tidak bisa diresolusi.
  Fixture magnet valid memakai tracker/seeder loopback, memeriksa info hash dan
  tidak membuat payload. Worker GUI diuji cancel setelah request tracker dimulai;
  koneksi ditutup saat sesi dihentikan. Timeout penuh 60 detik sudah diuji pada
  worker nyata, tetapi belum diulang melalui jendela native terbaru.
- Metadata yang menyatakan symlink ditolak, bukan dibuat sebagai symlink.
- Validasi komponen nama Windows, termasuk traversal, device name, dan ADS.
- Penolakan path duplikat case-insensitive serta benturan file/direktori.
- Batas per torrent: 4096 file, 4096 folder unik, 32 komponen path, dan
  255 unit UTF-16 per komponen. Validasi dilakukan saat inspeksi, sebelum
  storage payload dibuat. Batas ini bukan batas agregat seluruh sesi.
- Penambahan file terpilih dalam keadaan paused; tujuan harus direktori kosong.
- Start/pause dengan monitor otomatis: secara default, selesai teramati lalu
  torrent dijeda. Seeding setelah completion memerlukan opt-in dan consent Start.
- Guard folder Windows menolak symlink/junction/reparse point pada ancestor;
  handle ancestor ditahan tanpa delete sharing sampai shutdown sesi.
- Storage payload khusus memakai `create_new`, menahan handle file tanpa
  write/delete sharing pada Windows, dan tidak membuka ulang path saat I/O.
  Ancestor dikunci dari root ke tujuan sebelum membuka anak. Read/write
  dibatasi ukuran metadata; padding dibaca nol; resize harus sesuai metadata.
  Penghapusan payload dan folder otomatis ditolak.
  File dengan parent sama memakai guard folder bersama; setiap guard tetap
  menahan ancestor sehingga jumlah handle bergantung jumlah folder dan kedalaman.
- Shutdown sesi eksplisit.
- `set_checkpoint_directory` mengikat jurnal terpisah per torrent;
  `shutdown()` menyimpan seluruh torrent terdaftar sebelum menghentikan sesi.
  Jurnal yang belum dikonfigurasi ditolak. Kegagalan simpan membuat sesi
  tetap tersedia untuk retry, torrent yang sudah diproses tetap paused.
  `save_checkpoint` melakukan pause, flush payload dan mengambil identitas
  langsung dari handle storage retained, tanpa melepas lalu membuka ulang path.
   GUI menunggu checkpoint sebelum keluar dan menampilkan error dengan retry.
   Worker Drop tetap best-effort dengan error ke stderr untuk jalur tak terkoordinasi.
- Fondasi resume Windows: `ResumeReceipt` menyimpan path relatif, ukuran,
  volume/file ID, dan creation time. `save_new` tidak mengganti catatan lama;
  JSON dibatasi 1 MiB dan schema/versi divalidasi. `verify` membuka payload
  read-only, memeriksa identitas, menolak hard link/reparse point, serta
  menahan handle dan guard selama `VerifiedPayload` hidup. Tidak ada sesi
  jaringan yang dibuat oleh API receipt.
- `TorrentCheckpoint` menyimpan metadata torrent, indeks file terpilih, receipt
  identitas payload, kebijakan transfer, dan total unggah teramati.
  `checkpoint` memerlukan writable handle sesi
  sebelumnya sudah dilepas. `restore_paused` memvalidasi pilihan dan layout,
  membuka file yang sama tanpa create/truncate, memeriksa identitas pada
  handle writable yang akan dipakai storage, lalu rehash melalui engine.
  `overwrite` tetap false. Restore paused tidak menghubungi tracker; explicit
  start dapat memakai tracker dari metadata. DHT dan LAN discovery tetap nonaktif.
   Restore memerlukan backend yang dibuka dengan consent; startup GUI hanya
   membaca records offline sampai consent dan Start baru.
- `restore_with_peers_paused` menerima paling banyak 128 peer eksplisit
  setelah consent. Port nol, alamat unspecified/multicast ditolak. Peer tidak
  disimpan dalam checkpoint; restore tetap paused, lalu `start` terpisah
   diperlukan untuk transfer. Tracker metadata dapat dihubungi setelah Start;
   DHT dan LAN discovery tetap nonaktif.
- Jurnal `journal::publish/recover` memakai lock OS per folder, menulis staging
  dengan create-new dan `sync_all`, lalu menerbitkan hard link generasi baru.
  Setelah publikasi, jurnal membuang generasi tertua menuju batas 256 sambil
  menyimpan generasi valid sebelumnya. Jika pembersihan gagal atau proses mati,
  generasi tambahan tetap bisa dibaca dan dibersihkan pada penyimpanan berikutnya.
  Recovery mengabaikan staging, melaporkan generasi rusak yang dilewati, dan
  tetap bisa membaca jurnal lama tanpa migrasi. Folder jurnal harus privat,
  absolut, tersedia, terpisah dari payload, dan mendukung hard link.

`start` memasang supervisor completion dengan polling 100 ms. Jeda default terjadi
setelah completion teramati, bukan jaminan nol upload setelah byte terakhir.
Caller wajib menjalankan `stop().await` sebelum melepas backend; Drop bukan
pengganti shutdown async. Upload selama download tetap mungkin; alamat IP
terlihat oleh peer. DHT dan discovery LAN dinonaktifkan
pada sesi backend awal. Tracker torrent dapat dipakai setelah start.

## Kebijakan transfer dan statistik

`TransferPolicy` menyimpan opt-in seeding serta batas payload unduh/unggah per
torrent. Checkpoint lama tanpa field ini memakai default: seeding nonaktif dan
kecepatan tanpa batas. GUI menerima angka bulat KiB/s: 0 tanpa batas, nilai
nonnol minimum 16 dan maksimum 4.194.303. Batas berasal dari
`AddTorrentOptions.ratelimits`, mengizinkan burst awal, dan tidak membatasi
trafik protokol. API publik librqbit 9.1.0 tidak menyediakan perubahan limiter
per torrent yang sedang aktif.

Pengaturan hanya bisa disimpan saat paused atau offline. Worker mengambil
checkpoint dari handle retained, menerbitkan generasi baru, lalu menghentikan
sesi lama. Pengaturan baru berlaku pada Start berikutnya. Gagal publikasi
tidak melepas sesi paused atau menganggap draft sudah tersimpan. Draft yang
belum disimpan memblokir Start. Mengaktifkan seeding memerlukan consent;
menonaktifkannya dapat disimpan tanpa consent jaringan.

Opt-in seeding berjalan sampai Pause, tanpa batas rasio atau waktu. Kebijakan
tersimpan bukan izin jaringan: setiap restart GUI tetap offline dan memerlukan
consent serta Start baru. GUI menampilkan kecepatan payload, total unggah, serta
peer sesi aktif/menghubungkan/dikenali dan seeder aktif. Statistik peer live
tidak tersedia saat paused atau offline.

Counter unggah bawaan engine kembali nol saat Pause. RDLM mengakumulasi selisih
counter yang teramati per interval, termasuk saat pause/capture, lalu menyimpan
total dalam checkpoint. Total ini bukan accounting crash-proof; crash sebelum
publikasi dapat kehilangan observasi terbaru. Ini juga bukan pengukuran seluruh
byte jaringan atau jaminan durable terhadap kehilangan daya.

Pada Start dengan daftar peer eksplisit nonkosong yang berbeda, worker
menerbitkan checkpoint sebelum membuka ulang sesi di proses GUI yang sama.
Daftar yang sama tidak menambah publikasi; input kosong mempertahankan peer
retained. Peer hanya disimpan di RAM, bukan checkpoint, dan Configure melepas
sesi sekaligus membersihkan daftar retained. Validasi maksimum 128 peer,
port nol, unspecified, dan multicast berjalan sebelum pembukaan/penggantian
sesi.

Respons operasi worker mengirim snapshot row terbaru sebelum acknowledgment
sukses atau error. Respons antara Metadata, Added, dan Configured tidak membuka
kembali admission kontrol. Ini menutup celah ketika acknowledgment Start lebih
dulu membuka kontrol dari row Paused lama. Regresi panel memakai relay worker
nyata dengan setiap pesan diperiksa pada frame terpisah; QA native lengkap
kontrol pada dua tema tercatat di bawah. Matriks layout native panel torrent
secara penuh belum dibuktikan.

Field folder tujuan memakai ID widget stabil. Hasil Metadata dapat tampil
sebelum inspeksi selesai menghentikan sesi; hilangnya label busy pada
acknowledgment tidak boleh memutus fokus saat pengguna mengetik path.
Regresi keyboard antar-frame gagal dua kali sebelum fix, lalu lulus. Perluasan
dua tema × lima viewport, termasuk zoom 200%, memeriksa path lengkap,
containment field, serta fokus egui dan AccessKit. Seluruh 15 tes panel lulus
pada 2026-11-17 lewat `cargo test -p rdlm-gui --bin rdlm-gui app::torrent_view::tests`.
Executable GUI debug hasil build ulang juga berhasil Add dengan path folder
persis fixture pada kedua run kontrol native di bawah. Nilai field setelah
ketikan dan sebelum Add sama dengan `expected_folder` pada laporan masing-masing.

Selector native `Seeding .*` sebelumnya cocok dengan row transfer dan petunjuk
seeding. Dua regresi memakai kedua teks UIA dari run gagal: selector harus cocok
hanya dengan row, dan petunjuk tanpa row tidak boleh meloloskan wait. Keduanya
gagal sebelum fix, lalu lulus dengan `^Seeding \| ` yang dipakai ketiga wait.
Teks sumber regresi berasal dari `rdlm-torrent-native-ehi9atf5/failure-uia.txt`.
Pemeriksaan kontrol aktif-disabled tetap sama. Suite observer/guard/visibility
Python lulus 11/11 lewat `python -m unittest test_torrent_observer
test_desktop_guard test_desktop_visibility` dari `qa` pada 2026-11-17.
Suite Python lengkap `python -m unittest discover -s qa -p 'test_*.py' -v`
juga lulus 22/22 dari folder `rust`.

## QA kontrol GUI native 2026-11-17

`qa/torrent-native.py --transfer --controls --theme light` dan varian
`--theme dark` masing-masing lulus 19/19 pada executable GUI debug 0.2.21.
Artefak berada di `%LOCALAPPDATA%/Temp/opencode/`, dengan `report.json`,
screenshot, jurnal checkpoint, serta sampel receiver `probe-stats.jsonl`.

| Tema | Pemeriksaan | Unduh 256 KiB, cap 32 KiB/s | Unggah sisa 160 KiB, cap 16 KiB/s setelah restore | Folder laporan |
| --- | --- | --- | --- | --- |
| Terang | 19/19 | 8,26 detik | 9,31 detik | `rdlm-torrent-native-lzcfan50` |
| Gelap | 19/19 | 8,26 detik | 9,36 detik | `rdlm-torrent-native-5y9qik_9` |

- Consent membuka inspeksi lokal; Add menyimpan payload paused dengan cap
  32 KiB/s, seeding nonaktif, dan total unggah nol. Start memakai peer loopback
  baru tanpa restart GUI. Peer/seeder aktif nonnol dan kontrol policy/Start
  nonaktif selama transfer; 262.144 byte unduhan cocok dan auto-pause teramati.
- Seeding opt-in disimpan saat paused. Dua interval Start/Pause menghasilkan
  total kumulatif `[49152, 98304]`, masing-masing sama dengan `fetched_bytes`
  receiver. Kontrol tetap disabled pada interval kedua. Pause memutus peer dan
  payload receiver tidak berubah selama observasi 0,5 detik.
- Configure ke cap unggah 16 KiB/s mempertahankan total, lalu restart tetap
  offline. Clock payload independen memenuhi oracle minimum 8 detik untuk
  163.840 byte tersisa, dengan allowance burst 16 KiB dan toleransi 1 detik.
  Receiver memverifikasi seluruh payload; sumber yang opt-in tetap Seeding
  sampai Pause. Ini pengukuran cap payload, bukan batas keras trafik jaringan.
- Pause akhir menyimpan tepat 262.144 byte. Seeding dapat dimatikan tanpa
  consent jaringan. Ketiga restart mempertahankan kebijakan/total offline dan
  Start tetap memerlukan consent baru. GUI exit berkode 0, marker `app.port`
  hilang, exit offline tidak menambah generasi, dan probe berhenti normal.

Pemeriksaan artefak terpisah menemukan sembilan generasi pada masing-masing
run, dengan total unggah `[0, 0, 0, 0, 49152, 98304, 98304, 262144, 262144]`.
Checkpoint terakhir menyimpan seeding nonaktif, unduh 32 KiB/s, dan unggah
16 KiB/s. Payload sumber/receiver sama persis, receiver akhir memiliki nol
peer aktif dan `progress_bytes == fetched_bytes == 262144`. Fixture tanpa
tracker publik, DHT, atau discovery LAN; tidak ada game atau peer publik.
Ini tidak membuktikan accounting crash-proof, power loss, atau distribusi produksi.

## Regresi source build 2026-11-17

- `cargo test --workspace --all-targets`: 201/201, terdiri dari 51 tes core,
  101 GUI, 14 server, 1 storage, dan 34 backend torrent. Semua lulus tanpa tes
  ignored. Tes panel 15/15 termasuk fokus folder pada dua tema × lima viewport.
- `cargo check -p rdlm-gui -p rdlm-torrent --all-targets`: lulus.
- Suite Python lengkap: 22/22, termasuk dua regresi selector dan pemeriksaan
  observer, ownership, visibilitas fokus, serta cleanup headed yang dimock.
- `qa/desktop-keyboard.py`: 222 pemeriksaan lulus, dua tema × wide/narrow/zoom200.
  Laporan `rdlm-keyboard-qa-hczw3rgu/report.json` di direktori temp opencode.
  Semua 48 pemeriksaan pixel fokus lulus, delapan per kasus; DPI 120 dan rasio
  tinggi kontrol pada zoom 200% terukur 2,0. Sort/filter menutup popup dan
  memulihkan fokus; Save mengubah konfigurasi QA, Tutup catatan menghapus notice,
  Jeda/Mulai mengubah status antrean dan siklus Tab melewati tombol nonaktif.
  Ini baseline aplikasi utama, bukan matriks native penuh panel torrent.

Putaran ulang transfer native 2026-11-17 memakai tema terang. `--transfer` lulus 9/9
pada `rdlm-torrent-native-8fe_uz46/report.json`. Batch serial berhenti pada
`--transfer --multifile` setelah satu pemeriksaan: wait metadata timeout,
lalu capture guard menemukan fokus di luar RDLM. Laporan:
`rdlm-torrent-native-4z43lqc0/report.json`. Tidak ada input atau perebutan fokus
setelah guard gagal. Log native kosong; tidak ada UIA/screenshot kegagalan
karena capture aplikasi lain ditolak. Replay inspeksi backend pada fixture
yang sama berhasil dalam 1,35 detik, menampilkan ketiga nama file tanpa payload;
ini tidak menentukan penyebab timeout GUI. Varian active-exit, exit-retry,
interrupt-transfer, serta multifile + active-exit tidak dijalankan pada batch
2026-11-17 itu. QA desktop dihentikan; izin eksklusif baru diberikan pada
2026-11-18 untuk putaran berikutnya.

Cakupan persen tes tidak diukur. Hasil ini memakai source build debug, bukan
installer atau ekstensi toko; versi tetap 0.2.21 dan gate rilis 0.2.22 belum terpenuhi.

## QA ulang native 2026-11-18

Setelah izin desktop eksklusif baru, multifile dijalankan sendiri, lalu empat
varian keluar/interupsi secara serial. Kelimanya lulus 60/60 pada executable
GUI debug 0.2.21, tema terang, tanpa perubahan kode Rust atau pelonggaran guard.
Setiap perintah memakai `qa/torrent-native.py --transfer` ditambah varian di
tabel. Artefak berada di `%LOCALAPPDATA%/Temp/opencode/<folder>/report.json`.

| Varian | Pemeriksaan | Checkpoint akhir | Folder laporan |
| --- | --- | --- | --- |
| `--multifile` | 13/13 | 3 | `rdlm-torrent-native-rc6y0svb` |
| `--active-exit` | 11/11 | 4 | `rdlm-torrent-native-i691_8dn` |
| `--exit-retry` | 10/10 | 3 | `rdlm-torrent-native-y0a8l1bv` |
| `--interrupt-transfer` | 11/11 | 3 | `rdlm-torrent-native-6m7xghe7` |
| `--multifile --active-exit` | 15/15 | 4 | `rdlm-torrent-native-j_xt5ulz` |

Timeout metadata pada batch 2026-11-17 tidak terulang, tetapi penyebab timeout
GUI tersebut belum ditentukan; run hijau ini bukan bukti akar masalah telah diperbaiki.

- Kedua varian active-exit keluar saat payload root masih parsial; RPC exit
  berkode 0 dan GUI menyimpan checkpoint kedua. Restart tetap offline sampai
  consent dan Start baru, kemudian transfer selesai, Pause, dan exit normal
  menyimpan checkpoint keempat.
- Interrupt-transfer membunuh proses saat payload parsial; checkpoint awal
  tetap satu. Restart tetap offline sampai consent/Start baru, lalu byte cocok,
  auto-pause, Pause manual, dan exit normal menyimpan checkpoint ketiga.
- Exit-retry memindahkan folder jurnal fixture setelah Pause, lalu RPC exit
  memicu pesan gagal simpan dan tombol `Coba simpan lagi`. GUI tetap hidup;
  pemulihan folder dan retry keyboard menghasilkan checkpoint ketiga serta
  exit kode 0. Layanan bridge HTTP/RPC sudah ditutup sebelum retry ini.

Pemeriksaan artefak terpisah pada kelima run memverifikasi jumlah checkpoint
di tabel dan seleksi yang sama di setiap generasi: `[0, 2]` untuk multifile,
`[0]` untuk single-file. Seluruh payload root 262.144 byte dan kedua payload
nested terpilih 196.613 byte sama persis dengan sumber fixture. Kebijakan
seeding tetap nonaktif, caps tanpa batas, dan total unggah setiap checkpoint
nol. Path folder sebelum Add persis fixture kosong; marker `app.port` hilang
setelah exit akhir, dan folder jurnal exit-retry sudah dipulihkan.

Pada kedua run multifile, file `nested/skip.bin` tetap dibuat berukuran
98.307 byte dan berisi tiga byte nonnol pada batas piece; seleksi bukan janji
file yang dilewati tidak dibuat atau sama sekali tidak ditulis. Seeder loopback
tanpa tracker publik, DHT, atau discovery LAN. Kill setelah byte parsial teramati
bukan kill tepat saat syscall write/publikasi checkpoint atau bukti ketahanan
kehilangan daya. Tidak ada input desktop atau pekerjaan background tersisa
setelah batch ini.

`cargo test --workspace --all-targets` lulus ulang 201/201 tanpa ignored pada
2026-11-18 (core 51, GUI 101, server 14, storage 1, torrent 34). Suite Python
`python -m unittest discover -s qa -p 'test_*.py' -v` juga lulus ulang 22/22.
`cargo check -p rdlm-gui -p rdlm-torrent --all-targets` lulus. Log native kelima
run kosong; SHA-256 GUI, CLI, dan seeder fixture tidak berubah sebelum/sesudah
batch. AST tiga file Python QA dan whitespace-nya lulus, termasuk whitespace
README ini yang untracked dan tidak tercakup oleh `git diff --check`.
Persentase coverage tidak diukur. Ini bukti source build debug, bukan installer
siap tester; versi tetap 0.2.21 dan gate rilis 0.2.22 belum terpenuhi.

## Bukti awal 2026-11-17

Dua puluh tujuh tes lulus (termasuk entrypoint subprocess fixture). Fixture dua sesi BitTorrent bertukar 262.144 byte melalui
`127.0.0.1`, hasil file sama persis. DHT, tracker, dan discovery LAN nonaktif.
Downloader fixture memakai wrapper RDLM: add paused, start, byte cocok, lalu
status otomatis menjadi Paused. Seeder memakai engine dependensi. Ini bukan
QA GUI atau resume persisten. Tes Windows membuktikan rename tujuan diblokir
selama guard hidup dan junction ancestor ditolak tanpa menulis targetnya.
Regresi storage membuktikan file sisipan tidak tertimpa, junction subfolder
tidak menerima payload, handle menolak penghapusan/penulisan eksternal, dan
`take()` memindahkan storage tanpa membuka ulang file. Operasi di luar batas,
overflow offset, ID tidak valid, serta resize berbeda dari metadata ditolak.
Torrent lengkap dimulai ulang dalam sesi sama, lalu kembali otomatis paused
dengan isi file tetap cocok. Ini bukan bukti resume setelah restart aplikasi.
Fixture seeder dibatasi 65.536 byte/detik agar pause terjadi saat transfer
masih parsial. Status menjadi Paused, progres tetap selama observasi 300 ms,
lalu resume menuntaskan payload yang sama. Tes batas metadata mencakup jumlah
file, jumlah folder, kedalaman path, dan panjang komponen UTF-16. Guard parent
yang sama terbukti tidak bertambah untuk file kedua.
Receipt diuji roundtrip simpan/baca, penolakan overwrite catatan, penguncian
payload terverifikasi, file pengganti berukuran sama, file hilang/berubah
ukuran, hard link, traversal, JSON rusak/versi salah, serta catatan lebih 1 MiB.
Identitas dan ukuran bukan hash isi: perubahan isi berukuran sama pada file
yang identitasnya tetap harus ditemukan pemeriksaan piece hash engine nanti.
`capture` memerlukan handle writable storage sudah dilepas. Catatan lokal bukan
bukti tepercaya bila penyerang juga dapat mengubah catatan tersebut.
Checkpoint diuji simpan/baca dan restore pada sesi backend baru: payload lengkap
tetap paused dan selesai; satu byte yang dikorupsi tanpa mengubah ukuran atau
identitas file terdeteksi rehash sebagai belum selesai. File pengganti ditolak
oleh jalur restore tanpa menimpa isinya. Ini belum QA restart proses aplikasi
RDLM. Fixture transfer parsial sekarang menghentikan dan melepas sesi
downloader, menyimpan checkpoint, membuat sesi baru, lalu restore dengan peer
loopback eksplisit. Tanpa consent ditolak; restore tetap paused dan progres
tetap selama 300 ms. Setelah `start`, transfer menuntaskan 262.144 byte dengan
hasil cocok, lalu otomatis paused. Tracker sengaja tetap nonaktif pada handle
restore. Fixture tracker loopback terpisah membuktikan tidak ada request selama
restore paused dan announce diterima setelah explicit `start`. Pada librqbit
9.1.0, field `AddTorrentOptions.disable_trackers` tidak diterapkan; jangan
mengandalkannya sebagai batas jaringan. DHT tetap tidak tersedia.
Checkpoint JSON dibatasi 100 MiB (metadata byte terserialisasi sebagai array),
receipt terpisah 1 MiB. Tes jurnal mensimulasikan staging terpotong dan
generasi final rusak: generasi lama tetap dapat dipulihkan, publikasi
berikutnya memakai nomor baru. Uji transfer parsial memakai publish/recover
jurnal sebelum restore dan melanjutkan transfer. Proses test anak terpisah
berhasil restore payload lengkap, juga melanjutkan payload parsial melalui
peer loopback sampai byte cocok. Proses anak yang memegang payload paused
dibunuh, lalu proses berikutnya berhasil restore checkpoint yang sama.
Ini bukan kill saat penulisan payload/checkpoint atau restart GUI produksi.
Belum pengujian kehilangan daya; flush direktori/ketahanan rename filesystem belum
dibuktikan. Jurnal bukan batas keamanan terhadap penulis lokal berbahaya.
Fixture HTTP loopback menguji pengambil metadata dinamis dan respons gagal;
bukan bukti endpoint HTTPS situs nyata atau login situs.

`cargo test -p rdlm-torrent --all-targets`

Contoh inspeksi terpisah:

`cargo run -p rdlm-torrent --example torrent -- inspect fixture.torrent C:/QA/torrent`

Contoh transfer untuk QA: folder payload harus kosong dan folder jurnal harus
sudah tersedia di lokasi terpisah dari payload:

`cargo run -p rdlm-torrent --example torrent -- download fixture.torrent C:/QA/payload C:/QA/journal 0 --consent`

`cargo run -p rdlm-torrent --example torrent -- resume C:/QA/journal C:/QA/payload 127.0.0.1:5000 --consent`

Contoh mencatat identitas sebelum start; Ctrl+C dan completion menjalankan
shutdown/checkpoint. Alamat peer resume harus milik fixture yang diizinkan.
Contoh telah dikompilasi; interaksi Ctrl+C executable contoh belum diuji E2E.

## Belum selesai

Multifile GUI 2026-11-17: `qa/torrent-native.py --transfer --multifile`
lulus 13/13 (`rdlm-torrent-native-r_s5272e/report.json`). Varian tambahan
`--active-exit` lulus 15/15 (`rdlm-torrent-native-0n1uit65/report.json`).
Metadata berisi file root dan dua file nested; keyboard membatalkan `skip.bin`,
checkpoint menyimpan tepat dua indeks, restart offline membutuhkan consent baru,
file root 262.144 byte dan nested 196.613 byte cocok. Varian active-exit keluar
saat payload root parsial, restart lagi, lalu transfer selesai dan seleksi sama
di seluruh checkpoint. File yang dilewati tidak berisi payload penuh, tetapi
tetap dapat dibuat dan menerima byte batas piece oleh storage saat ini.
Artefak berada dalam direktori temp opencode. Workspace all-targets lulus.

QA native transfer aktif 2026-11-17:
`qa/torrent-native.py --transfer --active-exit` lulus 11/11. Exit normal setelah
byte parsial teramati menyimpan checkpoint kedua; restart tetap offline sampai
consent dan Start baru, lalu seluruh 262.144 byte cocok, auto-pause, dan exit
normal berikutnya menyimpan checkpoint keempat. Bukti:
`rdlm-torrent-native-xqu9erun/report.json` dalam direktori temp opencode.
`qa/torrent-native.py --transfer --interrupt-transfer` juga lulus 11/11:
proses dibunuh saat payload parsial, checkpoint awal tetap tersedia, restart
offline dan resume sampai byte cocok, lalu Pause dan exit normal berhasil.
Bukti: `rdlm-torrent-native-lbbo6cr1/report.json`. Seeder hanya loopback.
Penghentian terjadi setelah perubahan byte teramati, bukan instrumentasi kill
tepat di tengah syscall write; power loss dan interupsi publikasi checkpoint
belum dibuktikan oleh kedua run ini.

Shutdown GUI 2026-11-17: checkpoint semua job disimpan sebelum sesi torrent
dihentikan. Gagal simpan mempertahankan GUI dengan pesan dan tombol retry;
job yang sudah diproses dapat tertinggal paused. Worker Drop tetap jalur
best-effort, bukan pengganti shutdown terkoordinasi.
`qa/torrent-native.py --transfer --exit-retry` lulus 10/10: transfer loopback
262.144 byte cocok, pause, folder jurnal sengaja dipindahkan, RPC exit,
error simpan terlihat dan proses tetap hidup, folder dipulihkan, retry keyboard,
checkpoint ketiga, exit kode 0 dan `app.port` bersih. Bukti native:
`rdlm-torrent-native-jjxw8h6n/report.json` dalam direktori temp opencode.
RPC exit tetap menutup bridge HTTP/RPC lebih dahulu; kegagalan checkpoint
mempertahankan jendela pemulihan, bukan seluruh layanan RDLM tetap aktif.
Ini belum bukti keluar saat transfer aktif, kill saat write, atau power loss.

Picker native Windows ditambahkan 2026-11-17: tombol file `.torrent` dan
folder tujuan berjalan di thread terpisah, tanpa inspeksi otomatis atau consent
otomatis. Batal mempertahankan input; pemilihan sumber membuang seleksi metadata
lama. Path terpilih tetap melewati validasi backend saat inspeksi/tambah.
`qa/torrent-native.py --transfer --pickers` membuktikan kedua dialog bisa
dibatalkan dan memilih path, lalu download 262.144 byte cocok dan auto-pause.
Run berhenti sesuai foreground guard sebelum Pause manual karena fokus keluar
RDLM; bukan hasil lulus penuh. Bukti ada di
`rdlm-torrent-native-c2s391_f/report.json` dalam direktori temp opencode.
GUI 80/80 tes dan `cargo test --workspace --all-targets` lulus setelah perubahan.

Regresi backend 2026-11-17: fixture multifile dengan panjang tidak sejajar
piece berhasil mentransfer dua file terpilih, melewati batas piece bersama file
yang dilewati, lalu checkpoint dan restore paused dengan hasil byte cocok.
Start sekarang menunggu inisialisasi agar panggilan segera setelah add tidak
diam-diam tertinggal paused. Bukti GUI terpisah tercatat di atas. Storage masih
membuat file non-padding yang tidak dipilih; byte batas piece juga dapat ditulis
ke file tersebut. Seleksi bukan jaminan file yang dilewati tidak dibuat.

Bukti native Windows 2026-11-17: `qa/torrent-native.py --transfer` lulus
9 pemeriksaan. GUI menginspeksi fixture lokal, menambah paused, dibunuh setelah
checkpoint awal, dibuka ulang offline dengan consent reset, lalu restore/start
via keyboard ke seeder loopback. Seluruh 262.144 byte cocok dan completion
auto-pause teramati. Pause menerbitkan checkpoint kedua; `rdlm.exe exit`
mengakhiri proses dengan kode 0, checkpoint ketiga dan pembersihan `app.port`.
Ini belum bukti kill saat write, multifile, picker, atau seluruh matriks tema/zoom.
Seeder QA `cargo build -p rdlm-torrent --example local_fixture` hanya listen
di loopback, tanpa DHT/tracker/LAN discovery, dengan umur maksimum 180 detik.

- QA timeout penuh dan retry setelah pembatalan magnet di GUI native. Transfer
  magnet publik sampai selesai sudah lulus di Windows Sandbox 0.2.36.
- Alur HTTPS situs berautentikasi dan panel native. Redirect tetap ditolak;
  tes TLS loopback tidak membuktikan login situs atau persetujuan tujuan baru.
- Matriks layout/zoom panel torrent secara native; kontrol/statistik, cap,
  dan persistence pada layout default dua tema sudah diuji di atas.
- Native host, ekstensi dan association `.torrent`/`magnet:` produksi. Review
  CLI/RPC/REST sudah tersedia; antrean dan ID torrent tetap terpisah dari HTTP/HLS.
- QA kehilangan daya. Penghentian proses saat staging atau rotasi checkpoint
  dan retry setelah volume NTFS penuh sudah diuji di Windows.
- Pilihan batas rasio/waktu seeding sebagai pengembangan tambahan; opt-in seeding
  sampai Pause dan batas payload per torrent sudah tersedia.
- Audit race filesystem adversarial menyeluruh; tes sisipan deterministik
  bukan bukti containment terhadap seluruh perubahan reparse point.
- Batas agregat sesi dan anggaran handle OS; batas per torrent sudah ada,
  tetapi storage masih menahan setiap file dan ancestor per folder unik.
- Collision Unicode Windows dan lifecycle cancellation saat caller drop tanpa stop.
- QA native terbaru untuk seleksi folder grup serta seluruh tema/zoom. Tes
  headless sudah mencakup grup, batas komponen, status sebagian dan busy locking;
  bukti native multifile/restart di atas mendahului layout cache v2.

Integrasi backend di luar RDM tetap perlu memvalidasi tujuan penyimpanan dan
meminta persetujuan sebelum membuka sesi. Jangan gunakan `overwrite:true`
untuk menyiasati penolakan direktori yang tidak kosong.
