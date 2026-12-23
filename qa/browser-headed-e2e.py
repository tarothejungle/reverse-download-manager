"""Exclusive desktop QA: real optional prompts, folder selection, closed-app wake.

Run only while Windows is unlocked and the user has approved exclusive input:
  python qa/browser-headed-e2e.py --browser chrome --exclusive-desktop
No optional permission is pre-granted or mocked. Production profiles/hosts are untouched.
Picker selection is verified separately from delivery into an isolated typed QA folder.
"""

import argparse
from contextlib import nullcontext
import importlib.util
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import threading
import uuid
import winreg

from playwright.sync_api import expect, sync_playwright
from pywinauto import Desktop
from pywinauto.timings import wait_until

from desktop_guard import DesktopGuard


ROOT = Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location("capture_qa", ROOT / "qa/browser-capture-e2e.py")
shared = importlib.util.module_from_spec(spec)
spec.loader.exec_module(shared)


class Fixture(shared.Fixture):
    def do_GET(self):
        if self.path != "/source":
            return super().do_GET()
        body = b'<!doctype html><html lang="en"><title>RDLM isolated headed fixture</title><a href="/fixture.zip" download="headed.zip">Download fixture</a></html>'
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


def permission_button_names(accept):
    return {"Allow", "Add"} if accept else {"Deny", "Cancel"}


def cleanup_run(report, run, context, registered, registry_key, playwright,
                config, binaries, env, server):
    def attempt(step, action):
        try:
            action()
            return True
        except Exception as error:
            report["status"] = "failed"
            report.setdefault("cleanup_errors", []).append({
                "step": step, "error": f"{type(error).__name__}: {error}"})
            return False

    def remove_host():
        try:
            winreg.DeleteKey(winreg.HKEY_CURRENT_USER, registry_key)
        except FileNotFoundError:
            pass

    if registered and attempt("qa_host", remove_host):
        report["qa_host_removed"] = True
    def stop_app():
        if not (config / "app.port").exists():
            return
        stopped = subprocess.run([str(binaries / "rdlm.exe"), "exit"], env=env,
            capture_output=True, timeout=15, creationflags=subprocess.CREATE_NO_WINDOW)
        report["exit_code"] = stopped.returncode
        if stopped.returncode != 0:
            raise RuntimeError(f"Isolated app exit returned {stopped.returncode}")
        shared.wait_for(lambda: not (config / "app.port").exists(), "isolated GUI shutdown")

    attempt("isolated_app", stop_app)
    report["isolated_app_stopped"] = not (config / "app.port").exists()
    if context:
        attempt("browser", context.close)
    if playwright:
        attempt("playwright", playwright.stop)
    attempt("fixture_shutdown", server.shutdown)
    attempt("fixture_close", server.server_close)
    attempt("report", lambda: (run / "report.json").write_text(
        json.dumps(report, indent=2, ensure_ascii=False), encoding="utf-8"))
    print(json.dumps(report, indent=2, ensure_ascii=True))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--browser", choices=["chrome", "edge", "brave"], default="chrome")
    parser.add_argument("--exclusive-desktop", action="store_true")
    parser.add_argument("--cookie-first", action="store_true", default=True,
        help="Test HTTPS host/cookie denial before any broad host grant")
    parser.add_argument("--skip-cookie-denial", action="store_true",
        help="Run picker/wake independently; cookie denial remains unverified")
    args = parser.parse_args()
    # Previously approved host warnings may be silently granted again by Chrome.
    # The default path tests HTTPS denial before the first broad host approval.
    if not args.exclusive_desktop:
        parser.error("Exclusive desktop consent is required; do not run unattended")
    DesktopGuard.interactive()
    executable = shared.browser_executable(args.browser)
    if not executable:
        parser.error("Selected browser is not installed")
    run = Path(tempfile.mkdtemp(prefix="rdlm-headed-qa-", dir=shared.TEMP))
    config, binaries, extension = run / "config", run / "bin", run / "extension"
    config.mkdir()
    binaries.mkdir()
    for name in ["rdlm-gui.exe", "rdlm.exe", "rdlm-server.exe", "rdlm-native-host.exe"]:
        shutil.copy2(ROOT / "target/debug" / name, binaries / name)
    (config / "settings.json").write_text(json.dumps({"apiEnabled": False,
        "downloadDir": str(run / "default-folder")}), encoding="utf-8")
    shutil.copytree(ROOT / "browser-extension", extension,
        ignore=shutil.ignore_patterns("*.test.cjs", "README.md"))
    host = "com.rdlm.qa_" + uuid.uuid4().hex
    manifest_path = extension / "manifest.json"
    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    manifest["background"]["service_worker"] = "qa-background.js"
    manifest_path.write_text(json.dumps(manifest), encoding="utf-8")
    (extension / "qa-background.js").write_text("""const native = chrome.runtime.sendNativeMessage.bind(chrome.runtime);
chrome.runtime.sendNativeMessage = async (host, message) => {
  if (host !== 'com.rdlm.native_host') throw Error('Unexpected host');
  await chrome.storage.session.set({ ['qa-native:' + message.id]: message.content.action });
  return native(%s, message);
};
importScripts('background.js');
""" % json.dumps(host), encoding="utf-8")
    env = dict(os.environ, RDLM_CONFIG_DIR=str(config))
    env.pop("RDLM_NO_WAKE", None)
    key_root = r"Software\Microsoft\Edge\NativeMessagingHosts" if args.browser == "edge" else r"Software\Google\Chrome\NativeMessagingHosts"
    registry_key = key_root + "\\" + host
    report = {"browser": args.browser, "artifacts": str(run), "checks": [], "status": "running",
        "limitations": ["Unpacked QA, not store installation", "HTTP local fixture, not an authenticated live site",
            "Picker selects Downloads, then delivery uses a typed isolated QA folder; no file is written to Downloads",
            "Cookie scope is permission denial on an invalid fixture host; no authenticated HTTPS transfer"]}
    server = shared.ThreadingHTTPServer(("127.0.0.1", 0), Fixture)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    context = None
    registered = False
    guard = None
    playwright = None
    try:
        # Keep the driver alive until browser/native cleanup has completed.
        with nullcontext(sync_playwright().start()) as playwright:
            options = {"headless": False, "executable_path": executable, "env": env,
                "accept_downloads": True, "downloads_path": str(run / "browser-downloads"),
                "args": ["--enable-unsafe-extension-debugging", "--no-first-run",
                    "--no-default-browser-check", "--lang=en-US"]}
            if args.browser == "chrome":
                options["ignore_default_args"] = ["--disable-extensions"]
            else:
                options["args"] += [f"--disable-extensions-except={extension}", f"--load-extension={extension}"]
            context = playwright.chromium.launch_persistent_context(str(run / "profile"), **options)
            context.set_default_timeout(15000)
            cdp = context.browser.new_browser_cdp_session()
            browser_pid = next(item["id"] for item in cdp.send("SystemInfo.getProcessInfo")["processInfo"]
                if item["type"] == "browser")
            guard = DesktopGuard(browser_pid, binaries)
            initial = Desktop(backend="win32").window(process=browser_pid, class_name="Chrome_WidgetWin_1")
            initial.wait("visible", timeout=15)
            # One startup acquisition is covered by exclusive desktop consent.
            # After this point the guard never reclaims another app's focus.
            initial.set_focus()
            guard.require()
            report["foreground_guard_armed"] = True
            if args.browser == "chrome":
                extension_id = cdp.send("Extensions.loadUnpacked", {"path": str(extension)})["id"]
                bootstrap = context.new_page()
                bootstrap.goto(f"chrome-extension://{extension_id}/manifest.json")
                bootstrap.evaluate("() => chrome.runtime.sendMessage({action:'settings:get'})")
                worker = next((item for item in context.service_workers if extension_id in item.url), None)
                if not worker:
                    worker = context.wait_for_event("serviceworker")
                bootstrap.close()
            else:
                worker = context.service_workers[0] if context.service_workers else context.wait_for_event("serviceworker")
                extension_id = worker.url.split("/")[2]
            report["version"] = context.browser.version
            native_manifest = run / "native-host.json"
            native_manifest.write_text(json.dumps({"name": host, "description": "RDLM isolated headed QA",
                "path": str(binaries / "rdlm-native-host.exe"), "type": "stdio",
                "allowed_origins": [f"chrome-extension://{extension_id}/"]}), encoding="utf-8")
            with winreg.CreateKey(winreg.HKEY_CURRENT_USER, registry_key) as key:
                registered = True
                winreg.SetValueEx(key, "", 0, winreg.REG_SZ, str(native_manifest))

            def check(name):
                guard.require()
                report["checks"].append(name)
                print("PASS:", name, flush=True)

            def click(locator):
                report["stage"] = "before click " + str(locator)
                guard.require()
                locator.click()
                report["stage"] = "after click " + str(locator)

            def adds():
                return worker.evaluate("""async () => Object.entries(await chrome.storage.session.get(null))
                    .filter(([key, value]) => key.startsWith('qa-native:') && ['add','addWithFolder'].includes(value)).length""")

            def permission_button(accept, screenshot):
                report["stage"] = "waiting for permission " + screenshot
                selected = []
                def ready():
                    handle = guard.require()
                    window = Desktop(backend="uia").window(handle=handle).wrapper_object()
                    names = permission_button_names(accept)
                    matches = [button for button in window.descendants(control_type="Button")
                        if button.window_text() in names and button.is_visible() and button.is_enabled()]
                    if len(matches) != 1:
                        return False
                    selected[:] = [(window, matches[0])]
                    return True
                wait_until(15, 0.1, ready)
                guard.require()
                window, button = selected[0]
                report.setdefault("permission_controls", []).append(button.window_text())
                report.setdefault("permission_geometry", []).append({
                    "window": str(window.rectangle()), "button": str(button.rectangle()),
                    "handle": window.handle, "pid": window.process_id()})
                window.capture_as_image().save(run / screenshot)
                popup.wait_for_timeout(1500)
                guard.require()
                button.click_input()
                popup.wait_for_timeout(250)
                guard.require()
                report.setdefault("permission_after_input", []).append([
                    {"name": item.window_text(), "focused": item.has_keyboard_focus()}
                    for item in window.descendants(control_type="Button")
                    if item.is_visible()])

            popup = context.new_page()
            report["stage"] = "opening popup"
            popup.goto(f"chrome-extension://{extension_id}/popup.html")
            expect(popup.locator("#connection-status")).to_have_text("Tidak terhubung")
            assert not (config / "app.port").exists() and adds() == 0
            check("passive popup status does not wake a closed app")
            report["stage"] = "requesting global permission"
            if args.skip_cookie_denial:
                click(popup.locator("#grant-capture"))
                permission_button(False, "global-denied.png")
                expect(popup.locator("#status")).to_contain_text("Izin semua situs ditolak")
                assert not worker.evaluate("() => chrome.permissions.contains({origins:['http://*/*','https://*/*']})")
                check("real global permission denial leaves broad capture permission absent")
                click(popup.locator("#grant-capture"))
                permission_button(True, "global-allowed.png")
                expect(popup.locator("#grant-capture")).to_be_hidden()
                expect(popup.locator("#global-capture")).to_be_checked()
                assert worker.evaluate("() => chrome.permissions.contains({origins:['http://*/*','https://*/*']})")
                assert not (config / "app.port").exists() and adds() == 0
                check("real global permission grant enables capture without waking or adding")

            if args.skip_cookie_denial:
                report["limitations"].append("Cookie denial explicitly skipped to isolate HTTP picker/wake")
            else:
                worker.evaluate("() => chrome.permissions.remove({origins:['http://*/*','https://*/*']})")
                assert not worker.evaluate("() => chrome.permissions.contains({origins:['https://rdlm-qa.invalid/*']})")
                guard.require()
                popup.locator("#url").fill("https://rdlm-qa.invalid/archive.zip")
                with context.expect_page() as opened:
                    click(popup.locator("#add"))
                private = opened.value
                expect(private.locator("#accept")).to_be_enabled()
                assert not worker.evaluate("() => chrome.permissions.contains({permissions:['cookies']})")
                click(private.locator("#accept"))
                permission_button(False, "cookie-denied.png")
                expect(private.locator("#status")).to_contain_text("Izin cookie ditolak")
                assert adds() == 0 and not (config / "app.port").exists()
                check("HTTPS approval requests real host/cookie permission; denial sends nothing and does not wake")
                click(private.locator("#cancel"))
                click(popup.locator("#grant-capture"))
                permission_button(True, "global-restored.png")
                expect(popup.locator("#global-capture")).to_be_checked()

            source = context.new_page()
            source.goto(f"http://127.0.0.1:{server.server_port}/source")
            source.wait_for_selector("html[data-rdlm-capture]", state="attached")
            with context.expect_page() as opened:
                click(source.get_by_role("link", name="Download fixture"))
            approval = opened.value
            expect(approval.locator("#accept")).to_be_enabled()
            assert adds() == 0 and not (config / "app.port").exists()
            check("global HTTP capture opens approval while app stays closed")
            guard.require()
            approval.locator("#folder").fill(str(run / "typed-choice"))
            click(approval.locator("#browse-folder"))
            dialog = []
            def picker_visible():
                handle = guard.require()
                window = Desktop(backend="uia").window(handle=handle).wrapper_object()
                if window.element_info.class_name != "#32770":
                    return False
                pid = window.element_info.process_id
                image = guard.image_path(pid)
                if image is None or image.name.casefold() != "powershell.exe":
                    return False
                dialog[:] = [window]
                return True
            wait_until(15, 0.1, picker_visible)
            guard.require()
            dialog[0].capture_as_image().save(run / "native-picker.png")
            buttons = [button for button in dialog[0].descendants(control_type="Button")
                if button.window_text() in {"Cancel", "Batal"} and button.is_visible()]
            assert len(buttons) == 1, "Native picker cancel control is ambiguous"
            guard.require()
            buttons[0].click_input()
            expect(approval.locator("#folder-status")).to_contain_text("Pilihan dibatalkan")
            expect(approval.locator("#folder")).to_have_value(str(run / "typed-choice"))
            assert adds() == 0 and not (config / "app.port").exists()
            check("real Windows folder picker cancellation keeps typed destination and does not wake")
            chosen = run / "picker-choice"
            chosen.mkdir()
            click(approval.locator("#browse-folder"))
            wait_until(15, 0.1, picker_visible)
            guard.require()
            (run / "picker-controls.json").write_text(json.dumps([
                {"type": item.element_info.control_type, "name": item.window_text(),
                 "id": item.element_info.automation_id}
                for item in dialog[0].descendants()], indent=2), encoding="utf-8")
            folders = [item for item in dialog[0].descendants(control_type="TreeItem")
                if item.window_text() == "Downloads" and item.is_visible()]
            assert len(folders) == 1, "Native picker Downloads node is ambiguous"
            guard.require()
            folders[0].select()
            buttons = [item for item in dialog[0].descendants(control_type="Button")
                if item.window_text() in {"Select Folder", "Select folder", "Pilih Folder", "Pilih folder", "OK"}
                and item.is_visible() and item.is_enabled()]
            assert len(buttons) == 1, "Native picker selection control is ambiguous"
            guard.require()
            dialog[0].capture_as_image().save(run / "picker-selected.png")
            buttons[0].click_input()
            expect(approval.locator("#folder")).not_to_have_value(str(run / "typed-choice"))
            assert Path(approval.locator("#folder").input_value()).name.casefold() == "downloads"
            assert adds() == 0 and not (config / "app.port").exists()
            check("real Windows picker selects destination without adding or waking")
            guard.require()
            approval.locator("#folder").fill(str(chosen))
            approval.locator("#name").fill("headed-approved.zip")
            with approval.expect_event("close"):
                click(approval.locator("#accept"))
            output = chosen / "headed-approved.zip"
            shared.wait_for(lambda: output.is_file() and output.read_bytes() == shared.PAYLOAD,
                "approved output after real GUI wake")
            assert (config / "app.port").exists() and adds() == 1
            app_windows = [window for window in Desktop(backend="win32").windows()
                if guard.image_path(window.process_id()) == binaries / "rdlm-gui.exe"]
            assert any(window.is_visible() for window in app_windows), "GUI wake did not show the application"
            guard.require()
            next(window for window in app_windows if window.is_visible()).capture_as_image().save(run / "woken-gui.png")
            check(f"approval wakes the actual copied GUI and delivers exactly {len(shared.PAYLOAD)} bytes once")
            report["status"] = "passed"
    except Exception as error:
        report["status"] = "failed"
        report["error"] = f"{type(error).__name__}: {error}"
        if guard:
            try:
                handle = guard.require()
                Desktop(backend="win32").window(handle=handle).capture_as_image().save(run / "failure.png")
            except Exception:
                report["failure_capture_skipped"] = "Foreground is not owned by QA"
    finally:
        cleanup_run(report, run, context, registered, registry_key, playwright,
                    config, binaries, env, server)
    raise SystemExit(0 if report["status"] == "passed" else 1)


if __name__ == "__main__":
    main()
