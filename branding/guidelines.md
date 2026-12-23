# Reverse Download Manager: identitas

Arah B (Jalur Balik), disetujui pengguna 11 November 2026.
Nama produk: Reverse Download Manager. Bentuk ringkas: RDLM.

Master: `rdlm-symbol.svg`; ikon aplikasi: `rdlm-icon.svg`.
Warna: teal #087F73, dark teal #103C38, mint #78EDCE.
Gunakan simbol teal pada putih; putih atau mint pada dark teal.
Versi satu warna tersedia di `kit/`. Jangan stretch, rotate, menambah bayangan,
atau mengubah jarak antar jalur. Ruang aman: minimum satu lebar batang simbol.
Ukuran minimum ikon: 16 px. ICO memuat 16–256 px.

PNG dan ICO berasal dari master SVG, bukan tangkapan logo produk lain.
Huruf wordmark khusus belum difinalkan; nama produk tetap teks UI biasa.
Pemeriksaan merek dagang belum dilakukan. Tidak ada klaim eksklusivitas merek.

## Antarmuka Clay Presisi

Konsep antarmuka A disetujui pengguna 14 November 2026. Pilihan ini tidak
mengganti arah logo B (Jalur Balik). Logo dan proporsinya tetap dipertahankan.

Nunito Sans dibundel lokal dengan SIL OFL 1.1 untuk desktop dan ekstensi:
`fonts/NunitoSans.ttf` (variabel) dan `fonts/NunitoSans-SemiBold.ttf`
(instansi statis wght 600 untuk judul desktop; lisensi sama).
Bentuk huruf lembut mendukung clay, sementara nama file tetap mudah dibaca.
Installer memakai Segoe UI native karena font bundel belum terpasang saat wizard.

Permukaan terang: #f8efe6 dan #fdf9f3. Permukaan gelap: #2a1b0f dan #3b2817.
Aksen UI peach #FCB07E (teks on-accent #2f1c07, turunan teks/progress #9e4f08)
disetujui pengguna 15 November 2026 sebagai warna UI tunggal; tetap terpisah
dari warna master logo; detail token mengikuti `interface.md`,
`crates/rdlm-gui/src/theme.rs`, dan `browser-extension/clay.css`.
Bayangan hanya menandai elevasi panel/dialog, bukan mengubah simbol logo.
Baris unduhan ringkas menjaga nama file sebagai informasi utama.
Tema baru mengikuti sistem; pilihan manual terang/gelap tetap tersedia.
Dial: ENERGY 2 / RHYTHM 1 / MOTION 1.
