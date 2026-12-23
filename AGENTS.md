# RDLM project rules

- Product name: Reverse Download Manager (RDLM).
- Every software release must increase and synchronize Cargo, Windows EXE,
  installer and browser-extension versions using `installer/release-version.ps1`.
- User rule (2026-11-11): after a new release succeeds, delete older RDLM release
  installers from `D:\Coding\reverse-download-manager\rust\dist`.
  Use `installer/clean-dist.ps1` after compilation; keep old releases on failure.
  Only exact `RDLM-Setup-major.minor.patch.exe` filenames with lower versions
  qualify. Preserve unrelated files, subdirectories and newer versions.
- Preserve other download managers' configuration and browser host registration.
  Never bind port 15151; another download manager uses it.
- GUI/docs Indonesian; code comments English.
