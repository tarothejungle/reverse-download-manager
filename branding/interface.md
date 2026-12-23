# Arah antarmuka RDM

Meja kendali unduhan untuk pengguna Windows dan Chrome. Keputusan utama:
unduhan mana yang dilanjutkan, dijeda, atau didahulukan. Identitasnya tegas,
mandiri, dan terkendali, mengikuti logo B (Jalur Balik) yang disetujui.

Pilihan pengguna 2026-11-14: **A, Clay Presisi**, Nunito Sans.
Revisi susunan 2026-11-14: pengguna memilih **desain B** pada
`clay-comparison-b.html` untuk desktop dan ekstensi. Ini menggantikan
susunan preview A, bukan logo atau pilihan font Clay Presisi.
Desktop memakai filter horizontal tanpa sidebar, tabel selebar ruang kerja,
dan panel antrean ringkas. Ekstensi menempatkan penangkap otomatis di depan,
diikuti kirim URL manual; koneksi aplikasi berada dalam bagian yang dilipat.
Alasan pilihan pengguna: "keliatan lebih bagus". Preview HTML bukan bukti
hasil renderer egui atau ukuran popup Chrome asli.
Dial: **ENERGY 2 / RHYTHM 1 / MOTION 1**.

- Toska mengikuti simbol RDM; mint menjadi aksen kontras pada tema gelap.
  Merah hanya menandai kesalahan dan tindakan penghapusan.
- Tema sistem menjadi pilihan awal baru; pilihan terang/gelap yang tersimpan
  tetap dipakai. Preferensi ekstensi terpisah dari desktop.
- Nunito Sans dibundel lokal dengan SIL OFL 1.1. Bentuk lembut mendukung clay
  tanpa memakai huruf dekoratif untuk nama file. Judul memakai instansi
  statis SemiBold (wght 600) karena egui tidak membaca sumbu variabel;
  halaman web memakai bobot variabel langsung. Monospace hanya untuk alamat
  teknis; fallback egui tetap tersedia.
- Putih kapur dan arang mineral menjadi permukaan. Bayangan tipis hanya pada
  panel kontrol dan dialog, bukan setiap baris. Batas dan fokus tetap eksplisit.
- Antrean menjadi satu bidang kontrol, bukan empat kartu statistik. Ringkasan
  aktif, menunggu, dan kecepatan berasal dari snapshot engine.
- Filter berada dekat daftar; tindakan massal terpisah dari kontrol antrean.
  Jeda antrean mempertahankan FIFO, sedangkan jeda item mengeluarkan item dari FIFO.
- Setiap baris memperlihatkan nama, status, dan progres. Klik ganda membuka file
  selesai; Enter/Spasi memiliki aksi yang sama. Klik kanan atau Shift+F10 membuka
  tindakan termasuk Detail, sehingga tidak ada kolom tindakan inline yang mengambil
  ruang nama. Target fokus 44 px berada pada baris nama; seluruh badan kartu
  menerima gesture pointer tanpa mengambil alih checkbox.
  URL lengkap yang mungkin mengandung token hanya muncul di detail yang dibuka.
- Jarak 8/16/24 px memisahkan kontrol, baris, dan bidang kerja. Sudut 10 px pada
  kontrol dan 16 px pada dialog membedakan permukaan tanpa bentuk kapsul.
- Dialog memakai satu lapisan modal agar tindakan di belakangnya tidak terpicu.
  Fokus awal berada pada input atau Batal, bukan pada tombol penghapusan.
- Daftar unduhan dapat digulir dengan keyboard: PageUp/PageDown berpindah
  halaman, Home/End menuju puncak dan dasar daftar. Saat kotak cari memegang
  fokus, Home/End tetap memindahkan kursor teks dan tidak menggulir.
- Tata letak menyusun ulang kontrol ketika ruang tidak cukup; tidak ada sidebar
  tetap yang mengambil ruang daftar pada jendela sempit. Target kontrol 44 px.
- Batas kompak: di bawah 500 px header/footer memangkas margin, ikon, dan
  subjudul agar daftar tetap dapat dipakai pada 380 px; daftar menyusun metadata
  ke kartu ketika tabel tidak muat. Toolbar dan footer mengukur kontrol serta
  teks aktual sebelum memilih susunan sejajar atau bertumpuk, agar resize/zoom
  tidak bergantung pada perkiraan panjang label.
- Gerak dekoratif tidak dipakai. Progres berubah hanya ketika snapshot engine
  berubah, sehingga nama file dan posisi tombol tetap mudah diikuti.

Tidak ada kontrol untuk jadwal, pembatas kecepatan, kategori, atau deteksi video
karena fitur tersebut belum tersedia. Tidak ada data contoh dalam aplikasi.
Paket 0.2.11 sudah dikompilasi; verifikasi native penuh masih tertunda.

## Integrasi Windows, 2026-11-14

### Popup progres, revisi 2026-11-25

- Dial popup: ENERGY 1 / RHYTHM 2 / MOTION 1. Palet dan Nunito Sans tetap
  mengikuti Clay Presisi; hierarki dibuat tenang untuk pemantauan berulang.
- Nama file berada di judul; lokasi menampilkan folder tanpa mengulang nama.
  Persentase di luar bar tipis tetap terbaca ketika progres mendekati nol.
- Kecepatan dan ETA memakai area tetap agar perubahan status tidak menggeser
  seluruh isi. Status nonaktif tidak menampilkan kecepatan lama sebagai aktif.
- Margin 20 px memberi ruang baca; pemisah membedakan lokasi dan tindakan,
  bukan menambah kartu dekoratif. Kontrol membungkus pada jendela sempit.
- Popup baru meminta fokus sekali. Pembaruan progres tidak merebut fokus,
  tidak menjadikan jendela always-on-top, dan tutup tidak menjeda unduhan.

### Progres unduhan, revisi 2026-11-25

- Palet dan Nunito Sans tetap mengikuti Clay Presisi. Dial popup:
  ENERGY 1 / RHYTHM 2 / MOTION 1, tenang agar status transfer mudah dibaca.
- Persentase terpisah dari bar tipis agar tetap terbaca pada progres rendah.
  Kecepatan dan ETA punya label tetap; status tidak aktif tidak menampilkan angka palsu.
- Lokasi menampilkan folder saja karena nama file sudah menjadi judul. Jarak
  8/12/20 px membedakan status, detail dan tindakan tanpa kartu dekoratif.
- Footer memisahkan tutup jendela dari kontrol unduhan. Popup tetap non-modal;
  permintaan fokus hanya saat pertama dibuka, bukan saat setiap snapshot berubah.

- Shortcut Start Menu bernama RDM - Reverse Download Manager. Shortcut lama
  Daftarkan Chrome dihapus saat upgrade agar pencarian tidak memilih nama aksi.
- Ikon tray memakai logo RDM yang sama. Klik membuka jendela; menu menyediakan
  Buka RDM, Jeda antrean, Lanjutkan antrean, Keluar. X menyembunyikan jendela
  hanya bila pembuatan tray berhasil; kegagalan tray mempertahankan perilaku tutup.
- Keluar meminta shutdown bridge dan engine, bukan mematikan proses paksa.
- Uninstaller Inno Setup tersedia melalui Start Menu dan Installed apps,
  meminta keluar melalui RPC, dan tidak menghapus unduhan atau konfigurasi pengguna.
