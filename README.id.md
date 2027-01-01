<img src="branding/rdm-icon.png" width="72" alt="Ikon RDM">

# Reverse Download Manager

[English](README.md) | **Bahasa Indonesia**

[![Release](https://img.shields.io/github/v/release/tarothejungle/reverse-download-manager)](https://github.com/tarothejungle/reverse-download-manager/releases/latest)
[![License: GPL-3.0](https://img.shields.io/badge/license-GPL--3.0-blue)](LICENSE)

Reverse Download Manager (RDM) adalah pengelola unduhan untuk Windows yang dibuat dengan Rust. Bahasa bawaannya Indonesia. Mulai versi 0.2.60, pilih **Pengaturan → Bahasa / Language → English** untuk beralih ke bahasa Inggris. RDM menyimpan pilihan Anda.

## Fitur

- Atur antrean dan batas koneksi unduhan HTTP dan HTTPS. Unduhan bisa dilanjutkan jika server mendukungnya.
- Pilih kualitas video YouTube atau unduh audionya saja. RDM juga mendukung playlist media HLS `.m3u8` tanpa enkripsi dengan segmen MPEG-TS.
- Periksa file `.torrent` dan tautan magnet di panel torrent terpisah sebelum mengizinkan koneksi ke pengguna lain.
- Tangkap unduhan dari Chrome, Edge, dan Brave. Periksa nama file dan folder sebelum mengirim unduhan ke RDM.

### Memilih dan menghapus unduhan

Di daftar HTTP/HLS, centang file pertama, lalu tahan **Shift** dan klik kotak centang file terakhir. RDM memilih seluruh rentang ke atas atau ke bawah sesuai urutan yang tampil. Baris yang tersembunyi oleh filter tidak ikut dipilih.

Centang satu atau beberapa unduhan, lalu tekan **Delete** atau klik **Hapus…** untuk meninjau daftar yang akan dihapus. Jika Anda mengeklik isi baris, **Delete** hanya menargetkan baris itu, meskipun ada centang lain. Tekan **Esc** untuk membatalkan. File tetap tersimpan di disk kecuali Anda memilih untuk menghapusnya juga.

## Instalasi

1. Unduh installer `.exe` dari [rilis terbaru](https://github.com/tarothejungle/reverse-download-manager/releases/latest). RDM memerlukan Windows 10 atau 11 64-bit.
2. Jalankan installer. Alat pendukung video sudah disertakan sehingga pemasangan bisa dilakukan secara offline. SmartScreen mungkin menampilkan peringatan karena installer belum ditandatangani secara digital.
3. Untuk integrasi browser, ikuti langkah di bawah. Jika ekstensi sudah terpasang, muat ulang ekstensi setelah memperbarui RDM, lalu muat ulang tab yang terbuka.

### Ekstensi browser

Di menu Start, buka **Folder ekstensi browser**. Isinya satu folder untuk tiap browser.

| Browser | Halaman ekstensi | Langkah |
| --- | --- | --- |
| Chrome | `chrome://extensions` | Aktifkan **Developer mode**, klik **Load unpacked**, pilih `Chrome` |
| Edge | `edge://extensions` | Langkah sama, pilih `Edge` |
| Brave | `brave://extensions` | Langkah sama, pilih `Brave` |
| Firefox | `about:debugging#/runtime/this-firefox` | Klik **Load Temporary Add-on**, pilih `Firefox/manifest.json` |

Di Chrome, Edge, atau Brave, buka popup RDM dan pilih **Cek ulang**. Pastikan muncul **Terhubung ke RDM**. Pilih **Indonesia** atau **English** di samping logo RDM. Pada browser yang mendukung ikon di daftar bahasa, bendera juga muncul di samping pilihan aktif. Ekstensi menyimpan bahasa secara terpisah dari aplikasi. Muat ulang tab yang terbuka agar bahasa panel media ikut berubah. Gunakan sakelar matahari dan bulan di kanan atas untuk beralih antara tema terang dan gelap.

Izinkan penangkapan hanya di situs yang Anda percaya. Aktifkan satu penangkap unduhan saja agar file tidak diunduh dua kali. Saat mengirim unduhan HTTPS, ekstensi dapat meminta izin untuk memakai sesi browser di situs tujuan.

**Unduhan formulir (POST):** Memilih **Unduh lewat RDM** akan mengirim ulang formulir. Jika pengiriman ulang bisa menggandakan pembayaran, pesanan, atau permintaan kode, lanjutkan di browser. RDM menyimpan isi formulir di memori saja. Setelah RDM ditutup, mulai lagi unduhan ini dari situs asal. Formulir yang mengunggah file tetap ditangani browser.

Firefox mendukung YouTube dan menu klik kanan. Keduanya tampil dalam bahasa Inggris jika Firefox memakai bahasa Inggris. Untuk bahasa lain, RDM memakai bahasa Indonesia. Penangkapan otomatis belum tersedia. Muat kembali add-on sementara setiap kali membuka ulang Firefox.

## Build dari source

Pasang [Rust](https://rustup.rs) beserta perangkat kompilasi Windows yang sesuai (MSVC atau GNU).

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
