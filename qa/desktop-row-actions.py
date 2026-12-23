"""Isolated row/menu QA. Native text/folder/clipboard actions require explicit opt-in."""
import argparse
import ctypes
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
from urllib.parse import unquote, urlsplit
import winreg

from pywinauto import Desktop
from pywinauto.keyboard import send_keys
from pywinauto.timings import wait_until
from pywinauto.uia_defines import IUIA


parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--bin-dir", type=Path, help="Directory containing the RDLM build to verify")
parser.add_argument("--native-file-actions", action="store_true",
                    help="Requires consent: opens QA .txt in Notepad++, QA folder in Explorer, and overwrites clipboard")
parser.add_argument("--native-only", action="store_true",
                    help="Run only the opted-in file/folder/clipboard checks, without the separate resize suite")
parser.add_argument("--themes", nargs="+", choices=["light", "dark"], default=["light", "dark"],
                    help="Select themes for a targeted reproduction; defaults to both")
args = parser.parse_args()
if args.native_only and not args.native_file_actions:
    parser.error("--native-only requires --native-file-actions and its explicit consent")
BASE = Path(__file__).resolve().parents[1]
BIN = args.bin_dir.resolve() if args.bin_dir else BASE / "target/debug"
ROOT = Path(tempfile.mkdtemp(prefix="rdlm-row-qa-", dir=Path(os.environ["LOCALAPPDATA"]) / "Temp/opencode"))
report = {"checks": [], "artifacts": str(ROOT), "status": "running", "file_launch": "not attempted"}
report["themes"] = args.themes
ctypes.windll.user32.GetForegroundWindow.restype = ctypes.c_void_p
ctypes.windll.user32.GetWindowThreadProcessId.argtypes = [ctypes.c_void_p, ctypes.POINTER(ctypes.c_ulong)]
ctypes.windll.user32.GetClipboardOwner.restype = ctypes.c_void_p


def check(label, condition):
    wait_until(10, 0.1, condition)
    report["checks"].append(label)
    print("PASS:", label, flush=True)


try:
    if args.native_file_actions:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER,
                            r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\.txt\UserChoice") as key:
            if winreg.QueryValueEx(key, "ProgId")[0] != r"Applications\notepad++.exe":
                raise AssertionError("Text association changed; native file actions stopped")
        import win32clipboard
        import win32com.client
        report["file_launch"] = "opt-in QA text fixtures only"
        report["external_windows"] = "QA editor documents and Explorer folders are left open; no handler process is stopped"
    for theme in args.themes:
        config = ROOT / theme
        (config / "download_db/list").mkdir(parents=True)
        folder = config / "files"
        folder.mkdir()
        (folder / "keep.txt").write_text("Harmless isolated fixture, never launched", encoding="utf-8")
        (folder / "delete.txt").write_text("Harmless isolated fixture for explicit delete consent", encoding="utf-8")
        fixtures = [(1, "missing.txt"), (2, "keep.txt"), (3, "delete.txt")]
        if args.native_file_actions:
            text_name = f"rdlm-qa-é-{theme}-{ROOT.name}.txt"
            text_file = folder / text_name
            text_file.write_text("RDLM harmless QA text fixture. No executable content.\n", encoding="utf-8")
            fixtures.append((4, text_name))
        for ident, name in fixtures:
            (config / f"download_db/list/{ident}.json").write_text(json.dumps({
                "id": ident, "url": "https://example.invalid/never-requested", "folder": str(folder),
                "name": name, "size": 0, "status": "completed", "created_at_ms": ident,
            }), encoding="utf-8")
        (config / "settings.json").write_text(json.dumps({"apiEnabled": False}), encoding="utf-8")
        (config / "ui-theme.txt").write_text(theme, encoding="utf-8")
        env = dict(os.environ, RDLM_CONFIG_DIR=str(config))
        with (config / "native.log").open("w", encoding="utf-8") as log:
            process = subprocess.Popen([str(BIN / "rdlm-gui.exe")], env=env, stdout=log, stderr=log)
            native = window = None
            try:
                native = Desktop(backend="win32").window(process=process.pid, title_re="Reverse Download Manager.*")
                native.wait("visible", timeout=30)
                native.set_focus()
                native.wait("active", timeout=8)
                window = Desktop(backend="uia").window(handle=native.handle)

                def owned():
                    foreground = ctypes.windll.user32.GetForegroundWindow()
                    if foreground != native.handle:
                        pid = ctypes.c_ulong()
                        ctypes.windll.user32.GetWindowThreadProcessId(foreground, ctypes.byref(pid))
                        report["foreign_foreground"] = {"hwnd": foreground, "pid": pid.value}
                        raise AssertionError("Foreign foreground; native input and screenshots stopped")

                def keys(value):
                    owned()
                    send_keys(value)

                def button(name):
                    return window.child_window(title=name, control_type="Button")

                def contained(bounds):
                    area = native.rectangle()
                    return (area.left <= bounds.left < bounds.right <= area.right
                            and area.top <= bounds.top < bounds.bottom <= area.bottom)

                def click(target, double=False, **kwargs):
                    target.wait("ready", timeout=8)
                    owned()
                    bounds = target.rectangle()
                    if not contained(bounds):
                        raise AssertionError("Target is outside the QA window; input stopped")
                    target.move_mouse_input(coords=((bounds.left + bounds.right) // 2,
                                                    (bounds.top + bounds.bottom) // 2), absolute=True)
                    previous, stable = None, 0

                    def settled():
                        nonlocal previous, stable
                        owned()
                        bounds = target.rectangle()
                        if not contained(bounds):
                            raise AssertionError("Target moved outside the QA window; input stopped")
                        rect = (bounds.left, bounds.top, bounds.right, bounds.bottom)
                        stable = stable + 1 if rect == previous else 0
                        previous = rect
                        return stable >= 3 and target.is_visible() and target.is_enabled()

                    # Moving the pointer can repaint and reflow an egui popup;
                    # settle the hovered target before sending the press/release.
                    wait_until(8, 0.1, settled)
                    owned()
                    report.setdefault("click_targets", []).append({
                        "theme": theme, "name": target.window_text(), "rect": previous,
                        "button": kwargs.get("button", "left"), "double": double,
                    })
                    if double:
                        target.double_click_input(**kwargs)
                    else:
                        target.click_input(**kwargs)

                def row(name):
                    return window.child_window(title_re="^" + re.escape(name) + r"\. Klik ganda.*", control_type="Button")

                def reveal(name):
                    if IUIA().iuia.GetFocusedElement().CurrentName.startswith(name + ". Klik ganda"):
                        keys("+{TAB}")
                        wait_until(8, 0.1, lambda: not IUIA().iuia.GetFocusedElement().CurrentName.startswith(name + ". Klik ganda"))
                    for _ in range(32):
                        element = IUIA().iuia.GetFocusedElement()
                        if element.CurrentName.startswith(name + ". Klik ganda"):
                            wait_until(8, 0.1, lambda: not IUIA().iuia.GetFocusedElement().CurrentIsOffscreen
                                       and contained(row(name).rectangle()))
                            return
                        previous = (element.CurrentName, tuple(element.GetRuntimeId()))
                        keys("{TAB}")
                        wait_until(8, 0.1, lambda: (
                            IUIA().iuia.GetFocusedElement().CurrentName,
                            tuple(IUIA().iuia.GetFocusedElement().GetRuntimeId())) != previous)
                    raise AssertionError("Tab did not reveal " + name)

                def regression_actions():
                    row("missing.txt").wait("exists", timeout=15)
                    for width in [1100, 800, 380, 1100]:
                        owned()
                        dpi = ctypes.windll.user32.GetDpiForWindow(native.handle) / 96
                        outer, client = native.rectangle(), native.client_rect()
                        native.move_window(x=40, y=40, width=round(width * dpi) + outer.width() - client.width(), height=round(760 * dpi) + outer.height() - client.height())
                        check(f"{theme}:{width}: resize", lambda: abs(native.client_rect().width() - round(width * dpi)) <= 2)
                        reveal("missing.txt")
                        owned()
                        native.capture_as_image().save(config / f"layout-{width}.png")
                        selection = window.child_window(title="missing.txt", control_type="CheckBox")
                        click(row("missing.txt"))
                        check(f"{theme}:{width}: row click leaves checkbox clear", lambda: selection.get_toggle_state() == 0)
                        click(selection)
                        check(f"{theme}:{width}: checkbox selects item", lambda: selection.get_toggle_state() == 1)
                        click(row("missing.txt"))
                        check(f"{theme}:{width}: row click keeps checkbox selected", lambda: selection.get_toggle_state() == 1)
                        reveal("missing.txt")
                        click(selection)
                        check(f"{theme}:{width}: checkbox clears item", lambda: selection.get_toggle_state() == 0)
                        click(row("missing.txt"), double=True)
                        check(f"{theme}:{width}: initial double-click reaches backend", lambda: window.child_window(title_re="File tidak ditemukan.*").exists())
                        if button("Tutup catatan").exists():
                            click(button("Tutup catatan"))
                        click(row("missing.txt"), button="right")
                        button("Buka file").wait("visible", timeout=8)
                        check(f"{theme}:{width}: context menu", lambda: all(button(name).exists() for name in ["Buka folder", "Salin URL", "Salin lokasi file", "Detail", "Hapus unduhan…"]))
                        owned()
                        native.capture_as_image().save(config / f"menu-{width}.png")
                        keys("{ESC}")
                        button("Buka file").wait_not("exists", timeout=8)
                        check(f"{theme}:{width}: menu Escape restores row", lambda: IUIA().iuia.GetFocusedElement().CurrentName.startswith("missing.txt. Klik ganda"))
                        keys("+{F10}")
                        button("Buka file").wait("exists", timeout=8)
                        keys("{TAB}")
                        check(f"{theme}:{width}: keyboard menu focus", lambda: IUIA().iuia.GetFocusedElement().CurrentName == "Buka file")
                        keys("{ESC}")
                        button("Buka file").wait_not("exists", timeout=8)
                        wait_until(8, 0.1, lambda: IUIA().iuia.GetFocusedElement().CurrentName.startswith("missing.txt. Klik ganda"))
                        owned()
                        click(row("missing.txt"), double=True)
                        check(f"{theme}:{width}: double-click reaches authoritative backend, no launch", lambda: window.child_window(title_re="File tidak ditemukan.*").exists())
                        if button("Tutup catatan").exists():
                            click(button("Tutup catatan"))
                        reveal("missing.txt")
                        keys("{SPACE}")
                        check(f"{theme}:{width}: Space reaches backend without launch", lambda: window.child_window(title_re="File tidak ditemukan.*").exists())
                        if button("Tutup catatan").exists():
                            click(button("Tutup catatan"))
                    owned()
                    native.maximize()
                    click(button("Tambah unduhan"))
                    owned()
                    native.capture_as_image().save(config / "add-http.png")
                    torrent_tab = window.child_window(title="Torrent", control_type="Button")
                    click(torrent_tab)
                    button("Tutup panel torrent").wait("visible", timeout=8)
                    check(theme + ": torrent tab requires fresh consent", lambda: window.child_window(title="Saya setuju pengambilan metadata dan koneksi BitTorrent", control_type="CheckBox").get_toggle_state() == 0)
                    owned()
                    native.capture_as_image().save(config / "add-torrent.png")
                    click(window.child_window(title="HTTP/HLS", control_type="Button"))
                    button("Batal").wait("visible", timeout=8)
                    keys("{ESC}")
                    reveal("missing.txt")
                    click(row("missing.txt"), button="right")
                    button("Detail").wait("visible", timeout=8)
                    click(button("Detail"))
                    button("Tutup detail").wait("exists", timeout=8)
                    keys("{ESC}")
                    check(theme + ": maximized details restores row", lambda: IUIA().iuia.GetFocusedElement().CurrentName.startswith("missing.txt. Klik ganda"))
                    reveal("keep.txt")
                    click(row("keep.txt"), button="right")
                    button("Hapus unduhan…").wait("visible", timeout=8)
                    click(button("Hapus unduhan…"))
                    button("Hapus dari daftar").wait("exists", timeout=8)
                    check(theme + ": delete consent defaults to keep file", lambda: (folder / "keep.txt").is_file())
                    click(button("Hapus dari daftar"))
                    check(theme + ": confirmed removal deletes only entry", lambda: not row("keep.txt").exists() and (folder / "keep.txt").is_file())
                    reveal("delete.txt")
                    click(row("delete.txt"), button="right")
                    button("Hapus unduhan…").wait("visible", timeout=8)
                    click(button("Hapus unduhan…"))
                    consent = window.child_window(title="Hapus juga file hasil, termasuk file belum lengkap", control_type="CheckBox")
                    consent.wait("visible", timeout=8)
                    click(consent)
                    button("Hapus daftar dan file").wait("exists", timeout=8)
                    check(theme + ": checking consent alone keeps fixture", lambda: (folder / "delete.txt").is_file())
                    click(button("Hapus daftar dan file"))
                    check(theme + ": confirmation with file consent removes QA file", lambda: not row("delete.txt").exists() and not (folder / "delete.txt").exists())

                if not args.native_only:
                    regression_actions()
                if args.native_file_actions:
                    def action(name):
                        reveal(text_name)
                        owned()
                        click(row(text_name), button="right")
                        button(name).wait("visible", timeout=8)
                        owned()
                        click(button(name))

                    def qa_clipboard_written(sequence):
                        if ctypes.windll.user32.GetClipboardSequenceNumber() == sequence:
                            return False
                        owner = ctypes.windll.user32.GetClipboardOwner()
                        # arboard opens the clipboard without an owner HWND.
                        if not owner:
                            return True
                        pid = ctypes.c_ulong()
                        ctypes.windll.user32.GetWindowThreadProcessId(owner, ctypes.byref(pid))
                        return pid.value == process.pid

                    for name, expected in [("Salin URL", "https://example.invalid/never-requested"),
                                           ("Salin lokasi file", str(text_file))]:
                        owned()
                        win32clipboard.OpenClipboard()
                        try:
                            win32clipboard.EmptyClipboard()
                            win32clipboard.SetClipboardData(13, "RDLM QA clipboard sentinel")
                        finally:
                            win32clipboard.CloseClipboard()
                        sequence = ctypes.windll.user32.GetClipboardSequenceNumber()
                        action(name)
                        wait_until(8, 0.1, lambda: qa_clipboard_written(sequence))
                        win32clipboard.OpenClipboard()
                        try:
                            owned()
                            if not qa_clipboard_written(sequence):
                                raise AssertionError("Foreign clipboard owner; clipboard was not read")
                            matches = win32clipboard.GetClipboardData(13) == expected
                        finally:
                            win32clipboard.CloseClipboard()
                        check(theme + ": " + name + " writes exact QA value to native clipboard", lambda: matches)

                    action("Buka folder")
                    shell = win32com.client.Dispatch("Shell.Application")

                    def qa_explorer():
                        foreground = ctypes.windll.user32.GetForegroundWindow()
                        for item in shell.Windows():
                            if item.HWND != foreground:
                                continue
                            if Path(item.FullName).name.lower() != "explorer.exe":
                                continue
                            url = urlsplit(item.LocationURL)
                            # Explorer tabs can share an HWND; inspect every match.
                            if url.scheme == "file" and Path(unquote(url.path).lstrip("/")) == folder:
                                return True
                        return False

                    check(theme + ": Buka folder opens exact QA directory in Explorer", qa_explorer)
                    native.set_focus()
                    owned()
                    reveal(text_name)
                    owned()
                    click(row(text_name), double=True)
                    editor = Desktop(backend="win32").window(class_name="Notepad++", title_re=".*" + re.escape(text_name) + ".*")
                    check(theme + ": double-click opens Unicode QA text fixture in Notepad++",
                          lambda: editor.exists() and editor.handle == ctypes.windll.user32.GetForegroundWindow())
                    native.set_focus()
                    owned()
            except BaseException:
                try:
                    if native is not None and window is not None and ctypes.windll.user32.GetForegroundWindow() == native.handle:
                        native.capture_as_image().save(config / "failure.png")
                        report["failure_controls"] = [
                            {"name": item.window_text(), "type": item.element_info.control_type,
                             "visible": item.is_visible(), "rect": str(item.rectangle())}
                            for item in window.descendants(control_type="CheckBox")
                        ]
                except Exception as capture_error:
                    report["failure_capture_error"] = type(capture_error).__name__
                raise
            finally:
                cleanup = {"theme": theme, "isolated_app_stopped": False, "forced_termination": False}
                report.setdefault("cleanup", []).append(cleanup)

                def cleanup_error(step, error):
                    report.setdefault("cleanup_errors", []).append({
                        "theme": theme, "step": step, "error": type(error).__name__ + ": " + str(error),
                    })

                try:
                    result = subprocess.run([str(BIN / "rdlm.exe"), "exit"], env=env, capture_output=True, timeout=15)
                    cleanup["exit_code"] = result.returncode
                    if result.returncode != 0:
                        raise RuntimeError("QA exit returned code " + str(result.returncode))
                except Exception as cleanup_failure:
                    cleanup_error("exit", cleanup_failure)
                try:
                    process.wait(timeout=15)
                    cleanup["isolated_app_stopped"] = True
                except subprocess.TimeoutExpired as cleanup_failure:
                    cleanup_error("wait", cleanup_failure)
                    try:
                        # This Popen owns only the isolated GUI, never its shell handlers.
                        process.terminate()
                        cleanup["forced_termination"] = True
                        process.wait(timeout=10)
                        cleanup["isolated_app_stopped"] = True
                    except Exception as terminate_failure:
                        cleanup_error("terminate", terminate_failure)
                except Exception as cleanup_failure:
                    cleanup_error("wait", cleanup_failure)
    if report.get("cleanup_errors"):
        raise RuntimeError("QA cleanup failed; see cleanup_errors in report.json")
    report["status"] = "passed"
except BaseException as error:
    report["status"] = "failed"
    report["error"] = str(error)
    raise
finally:
    (ROOT / "report.json").write_text(json.dumps(report, indent=2), encoding="utf-8")
    print("Artifacts:", ROOT, flush=True)
