# RDLM local patch

Base: crates.io `eframe` 0.29.1, original MIT/Apache-2.0 licenses retained.

`src/native/glow_integration.rs` retains the event-loop proxy and initializes
AccessKit when each secondary viewport creates its egui-winit state. Upstream
0.29.1 initializes only the root adapter. No egui API or renderer version change.

`src/native/run.rs` services a due repaint of a hidden or minimized Windows
root directly on the event-loop thread. Windows can suppress the native paint
message; immediate progress viewports need the root pass even though the main
window must stay hidden. Visible windows retain normal redraw scheduling.

RDLM uses the default Glow renderer. The scheduling fix uses the shared
Windows event loop; WGPU is not exercised by RDLM.
Verification: `qa/progress-native.py` requires secondary-window content to be
visible through Windows UI Automation in both themes. `--tray-hidden` and
`--minimized` verify that progress opens without restoring the root.
