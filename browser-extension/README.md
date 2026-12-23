# RDM untuk browser Chromium Windows

## Daftar link di halaman

Kalau halaman punya minimal dua link file (atau sepuluh link termasuk gambar), tombol mengambang berubah jadi **N file di halaman**. Klik untuk memilih file yang mau diunduh. Magnet dan `.torrent` dibuka sebagai tinjauan di aplikasi RDM. Tidak ada yang diunduh sebelum dipilih. Link tanpa ekstensi file belum terbaca. Fitur ini untuk Chrome, Edge, dan Brave.

YouTube Shorts memakai tombol yang sama seperti video YouTube biasa, termasuk di Firefox.

## Deteksi media (0.2.54)

Untuk media HTTPS dari pemutar HTTPS, periksa asal pemutar di popup. Saat memilih **Unduh lewat RDM**, RDM mengirim `Referer` berupa asal pemutar (tanpa path, kueri atau fragmen), `User-Agent` browser dan cookie yang diizinkan untuk URL unduhan. Asal pemutar dapat terlihat oleh CDN dan tujuan pengalihan. Tautan yang ditempel manual tidak membawa konteks pemutar.

Aktifkan penangkap untuk situs yang dipilih melalui popup RDM, lalu muat ulang halaman. Tombol **Unduh dengan RDM** menghitung URL HTTP/HTTPS unik dari pemutar video dan audio di halaman utama. Pilih media untuk membuka konfirmasi. Tombol × menyembunyikan panel sampai halaman dimuat ulang. YouTube tetap memakai panel khusus.

Untuk iframe, izinkan situs utama dan domain pemutar, lalu muat ulang. Hasil muncul di satu panel. Saat pemutar memakai `blob:`, RDM mencari kandidat berakhiran `.m3u8` atau ekstensi media di catatan pemuatan halaman. Putar video agar sumbernya terlihat. Kandidat dapat berasal dari pemutar lain dalam dokumen yang sama. Filter iklan dan segmen tidak sempurna.

Deteksi lokal tidak meminta media ke server. URL lengkap, termasuk parameter sementara, diteruskan di dalam ekstensi untuk konfirmasi. MPD dan media dengan MediaKeys tidak didukung. HLS memerlukan URL `.m3u8` yang didukung RDM. Kemunculan URL belum menjamin sumber dapat diunduh.

## Draft source 2026-11-20, sesi pengembangan HTTP loopback

Sesi browser kini didukung untuk HTTPS serta HTTP `localhost`, IPv4
`127.0.0.0/8`, dan IPv6 `[::1]`. Persetujuan unduhan tetap meminta izin cookie
browser sebelum pembacaan sesi; HTTP LAN/publik, host mirip `localhost.evil`,
dan URL berkredensial tidak mendapat sesi. Cookie partitioned tetap diabaikan.
Popup 520 × 640 dan desain sebelumnya tidak diganti.

Engine menolak downgrade HTTPS serta perpindahan origin dari HTTP loopback,
termasuk perubahan host, skema atau port. Redirect path dalam origin sama
tetap berjalan. Pembentukan Referer otomatis reqwest dimatikan; Referer
eksplisit tetap hanya berasal dari consent same-origin ekstensi.

Bukti fixture autentikasi loopback: source ekstensi dan binary debug baru
lulus 60/60 pemeriksaan E2E Chrome 154, Edge 157, Brave 158 berjendela nyata,
tanpa page error (`rdm-approval-ui-qa-rmy3a8uz` di temp QA). File tanpa cookie
mengarahkan ke login; dengan cookie fixture, approval menghasilkan tepat
514.052 byte, nama server, dan kiriman sekali setelah klik ganda. Host QA
dihapus dan engine terisolasi dihentikan. Tes Rust redirect nyata membuktikan
cookie bertahan pada redirect path lokal, tetapi port lain tidak dihubungi.
Tes kebijakan juga mencakup IPv4/IPv6 dan downgrade skema pada port sama.

Belum rilis atau instalasi produksi; paket 0.2.24 lama tidak memuat fix ini.
Endpoint AIO Tools asli dan ID 60 belum dicoba ulang. Profil utama dan cookie
pengguna tidak dipakai untuk QA. Dukungan localhost memerlukan pembaruan
ekstensi; perlindungan redirect baru memerlukan pembaruan engine juga.

## Draft source 2026-11-20, attachment navigasi async

Jalur attachment menjaga dokumen sumber tetap utuh melalui bridge 204 bermime
HTML. Informasi berada di tab terpisah; persetujuan memakai popup 520 × 640.
Keduanya hanya membawa token di alamat. Setelah RDM mengakui penerimaan dan
status `accepted` tersimpan, informasi ditutup dan tab sebelumnya diaktifkan
tanpa reload. Menutup informasi/popup sebelum kiriman atau membatalkan menutup
capture tanpa mengunduh. Status belum pasti tidak dianggap diterima; jangan kirim
ulang sebelum memeriksa RDM. Informasi yang sudah berpindah URL tidak ditutup paksa.

Probe penjagaan sumber lulus 21 pemeriksaan Chrome/Edge/Brave
(`rdm-source-probe-rn7w43tc/report.json`); E2E produksi
`rdm-approval-ui-qa-9uj55bzk/report.json` membuktikan file tepat 514.052 byte,
kiriman sekali, penutupan informasi dan fokus pada dokumen sumber yang sama.
Ini bukan pengujian ulang situs nyata atau profil asli. Runner lifecycle terbaru
lulus 81/81 pemeriksaan Chrome/Edge/Brave (`rdm-approval-ui-qa-mmtfxxmf`):
batal/tutup kedua permukaan, alarm kedaluwarsa nyata, restart/reopen tanpa duplikasi,
error host QA nyata yang memblokir resend, dan dua capture bersamaan tanpa cross-close.
Nol page errors; host QA dihapus dan engine terisolasi dihentikan.

Belum dirilis; installer dan ZIP 0.2.24 belum memuat perubahan ini.
Capture global dengan izin HTTP/HTTPS penuh memakai rule respons
`Content-Disposition: attachment` untuk navigasi GET main-frame, termasuk
countdown tanpa aktivasi pengguna dan `window.open` async. Minimum Chromium
128. POST, subframe, respons service worker sintetis, dan unduhan tanpa header
attachment tidak dicakup rule ini; fallback sebelumnya tetap tersedia.
Mode situs saja tetap memakai hook sebelumnya. Pengecualian rule berlaku
pada domain sumber dan tujuan beserta subdomainnya.

Source lulus 112 tes ekstensi dan fixture Chrome 154 terisolasi:
ketiga pemicu membuka persetujuan tanpa membuat unduhan Chrome; tombol
fallback Chrome menyelesaikan tepat satu salinan tanpa loop; global off,
pengecualian sumber, dan navigasi biasa tetap membiarkan Chrome berjalan.
Report: `rdm-attachment-probe-4gllaks3/report.json` di direktori temp QA.
Probe jalur manual/countdown/tab baru juga lulus Brave 158
(`rdm-attachment-probe-3k934ulh`). Probe ringan Edge masih timeout saat
pemuatan; hasilnya bukan kegagalan capture dan tidak dihitung lulus.
E2E native memakai runner terpisah: Chrome 154, Edge 157, Brave 158 lulus
60/60 pemeriksaan dengan payload installer 0.2.24 dan source ekstensi baru
(`rdm-approval-ui-qa-v_crwlj2` dan `rdm-approval-ui-qa-nrmlc2s0`).
Kasus attachment extensionless async melalui redirect membuka persetujuan
sebelum unduhan browser, mengirim tepat sekali setelah klik ganda, lalu
menghasilkan 514.052 byte tepat dengan nama server. Host QA dibersihkan dan
engine terisolasi dihentikan. Opera tidak tersedia pada mesin QA.
Save As Windows dan situs nyata belum diverifikasi end-to-end.

Rule dievaluasi setelah server menerima request awal. Link sekali pakai
bisa sudah terpakai; keberhasilan fixture bukan jaminan redemption ulang.
Tidak ada cookie dibaca atau kiriman native sebelum consent di persetujuan.
URL privat berada pada metadata approval lokal; alamat tab informasi/popup
attachment hanya berisi token. Bridge redirect sementara memakai fragment URL,
bukan query request, dan tidak melakukan commit navigasi.

## Perbaikan lokal 0.2.24, pemulihan aplikasi tertutup

Native host tidak lagi menganggap `app.port` sebagai bukti proses hidup.
File tersebut bisa tertinggal sesudah crash. Wake pada kiriman yang disetujui
memeriksa lock OS; pemilik lock aktif tetap mencegah wake tambahan. Status
pasif tidak membangunkan aplikasi. Popup menampilkan progres sebelum meminta
izin Chrome dan memperingatkan jika pemeriksaan koneksi tidak berhasil.
Ukuran belum diketahui tidak memblokir penerimaan unduhan.

Repro 2026-11-19: host terpasang 0.2.22, konfigurasi QA dengan port basi,
gagal mencapai engine setelah sekitar 11 detik. Source fix lulus tes lock
native dan 109 tes ekstensi. `qa/native-wake-stale-port.py` membuktikan host
debug baru membangunkan server nyata dari payload 0.2.23, menerima kiriman,
dan menghasilkan file loopback empat byte yang cocok; GUI wake dan unduhan
Tailscale asli belum dibuktikan oleh tes ini. Instalasi/profil pengguna tidak
diubah. Installer 0.2.24 selesai dibangun; pemeriksaan integritas, ekstraksi,
metadata, dan hash ketujuh file payload lulus tanpa menjalankan installer
(`rdm-installer-0.2.24-payload/report.json`). Host/server hasil ekstraksi
0.2.24 juga lulus repro port basi dan menghasilkan fixture tepat
(`rdm-stale-wake-u5fouuzi`). ZIP draft 0.2.24 berisi 23 file identik source;
installer unsigned dan listing toko tetap belum tersedia.
Paket hasil ekstraksi dan payload installer 0.2.24 lulus 57/57 pemeriksaan
E2E Chrome/Edge/Brave, tanpa error tercatat; report
`rdm-approval-ui-qa-u9e1wtcn/report.json`. Cancel tidak memulai transfer,
klik ganda mengirim sekali, fallback mengunduh sekali, konflik/replacement
mematuhi consent, dan restart worker mempertahankan global off. Semua host
QA dibersihkan dan engine terisolasi dihentikan. Izin fixture dipasang hanya
pada salinan manifest QA; prompt HTTPS Tailscale asli belum diverifikasi.

Penangkap global dan perbaikan 0.2.23 masih paket lokal, belum terbit di toko.
Pilihan nonaktif tidak direset saat popup dibuka, browser dimulai, atau ekstensi diperbarui.
**Penangkap otomatis** mengatur preferensi global; **Izinkan semua situs** meminta
akses HTTP/HTTPS sekali melalui browser. **Aktif di situs ini** mengatur pengecualian.
Tanpa izin efektif, penangkap tidak dianggap aktif pada situs tersebut.
Migrasi pengguna lama mempertahankan daftar situs penangkap lama. Izin luas yang
pernah diberikan untuk sesi tidak otomatis mengaktifkan penangkap global.
Aktifkan hanya satu penangkap otomatis agar tidak berebut unduhan.
Konfigurasi pengelola unduhan lain tidak diubah RDM.

## Pemasangan pengembangan lokal

Alur berikut hanya pengujian lokal, bukan pengalaman distribusi produksi.
Listing toko dan ID produksi belum tersedia. Installer tidak menjanjikan pemasangan
otomatis sebelum listing dan pengujian empat browser selesai. Chrome, Edge, dan
Brave terdeteksi di mesin pengembangan; Opera belum terdeteksi pada 2026-11-16.

1. Instal RDM 0.2.41 atau lebih baru. Installer mendaftarkan host Chrome dan Firefox untuk akun Windows ini.
2. Buka `chrome://extensions`, aktifkan **Developer mode**, pilih **Load unpacked**.
3. Pilih folder sesuai nama browser di `Ekstensi Browser` pada lokasi instalasi RDM, atau `browser-extension` dari kode sumber. Klik ikon ekstensi untuk membuka koneksi.

Gunakan **Hubungkan Chrome (manual)** hanya untuk ID khusus. Jika host dimiliki pemasangan lain, jangan hapus registrasi secara paksa.

Ikon **Pengaturan** membuka detail ekstensi RDM di Chrome. Status **Terhubung
ke RDM** muncul hanya setelah aplikasi menjawab RPC, bukan sekadar host hidup.
Membuka popup atau menekan **Cek ulang** dapat menjalankan RDM. Selama popup
terbuka, pemeriksaan setiap 15 detik tidak menjalankan ulang aplikasi yang ditutup.

## Penangkapan situs

Google Drive mendapat izin host `https://drive.google.com/*`; registrasi penangkap
mengikuti preferensi global, pengecualian, dan izin browser. Browser dapat meminta persetujuan izin baru.
Setelah Reload ekstensi, muat ulang tab Drive yang sudah terbuka. Endpoint
iframe/window.open Drive dicegat sebelum Chrome memulai unduhan; halaman
preview dan navigasi biasa tetap berjalan. Pengiriman masih menunggu persetujuan.

Buka popup RDM. Pilih **Izinkan semua situs** untuk penangkap lintas situs,
atau aktifkan situs tertentu melalui **Aktif di situs ini**. Muat ulang halaman
yang sudah terbuka. Link file, iframe unduhan yang didukung, dan unduhan cPanel dicegat
sebelum navigasi, sehingga Chrome belum memulai unduhan atau membuka Save As.
Mematikan toggle menghentikan registrasi berikutnya; muat ulang halaman untuk
melepas penangkap yang sudah terpasang.

Perbaikan ekstensi lokal 0.2.23, 2026-11-19:
pengenalan sesi cPanel tidak lagi bergantung nama tema frontend. Endpoint
tetap dibatasi HTTPS, origin dan `cpsess` sama, path `/download`, serta query
`file`. Hook `window.open` dan iframe tersembunyi `download_box_*` tetap
memerlukan aktivasi pengguna. Ini mencakup pola tersebut pada URL Meridian,
bukan bukti bahwa semua mekanisme unduhan Meridian sudah teruji langsung.
Link HTTP/HTTPS beratribut `download` yang dibuat skrip di halaman utama
juga dicegat selama aktivasi pengguna masih berlaku, tanpa mengambil alih
klik programmatic biasa atau URL blob. Preferensi dan pengecualian tetap berlaku.

Jalur unduhan lain membatalkan unduhan Chrome sebelum membuka persetujuan.
`onDeterminingFilename` menahan penentuan nama hanya selama pemeriksaan izin
dan pembatalan, bukan selama pengguna memilih. Fixture Chrome nyata dengan
Save As aktif membuktikan dialog muncul pada kontrol, tetapi tidak pada jalur
capture. Ini bukan jaminan semua situs atau browser. Blob, incognito, unduhan
berbahaya, serta unduhan ekstensi lain tidak diambil alih.

Pilih **Unduh lewat RDM**, **Lanjut di Chrome**, atau **Batalkan unduhan**.
Unduhan Chrome sudah dibatalkan sebelum persetujuan. **Lanjut di Chrome**
membuat permintaan baru hanya atas pilihan eksplisit, sehingga URL sekali pakai
bisa gagal. Jika respons native hilang, periksa daftar RDM sebelum mengulang
atau melanjutkan Chrome.
Konfirmasi penggantian file tetap wajib. **Folder tujuan** kosong memakai folder
bawaan desktop, yang ditampilkan saat aplikasi dapat dihubungi. **Pilih folder…**
membuka dialog Windows; path absolut juga dapat diketik. **Pakai bawaan** menghapus
pilihan khusus. Pilihan berlaku hanya untuk kiriman ini, bukan unduhan Chrome,
dan tidak mengubah folder bawaan aplikasi. Perbarui aplikasi dan ekstensi bersama;
host/aplikasi lama ditolak untuk kiriman dengan folder khusus agar tidak salah tujuan.
Menutup persetujuan atau membiarkannya lima menit tidak mengulang URL otomatis.

## Sesi browser otomatis

Klik **Unduh lewat RDM** atau **Kirim ke RDM** menyertakan sesi HTTPS atau HTTP loopback untuk
host tujuan tanpa checkbox tambahan. Chrome tetap meminta izin cookie/host
jika belum diberikan. Izin ditolak menghentikan kiriman; HTTP LAN/publik tidak
membawa cookie. HTTPS publik tetap dapat dikirim bila tidak ada cookie.

Cookie hanya dibaca untuk URL tujuan; cookie berpartisi belum didukung.
Referer hanya diteruskan bila sumber dan tujuan satu origin, tanpa fragment.
Cookie dikirim ke host lokal RDM dan tidak disimpan ke database unduhan.
Sesudah RDM ditutup, kirim ulang unduhan autentikasi bila diperlukan.
Klik kanan tautan memakai jalur tanpa sesi browser.

Halaman login/HTML bukan file berhasil. Sesi tidak melewati izin akses file
atau menyelesaikan konfirmasi/kuota Google Drive. Pakai URL file asli yang baru.
HLS mendukung playlist media `.ts` tanpa enkripsi. Jangan membagikan cookie
atau URL berisi token pribadi.

## Verifikasi

Tes runtime Chrome memakai cookie HttpOnly asli dan halaman HTTPS sintetis,
termasuk port cPanel 2083. Pengiriman native pada tes browser dimock; tes engine
Rust memeriksa transfer autentikasi terpisah. Bukan klaim E2E pada semua situs.

Regresi source 2026-11-19: 108 tes Node ekstensi lulus. Jalankan
`python qa/early-navigation-e2e.py` dari folder `rust` dengan Playwright
Chromium tersedia. Tiga fixture lokal memakai URL Meridian sintetis:
`window.open`, iframe tersembunyi, dan link `download` programmatic.
Masing-masing menghasilkan satu permintaan persetujuan, nol request file,
nol unduhan browser dan nol page error. Runtime messaging pada runner ini
dimock; bukan pengujian registrasi ekstensi, native host, situs cPanel asli,
atau dialog Save As Windows. Dua regresi Node dan fixture browser gagal
sebelum perubahan source, lalu lulus sesudahnya.

Referensi API: [Chrome downloads](https://developer.chrome.com/docs/extensions/reference/api/downloads).
`onCreated` berjalan saat unduhan dimulai; `pause` hanya menjeda transfer.
`saveAs` merupakan opsi `downloads.download`, bukan properti saran
`onDeterminingFilename`. Tidak ada jaminan penekanan Save As global untuk
unduhan situs pada kontrak API tersebut. RDM memakai penangkapan sebelum
navigasi dan pembatalan sebelum persetujuan, bukan mengubah setelan browser
atau menutup dialog paksa.

Verifikasi source 0.2.31: 129 tes Node lulus. Chrome 154.0.8037.93 headed
lulus E2E persetujuan, native host, engine, pengiriman sekali, konflik file dan
fallback eksplisit. Event nama file yang kehilangan `byExtensionId` kini
memakai state unduhan terbaru agar fallback tidak ditangkap ulang.
Report: `rdm-approval-ui-qa-hlrnfgnl/report.json` di temp opencode.

Runner `qa/browser-capture-e2e.py` juga menguji ekstensi terdaftar yang nyata,
bridge MAIN/ISOLATED, halaman persetujuan, native host dan engine terisolasi.
Run 2026-11-19 memakai source fix dan payload desktop 0.2.22: Chrome
154.0.8037.93, Edge 157.0.4341.60, Brave 157.0.8103.79 lulus 18 pemeriksaan
per browser. Termasuk tiga pola awal, kiriman ganda yang hanya dikirim sekali,
file loopback tepat 514.052 byte, fallback sekali, konflik nama, persetujuan
replacement, global off, worker restart dan kegagalan host. Host QA dibersihkan
dan engine terisolasi dihentikan. Report temp opencode:
`rdm-approval-ui-qa-971ozhbk/report.json`.

Installer desktop tidak mengemas source ekstensi; memperbarui installer saja
tidak memperbarui penangkap di browser. Paket ekstensi tetap draft lokal sampai
listing toko tersedia. Tidak ada publikasi atau perubahan profil pengguna.
Opera, situs Meridian asli, dan dialog Save As OS belum dibuktikan oleh run ini.

Run ulang `rdm-approval-ui-qa-cmmn6vc2/report.json` lulus 19 pemeriksaan
per browser (57 total), menambahkan pengujian global off pada link programmatic
dan pemeriksaan tepat satu jendela persetujuan tanpa jendela browser tambahan.

Paket final lokal 0.2.23: ZIP diekstrak dan dipakai sebagai `--extension`,
bersama `target/release` 0.2.23. Chrome/Edge/Brave kembali lulus 57/57,
tanpa page error. Opera tidak tersedia, bukan lulus. Report temp opencode:
`rdm-approval-ui-qa-ccp_pgen/report.json`. Seluruh 23 file ZIP cocok byte
dengan source runtime, integritas arsip dan manifest 0.2.23 lulus.
Hash payload installer 0.2.23 cocok build release yang dipakai run ini.
