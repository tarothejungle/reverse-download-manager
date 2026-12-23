# RDLM 0.2.1 — 11 November 2026

- Pilihan multi-item dengan checkbox per unduhan.
- Pilih hasil pencarian/filter, lepas seluruh pilihan, mulai/jeda pilihan.
- Pilihan tersembunyi tetap dihitung; perubahan filter tidak menghapus pilihan.
- Hapus pilihan memakai dialog berisi snapshot ID/nama target. File hasil
  tetap disimpan secara bawaan; opsi penghapusan file harus dipilih pengguna.
- Item yang hilang dari snapshot engine dibuang dari pilihan.
- Versi Cargo/lock, empat EXE, ekstensi, installer dinaikkan ke 0.2.1.

34 tes Rust dan 11 tes JavaScript lulus. Release build dan installer berhasil.
Build memeriksa ProductName/ProductVersion empat EXE. Klik GUI native,
instal/uninstal penuh dan Chrome nyata belum diverifikasi.
Graph Rust tidak menghasilkan simbol; metadata berubah, sumber dibaca langsung.
Tidak ada klaim reverse engineering runtime baru pada rilis ini.

Installer SHA-256:
`3DAEC095DCF8CBB8FBC130B79509CFEC3E5067DBA959B2132A85BC792B48FE55`
