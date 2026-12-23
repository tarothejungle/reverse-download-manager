"""Native progress-window smoke test. Isolated HTTP fixture, no payload launch."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

from pywinauto import Desktop, win32functions
from pywinauto.keyboard import send_keys

ROOT = Path(__file__).resolve().parents[1]
BIN = ROOT / "target/debug"


class Fixture(BaseHTTPRequestHandler):
    def do_HEAD(self):
        self.reply(False)

    def do_GET(self):
        self.reply(True)

    def reply(self, body):
        self.send_response(200)
        self.send_header("Content-Type", "application/octet-stream")
        self.send_header("Content-Length", str(8 * 1024 * 1024))
        self.end_headers()
        if body:
            try:
                for _ in range(1024):
                    self.wfile.write(b"fixture\n" * 1024)
                    self.wfile.flush()
                    time.sleep(.03)
            except (ConnectionError, OSError):
                pass

    def log_message(self, *_):
        pass


def main():
    parser = argparse.ArgumentParser()
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--tray-hidden", action="store_true")
    mode.add_argument("--minimized", action="store_true")
    parser.add_argument("--bin", type=Path, default=BIN)
    args = parser.parse_args()
    root = Path(tempfile.mkdtemp(prefix="rdlm-progress-", dir=Path(os.environ["LOCALAPPDATA"]) / "Temp/opencode"))
    server = ThreadingHTTPServer(("127.0.0.1", 0), Fixture)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    report = {"artifacts": str(root), "checks": []}
    try:
        for theme in ["light", "dark"]:
            config = root / theme
            config.mkdir()
            (config / "settings.json").write_text(json.dumps({"apiEnabled": False, "downloadDir": str(config / "files")}), encoding="utf-8")
            (config / "ui-theme.txt").write_text(theme, encoding="utf-8")
            env = dict(os.environ, RDLM_CONFIG_DIR=str(config))
            def cli(*command):
                return subprocess.run([str(args.bin / "rdlm.exe"), *command], env=env, capture_output=True, text=True, timeout=15, check=True)
            log = (config / "native.log").open("w")
            process = subprocess.Popen([str(args.bin / "rdlm-gui.exe")], env=env, stdout=log, stderr=log)
            try:
                desktop = Desktop(backend="uia")
                main_window = desktop.window(process=process.pid, title_re="Reverse Download Manager.*")
                main_window.wait("visible", timeout=30)
                main_handle = main_window.handle
                deadline = time.monotonic() + 15
                while not (config / "app.port").exists() and time.monotonic() < deadline:
                    time.sleep(.1)
                if args.tray_hidden:
                    # WM_CLOSE exercises RDLM's real close-to-tray handler.
                    win32functions.PostMessage(main_handle, 0x0010, 0, 0)
                    main_window.wait_not("visible", timeout=10)
                    time.sleep(1)
                    report["checks"].append(theme + ": real close hides root to tray before add")
                elif args.minimized:
                    native_root = Desktop(backend="win32").window(handle=main_handle)
                    native_root.minimize()
                    assert native_root.is_minimized(), "root did not minimize"
                cli("add", f"http://127.0.0.1:{server.server_port}/fixture.bin", "--name", "progress-fixture.bin")
                progress = desktop.window(process=process.pid, title="Proses unduhan · RDM")
                progress.wait("visible", timeout=15)
                progress.wait("active", timeout=8)
                if args.tray_hidden:
                    assert not win32functions.IsWindowVisible(main_handle), "new item must not reveal main window"
                    report["checks"].append(theme + ": progress appears and activates while root stays hidden")
                elif args.minimized:
                    assert native_root.is_minimized(), "new item must not restore main window"
                    report["checks"].append(theme + ": progress appears and activates while root stays minimized")
                time.sleep(2)
                progress.capture_as_image().save(config / "progress.png")
                report["checks"].append(theme + ": new RPC item opens native progress")
                texts = [item.window_text() for item in progress.descendants()]
                (config / "controls.json").write_text(json.dumps(texts, indent=2), encoding="utf-8")
                assert "Lokasi file" in texts, texts
                assert "Menutup jendela tidak menghentikan unduhan." in texts, texts
                report["checks"].append(theme + ": secondary viewport content exposed through UIA")
                # The initial actionable control is Resume for this paused RPC add.
                progress.wait("active", timeout=3)
                send_keys("{ENTER}")
                deadline = time.monotonic() + 10
                while time.monotonic() < deadline:
                    items = json.loads(cli("list").stdout)
                    if items[0]["status"].lower() == "downloading":
                        break
                    time.sleep(.1)
                assert items[0]["status"].lower() == "downloading", items
                report["checks"].append(theme + ": keyboard Resume starts real engine")
                def wait_status(expected, timeout=15):
                    deadline = time.monotonic() + timeout
                    while time.monotonic() < deadline:
                        current = json.loads(cli("list").stdout)
                        if current[0]["status"].lower() == expected:
                            return current[0]
                        time.sleep(.15)
                    raise AssertionError(current)
                progress.child_window(title="Jeda", control_type="Button").wait("visible", timeout=10)
                progress.child_window(title="Jeda", control_type="Button").invoke()
                wait_status("paused")
                report["checks"].append(theme + ": Pause changes real engine state")
                progress.child_window(title="Lanjutkan", control_type="Button").wait("visible", timeout=10)
                progress.child_window(title="Lanjutkan", control_type="Button").invoke()
                wait_status("downloading")
                report["checks"].append(theme + ": Resume after Pause changes real engine state")
                send_keys("{TAB}{ESC}")
                progress.wait_not("visible", timeout=10)
                assert len(json.loads(cli("list").stdout)) == 1
                report["checks"].append(theme + ": Tab and Escape close window without removing download")
                wait_status("finished", timeout=65)
                payload = config / "files/progress-fixture.bin"
                assert payload.read_bytes() == b"fixture\n" * 1024 * 1024
                report["checks"].append(theme + ": closed progress still finishes exact fixture payload")
            finally:
                try:
                    cli("exit")
                    process.wait(timeout=20)
                finally:
                    if process.poll() is None:
                        process.terminate()
                        process.wait(timeout=10)
                    log.close()
        report["status"] = "passed"
    except Exception as error:
        report["status"] = "failed"
        report["error"] = f"{type(error).__name__}: {error}"
        raise
    finally:
        server.shutdown()
        server.server_close()
        (root / "report.json").write_text(json.dumps(report, indent=2), encoding="utf-8")
        print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
