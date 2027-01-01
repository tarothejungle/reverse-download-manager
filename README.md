<img src="branding/rdm-icon.png" width="72" alt="RDM icon">

# Reverse Download Manager

**English** | [Bahasa Indonesia](README.id.md)

[![Release](https://img.shields.io/github/v/release/tarothejungle/reverse-download-manager)](https://github.com/tarothejungle/reverse-download-manager/releases/latest)
[![License: GPL-3.0](https://img.shields.io/badge/license-GPL--3.0-blue)](LICENSE)

Reverse Download Manager (RDM) is a Windows download manager written in Rust. It starts in Indonesian. To switch to English in RDM 0.2.60, open **Pengaturan → Bahasa / Language → English**. RDM remembers your choice.

## Features

- Queue HTTP and HTTPS downloads, set connection limits, and resume transfers when the server supports it.
- Choose a YouTube video quality or download audio only. RDM also supports unencrypted HLS `.m3u8` media playlists with MPEG-TS segments.
- Review `.torrent` files and magnet links in the separate torrent panel before allowing peer connections.
- Capture downloads in Chrome, Edge, and Brave. Review the file name and folder before sending a download to RDM.

### Selecting and removing downloads

In the HTTP/HLS list, check the first file, then hold **Shift** and click the last checkbox. RDM selects the range in either direction, following the current sort order and skipping filtered-out rows.

Check one or more downloads, then press **Delete** or click **Remove…** to review the list. If you click a row itself, **Delete** targets only that row, even when other files are checked. Press **Esc** to cancel. Files stay on disk unless you explicitly choose to delete them.

## Installation

1. Download the `.exe` installer from the [latest release](https://github.com/tarothejungle/reverse-download-manager/releases/latest). RDM requires 64-bit Windows 10 or 11.
2. Run the installer. It includes the video tools and works offline. SmartScreen may warn you because the installer is unsigned.
3. For browser integration, follow the steps below. If you already use the extension, reload it after updating RDM, then refresh open tabs.

### Browser extension

In the Start menu, open **Folder ekstensi browser** to find one folder per browser.

| Browser | Extensions page | What to do |
| --- | --- | --- |
| Chrome | `chrome://extensions` | Turn on **Developer mode**, click **Load unpacked**, select `Chrome` |
| Edge | `edge://extensions` | Same steps, select `Edge` |
| Brave | `brave://extensions` | Same steps, select `Brave` |
| Firefox | `about:debugging#/runtime/this-firefox` | Click **Load Temporary Add-on**, select `Firefox/manifest.json` |

In Chrome, Edge, or Brave, open the RDM popup, select **English** next to the RDM logo, then **Check again**. Look for **Connected to RDM**. Supported browsers show a flag beside each language and the current selection. The extension saves its language separately from the desktop app. Refresh open tabs to update the language on media panels. Use the sun and moon switch at the top right to change between light and dark themes.

Allow capture only on sites you trust. Enable capture in just one download manager to avoid duplicates. Sending an HTTPS download may request permission to use your browser session on the destination site.

**Form downloads (POST):** Choosing **Download with RDM** submits the form again. If that could repeat a payment, order, or code request, continue in the browser. RDM keeps form data in memory. After closing RDM, restart these downloads from the website. Forms with file uploads stay in the browser.

Firefox supports YouTube and right-click actions. These controls appear in English when Firefox uses English, and in Indonesian otherwise. Automatic capture is unavailable. Reload the temporary add-on each time you restart Firefox.

## Build from source

Install [Rust](https://rustup.rs) with the matching Windows toolchain (MSVC or GNU).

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
