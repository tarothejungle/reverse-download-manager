# RDLM 0.2.0 — 11 November 2026

Nama produk Windows, window, installer: Reverse Download Manager.
Versi workspace, empat executable Windows, installer, ekstensi: 0.2.0.
Logo B dipasang pada resource EXE, window, installer dan ikon ekstensi.
Master dan panduan: `rdlm-symbol.svg`, `rdlm-icon.svg`, `guidelines.md`.
Kit belum mencakup wordmark outline, lockup horizontal/stacked dan mockup.

Perubahan fungsional: dialog tambah mendukung maksimum 100 URL, satu per baris.
Validasi semua baris sebelum kirim; nama file kustom hanya untuk URL tunggal.
HLS: restart merakit ulang segmen lengkap; kegagalan ditampilkan sebagai Error
dengan last_error, progres tetap tersedia untuk retry.

Verifikasi: 33 tes Rust, 11 tes JavaScript lulus. Release build dan installer
berhasil. Metadata ProductName/FileVersion/ProductVersion diperiksa pada empat
EXE. Install/uninstall, klik GUI native dan Chrome nyata belum diuji pada tahap ini.
Resource Windows memakai MinGW windres; build MSVC belum didukung script resource.

Installer SHA-256:
`04002D97E42FEA90B667698FE26B99EB8AC4682A38927A5D456A2B8A91D77BC9`

REA 6.8.0 tersambung melalui OpenCode; skill versi 49 dipasang. Node 24.22.2
terisolasi di LocalAppData/opencode-tools, ZIP diverifikasi SHASUMS256 upstream.
Launcher rea.cmd mengutamakan Node tersebut tanpa mengubah PATH global.
Ponytail ditemukan di marketplace plugin Claude dan Codex; SKILL.md dibaca
dari `.claude/plugins/marketplaces/ponytail/skills/ponytail`. Bukan decompiler.

Graph Rust lookup kosong dan metadata berubah; sumber langsung diperiksa.
