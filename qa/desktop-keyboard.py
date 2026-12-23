"""Native keyboard/UIA checks using isolated RDLM configuration and no registry writes."""
import argparse
import ctypes
from itertools import product
import json
import os
from pathlib import Path
import subprocess
import tempfile

from pywinauto import Desktop
from pywinauto.controls.uiawrapper import UIAWrapper
from pywinauto.keyboard import send_keys as native_send_keys
from pywinauto.timings import wait_until
from pywinauto.uia_defines import IUIA
from pywinauto.uia_element_info import UIAElementInfo

from desktop_visibility import focus_edges


BASE = Path(__file__).resolve().parents[1]
ARTIFACTS = Path(tempfile.mkdtemp(
    prefix="rdlm-keyboard-qa-",
    dir=Path(os.environ["LOCALAPPDATA"]) / "Temp" / "opencode",
))
report = {"checks": [], "artifacts": str(ARTIFACTS), "status": "running"}
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--layouts", nargs="+", choices=["wide", "narrow", "zoom200"],
                    default=["wide", "narrow", "zoom200"])
parser.add_argument("--bin-dir", type=Path, default=BASE / "target/debug",
                    help="Directory containing the GUI and CLI binaries under test")
args = parser.parse_args()
args.bin_dir = args.bin_dir.resolve()
for executable in ["rdlm-gui.exe", "rdlm.exe"]:
    if not (args.bin_dir / executable).is_file():
        parser.error("Missing binary: " + str(args.bin_dir / executable))
report["bin_dir"] = str(args.bin_dir)
ctypes.windll.user32.GetForegroundWindow.restype = ctypes.c_void_p


def require_foreground():
    if ctypes.windll.user32.GetForegroundWindow() != native.handle:
        raise AssertionError("Desktop focus left the isolated RDLM window; input stopped")


def send_keys(keys):
    require_foreground()
    native_send_keys(keys)


def focused_name():
    return IUIA().iuia.GetFocusedElement().CurrentName


def expect_focus(name):
    require_foreground()
    def matched():
        require_foreground()
        return focused_name() == name
    wait_until(8, 0.1, matched)
    focused = IUIA().iuia.GetFocusedElement()
    wait_until(8, 0.1, lambda: not focused.CurrentIsOffscreen)
    inside_window(native, UIAWrapper(UIAElementInfo(focused)))


def check(name, callback):
    callback()
    report["checks"].append(name)
    print("PASS:", name, flush=True)


def tab_to(name):
    for _ in range(32):
        if focused_name() == name:
            return
        previous = focused_name()
        send_keys("{TAB}")
        wait_until(8, 0.1, lambda: focused_name() != previous)
    raise AssertionError("Tab did not reach " + name)


def inside_window(native, control):
    def contained():
        outer, inner = native.rectangle(), control.rectangle()
        return (outer.left <= inner.left and outer.top <= inner.top
                and outer.right >= inner.right and outer.bottom >= inner.bottom)
    wait_until(8, 0.1, contained)


def painted_focus(name, path):
    expect_focus(name)
    require_foreground()
    control = UIAWrapper(UIAElementInfo(IUIA().iuia.GetFocusedElement()))
    outer, rect = native.rectangle(), control.rectangle()
    image = native.capture_as_image()
    image.save(path)
    relative = (rect.left - outer.left, rect.top - outer.top,
                rect.right - outer.left, rect.bottom - outer.top)
    focus_color = (252, 176, 126) if theme == "dark" else (158, 79, 8)
    edges = focus_edges(image, relative, scale * report[case]["control_height_ratio"], focus_color)
    report.setdefault("painted_focus", []).append({"case": case, "control": name, "edges": edges,
                                                  "rect": relative, "screenshot": str(path)})
    assert all(edges.values()), f"Painted focus clipped: {name}: {edges}, rect={relative}"


try:
    for theme, layout in product(["light", "dark"], args.layouts):
        case = theme + ":" + layout
        root = ARTIFACTS / (theme + "-" + layout)
        root.mkdir()
        (root / "settings.json").write_text(json.dumps({"apiEnabled": False}), encoding="utf-8")
        (root / "ui-theme.txt").write_text(theme, encoding="utf-8")
        env = dict(os.environ, RDLM_CONFIG_DIR=str(root))
        log = (root / "native.log").open("w", encoding="utf-8")
        process = subprocess.Popen([str(args.bin_dir / "rdlm-gui.exe")], env=env, stdout=log, stderr=log)
        try:
            native = Desktop(backend="win32").window(process=process.pid, title_re="Reverse Download Manager.*")
            native.wait("visible", timeout=30)
            native.set_focus()
            window = Desktop(backend="uia").window(handle=native.handle)
            window.child_window(title="Pengaturan", control_type="Button").wait("exists", timeout=15)
            dpi = ctypes.windll.user32.GetDpiForWindow(native.handle)
            scale = dpi / 96
            desired = (380, 600) if layout == "narrow" else (1100, 760)
            outer, client = native.rectangle(), native.client_rect()
            native.move_window(x=40, y=40,
                               width=round(desired[0] * scale) + outer.width() - client.width(),
                               height=round(desired[1] * scale) + outer.height() - client.height())
            wait_until(8, 0.1, lambda: abs(native.client_rect().width() - round(desired[0] * scale)) <= 2)
            settings = window.child_window(title="Pengaturan", control_type="Button").wrapper_object()
            baseline_height = settings.rectangle().height()
            if layout == "zoom200":
                send_keys("^0")
                for _ in range(10):
                    previous = settings.rectangle().height()
                    send_keys("^=")
                    wait_until(8, 0.1, lambda: settings.rectangle().height() > previous)
                ratio = settings.rectangle().height() / baseline_height
                assert abs(ratio - 2) < 0.06, f"200% zoom not observed: {ratio}"
            report[case] = {"dpi": dpi, "client_pixels": [native.client_rect().width(), native.client_rect().height()],
                            "zoom_requested": 2 if layout == "zoom200" else 1,
                            "control_height_ratio": settings.rectangle().height() / baseline_height}
            for name in ["Pengaturan", "Tema: " + ("terang" if theme == "light" else "gelap"), "Cari nama atau URL", "Urutkan"]:
                send_keys("{TAB}")
                check(case + ": Tab -> " + name, lambda name=name: expect_focus(name))
            send_keys("{ENTER}")
            window.child_window(title="Terbaru", control_type="Button").wait("exists", timeout=8)
            send_keys("{TAB}")
            check(case + ": popup Tab -> first option", lambda: expect_focus("Terbaru"))
            send_keys("{TAB}")
            check(case + ": popup Tab -> second option", lambda: expect_focus("Terlama"))
            send_keys("{ENTER}")
            check(case + ": selection restores trigger", lambda: expect_focus("Urutkan"))
            window.child_window(title="Terlama", control_type="Button").wait_not("exists", timeout=8)
            require_foreground()
            native.capture_as_image().save(root / "selected-sort.png")
            send_keys("{SPACE}")
            window.child_window(title="Terbaru", control_type="Button").wait("exists", timeout=8)
            send_keys("{ESC}")
            check(case + ": Escape restores trigger", lambda: expect_focus("Urutkan"))
            for name in ["Cari nama atau URL", "Tema: " + ("terang" if theme == "light" else "gelap"), "Pengaturan"]:
                send_keys("+{TAB}")
                check(case + ": Shift+Tab -> " + name, lambda name=name: expect_focus(name))
            send_keys("{ENTER}")
            check(case + ": settings initial focus", lambda: expect_focus("Folder untuk unduhan baru"))
            for _ in range(24):
                send_keys("{TAB}")
                if focused_name() == "Simpan pengaturan":
                    break
            check(case + ": settings Tab reaches save", lambda: expect_focus("Simpan pengaturan"))
            save = window.child_window(title="Simpan pengaturan", control_type="Button").wrapper_object()
            check(case + ": focused save visible", lambda: inside_window(native, save))
            check(case + ": focused save has both painted edges",
                  lambda: painted_focus("Simpan pengaturan", root / "settings-save-focus.png"))
            send_keys("{ESC}")
            check(case + ": modal Escape restores opener", lambda: expect_focus("Pengaturan"))
            require_foreground()
            window.child_window(title="Pengaturan", control_type="Button").click_input()
            expect_focus("Folder untuk unduhan baru")
            tab_to("Simpan pengaturan")
            expect_focus("Simpan pengaturan")
            before_settings = (root / "settings.json").read_text(encoding="utf-8")
            send_keys("{ENTER}")
            check(case + ": mouse-opened settings save persists",
                  lambda: wait_until(8, 0.1, lambda: (root / "settings.json").read_text(encoding="utf-8") != before_settings))
            send_keys("{ESC}")
            check(case + ": saved settings Escape restores opener", lambda: expect_focus("Pengaturan"))
            tab_to("Tambah unduhan")
            check(case + ": add with saved notice has both painted edges",
                  lambda: painted_focus("Tambah unduhan", root / "notice-add-focus.png"))
            if window.child_window(title="Tutup catatan", control_type="Button").exists():
                tab_to("Tutup catatan")
                check(case + ": dismiss notice has both painted edges",
                      lambda: painted_focus("Tutup catatan", root / "notice-dismiss-focus.png"))
                send_keys("{ENTER}")
                window.child_window(title="Tutup catatan", control_type="Button").wait_not("exists", timeout=8)
                check(case + ": keyboard dismiss removes notice", lambda: require_foreground())
            tab_to("Tindakan semua HTTP/HLS")
            send_keys("{ENTER}")
            window.child_window(title="Mulai semua yang dijeda", control_type="Button").wait("exists", timeout=8)
            for shortcut in ["{TAB}", "+{TAB}"]:
                send_keys(shortcut)
                check(case + ": disabled bulk options keep focus " + shortcut,
                      lambda: expect_focus("Tindakan semua HTTP/HLS"))
            send_keys("{ESC}")
            tab_to("Filter status")
            send_keys("{SPACE}")
            window.child_window(title="Gagal  0", control_type="Button").wait("exists", timeout=8)
            for name in ["Semua  0", "Selesai  0", "Gagal  0"]:
                send_keys("{TAB}")
                check(case + ": filter Tab -> " + name, lambda name=name: expect_focus(name))
            send_keys("{ENTER}")
            check(case + ": filter selection restores trigger", lambda: expect_focus("Filter status"))
            window.child_window(title="Gagal  0", control_type="Button").wait_not("exists", timeout=8)
            tab_to("Tambah unduhan")
            send_keys("{ENTER}")
            check(case + ": add initial focus", lambda: expect_focus("URL unduhan"))
            send_keys("{ESC}")
            check(case + ": add Escape restores opener", lambda: expect_focus("Tambah unduhan"))
            check(case + ": restored add has both painted edges",
                  lambda: painted_focus("Tambah unduhan", root / "final-focus.png"))
            start = window.child_window(title="Mulai antrean", control_type="Button")
            pause = window.child_window(title="Jeda antrean", control_type="Button")
            assert not start.is_enabled() and pause.is_enabled(), "initial queue must be running"
            tab_to("Folder unduhan")
            cycle = []
            for _ in range(32):
                previous = focused_name()
                send_keys("{TAB}")
                wait_until(8, 0.1, lambda: focused_name() != previous)
                cycle.append(focused_name())
                if cycle[-1] == "Folder unduhan":
                    break
            assert cycle[-1] == "Folder unduhan", "Tab did not complete a full cycle"
            assert "Mulai antrean" not in cycle and {"Jeda antrean", "Atur batas"} <= set(cycle)
            report[case]["running_queue_tab_cycle"] = cycle
            check(case + ": full Tab cycle skips disabled queue start", lambda: require_foreground())
            tab_to("Jeda antrean")
            check(case + ": pause has both painted edges",
                  lambda: painted_focus("Jeda antrean", root / "queue-pause-focus.png"))
            send_keys("{ENTER}")
            check(case + ": pause changes queue state",
                  lambda: wait_until(8, 0.1, lambda: start.is_enabled() and not pause.is_enabled()))
            tab_to("Mulai antrean")
            check(case + ": enabled start has both painted edges",
                  lambda: painted_focus("Mulai antrean", root / "queue-start-focus.png"))
            send_keys("{ENTER}")
            check(case + ": start restores running queue state",
                  lambda: wait_until(8, 0.1, lambda: pause.is_enabled() and not start.is_enabled()))
            for name in ["Atur batas", "Folder unduhan"]:
                tab_to(name)
                check(case + ": footer painted focus -> " + name,
                      lambda name=name: painted_focus(name, root / (name.replace(" ", "-") + "-focus.png")))
            reply = subprocess.run([str(args.bin_dir / "rdlm.exe"), "list"], env=env,
                                   timeout=10, capture_output=True, text=True)
            assert reply.returncode == 0 and json.loads(reply.stdout) == [], "keyboard QA changed isolated downloads"
        except BaseException as error:
            report["status"] = "failed"
            report["error"] = str(error)
            try:
                if ctypes.windll.user32.GetForegroundWindow() == native.handle:
                    native.capture_as_image().save(root / "failure.png")
                    report["error_focus"] = focused_name()
                else:
                    report["capture_skipped"] = "Another application owns the foreground"
            except Exception as capture_error:
                report["capture_error"] = str(capture_error)
            raise
        finally:
            subprocess.run([str(args.bin_dir / "rdlm.exe"), "exit"], env=env, timeout=15, capture_output=True)
            try:
                process.wait(timeout=15)
            except subprocess.TimeoutExpired:
                process.terminate()
                process.wait(timeout=10)
            log.close()
    report["status"] = "passed"
finally:
    (ARTIFACTS / "report.json").write_text(json.dumps(report, indent=2), encoding="utf-8")
    print("Artifacts:", ARTIFACTS, flush=True)
