<img src="branding/rdm-icon.png" width="72" alt="Ikon RDM">

# Reverse Download Manager

[English](README.md) | **Bahasa Indonesia**

[![Release](https://img.shields.io/github/v/release/tarothejungle/reverse-download-manager)](https://github.com/tarothejungle/reverse-download-manager/releases/latest)
[![License: GPL-3.0](https://img.shields.io/badge/license-GPL--3.0-blue)](LICENSE)

Download manager untuk Windows, dibuat dengan Rust.

## Fitur

- Unduhan multi-koneksi yang bisa dijeda dan dilanjutkan
- File torrent dan magnet link
- Video YouTube dan streaming `.m3u8`
- Tangkap unduhan dari Chrome, Edge, dan Brave

## Instalasi

1. Ambil installer dari [rilis terbaru](https://github.com/tarothejungle/reverse-download-manager/releases/latest). Butuh Windows 10 atau 11 64-bit.
2. Jalankan. SmartScreen mungkin menampilkan peringatan karena filenya belum punya tanda tangan digital.
3. Pasang ekstensi browser di bawah ini.

### Ekstensi browser

Di menu Start, buka **Folder ekstensi browser**. Isinya satu folder untuk tiap browser.

| Browser | Halaman ekstensi | Langkah |
| --- | --- | --- |
| Chrome | `chrome://extensions` | Aktifkan **Developer mode**, klik **Load unpacked**, pilih `Chrome` |
| Edge | `edge://extensions` | Langkah sama, pilih `Edge` |
| Brave | `brave://extensions` | Langkah sama, pilih `Brave` |
| Firefox | `about:debugging#/runtime/this-firefox` | Klik **Load Temporary Add-on**, pilih `Firefox/manifest.json` |

Firefox mendukung YouTube dan menu klik kanan, tetapi belum bisa menangkap unduhan otomatis. Add-on dilepas saat browser ditutup, jadi perlu dimuat lagi.

## Build dari source

Butuh [Rust](https://rustup.rs) beserta MSVC build tools.

```powershell
git clone https://github.com/tarothejungle/reverse-download-manager.git
cd reverse-download-manager
cargo run --release -p rdm-gui
```

Perintah ini hanya menjalankan aplikasinya. Untuk integrasi browser dan unduhan YouTube, pakai installer karena [alat pendukungnya](installer/stage-video.ps1) sudah termasuk.

## Kontribusi

Laporkan bug atau usulkan fitur lewat [Issues](https://github.com/tarothejungle/reverse-download-manager/issues). Untuk bug, sertakan versi RDM, versi Windows, dan cara memunculkannya.

## Lisensi

[GPL-3.0](LICENSE). Sebagian cara kerja mesin unduhan dan integrasi browser mengacu pada [AB Download Manager](https://github.com/amir1376/ab-download-manager) ([Apache-2.0](LICENSES/Apache-2.0.txt)). RDM adalah proyek terpisah dan tidak berafiliasi dengannya.
