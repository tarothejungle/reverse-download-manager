<img src="branding/rdm-icon.png" width="72" alt="RDM icon">

# Reverse Download Manager

**English** | [Bahasa Indonesia](README.id.md)

[![Release](https://img.shields.io/github/v/release/tarothejungle/reverse-download-manager)](https://github.com/tarothejungle/reverse-download-manager/releases/latest)
[![License: GPL-3.0](https://img.shields.io/badge/license-GPL--3.0-blue)](LICENSE)

A download manager for Windows, written in Rust.

## Features

- Multi-connection downloads with pause and resume
- Torrent files and magnet links
- YouTube videos and `.m3u8` streams
- Download capture in Chrome, Edge, and Brave

The interface is currently in Indonesian only.

## Installation

1. Get the installer from the [latest release](https://github.com/tarothejungle/reverse-download-manager/releases/latest). It needs 64-bit Windows 10 or 11.
2. Run it. SmartScreen may show a warning because the file is not digitally signed yet.
3. Add the browser extension below.

### Browser extension

In the Start menu, open **Folder ekstensi browser** to find one folder per browser.

| Browser | Extensions page | What to do |
| --- | --- | --- |
| Chrome | `chrome://extensions` | Turn on **Developer mode**, click **Load unpacked**, select `Chrome` |
| Edge | `edge://extensions` | Same steps, select `Edge` |
| Brave | `brave://extensions` | Same steps, select `Brave` |
| Firefox | `about:debugging#/runtime/this-firefox` | Click **Load Temporary Add-on**, select `Firefox/manifest.json` |

Firefox supports YouTube and the right-click menu, but not automatic capture. It removes the add-on when closed, so load it again next time.

## Build from source

Requires [Rust](https://rustup.rs) with the MSVC build tools.

```powershell
git clone https://github.com/tarothejungle/reverse-download-manager.git
cd reverse-download-manager
cargo run --release -p rdm-gui
```

This starts the app only. For browser integration and YouTube downloads, use the installer, which includes the [required tools](installer/stage-video.ps1).

## Contributing

Report bugs or suggest features through [Issues](https://github.com/tarothejungle/reverse-download-manager/issues). For bugs, include your RDM and Windows versions and the steps to reproduce.

## License

[GPL-3.0](LICENSE). Parts of the download engine and browser integration are based on the behavior of [AB Download Manager](https://github.com/amir1376/ab-download-manager) ([Apache-2.0](LICENSES/Apache-2.0.txt)). RDM is a separate project with no affiliation.
