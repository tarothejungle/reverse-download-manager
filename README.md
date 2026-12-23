<img src="branding/rdlm-icon.png" width="72" alt="Ikon RDM">

# Reverse Download Manager

Download manager buat Windows, dibuat pakai Rust.

## Bisa apa aja?

- Download file pakai banyak koneksi, bisa dijeda dan dilanjut
- Torrent dan magnet link
- Video YouTube dan streaming `.m3u8`
- Tangkap download langsung dari Chrome, Edge, atau Brave

## Download

Ambil installer terbaru di [halaman Releases](https://github.com/tarothejungle/reverse-download-manager/releases/latest).

## Build sendiri

Pastikan [Rust](https://rustup.rs) sudah terpasang, lalu:

```powershell
git clone https://github.com/tarothejungle/reverse-download-manager.git
cd reverse-download-manager
cargo run --release -p rdlm-gui
```

Buat ekstensi browser, ikuti [panduan ini](browser-extension/README.md#pemasangan-pengembangan-lokal).
Kalau build sendiri, download YouTube butuh [alat tambahan](installer/stage-video.ps1). Di installer sudah termasuk.

## Kritik dan saran

Nemu bug atau punya ide fitur? Silakan buat [issue](https://github.com/tarothejungle/reverse-download-manager/issues).
Semua masukan diterima, termasuk kritik.

Kalau melaporkan bug, sertakan versi RDM, versi Windows, dan langkah untuk memunculkan bug-nya.

## Lisensi

[GPL-3.0](LICENSE). Sebagian cara kerja mesin download dan integrasi browsernya
mengacu ke [AB Download Manager](https://github.com/amir1376/ab-download-manager)
([Apache-2.0](LICENSES/Apache-2.0.txt)), tapi RDM proyek terpisah dan tidak berafiliasi dengannya.
