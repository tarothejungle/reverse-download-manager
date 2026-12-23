"""Isolated UI -> native host -> engine QA. Requires Playwright's Chromium.

Run after cargo build --workspace:
  python qa/browser-capture-e2e.py --browsers chromium chrome edge brave

Only the worker's native host name is redirected to a per-run QA registration.
Native replies, the approval page and the download engine are not mocked.
No production browser profile or registry entry of RDLM or another app is changed.
"""

import argparse
import json
import os
import re
import shutil
import subprocess
import tempfile
import threading
import time
import uuid
import winreg
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from playwright.sync_api import expect, sync_playwright


ROOT = Path(__file__).resolve().parents[1]
TEMP = Path(os.environ["LOCALAPPDATA"]) / "Temp" / "opencode"
PAYLOAD = b"PK\x03\x04" + bytes(range(251)) * 2048
SOURCE = "https://drive.google.com/rdlm-controlled-qa"


class Fixture(BaseHTTPRequestHandler):
    requests = []

    def do_HEAD(self):
        self.send_file(head=True)

    def do_GET(self):
        self.send_file()

    def send_file(self, head=False):
        path = self.path.split('?', 1)[0]
        if path == '/attachment-page':
            body = b'''<!doctype html><html lang="en"><title>RDLM async attachment fixture</title>
<script>window.sourceDocumentNonce=crypto.randomUUID();setTimeout(async () => { await Promise.resolve(); location.href='/attachment-redeem'; },250);</script></html>'''
            self.send_response(200)
            self.send_header('Content-Type', 'text/html')
            self.send_header('Content-Length', str(len(body)))
            self.end_headers()
            if not head:
                self.wfile.write(body)
            return
        if path == '/attachment-redeem':
            self.send_response(302)
            self.send_header('Location', '/opaque-ticket')
            self.end_headers()
            return
        if path == '/opaque-ticket' and self.headers.get('Cookie') != 'rdlm_qa_session=fixture-only':
            self.send_response(303)
            self.send_header('Location', '/qa-login')
            self.end_headers()
            return
        if path == '/qa-login':
            body = b'<html><title>Masuk - QA</title></html>'
            self.send_response(200)
            self.send_header('Content-Type', 'text/html')
            self.send_header('Content-Length', str(len(body)))
            self.end_headers()
            if not head:
                self.wfile.write(body)
            return
        start, end = 0, len(PAYLOAD) - 1
        match = re.fullmatch(r"bytes=(\d+)-(\d*)", self.headers.get("Range", ""))
        if match:
            start = int(match[1])
            if match[2]:
                end = min(int(match[2]), end)
        self.requests.append({"method": self.command, "range": self.headers.get("Range")})
        self.send_response(206 if match else 200)
        self.send_header("Content-Type", "application/zip")
        self.send_header("Accept-Ranges", "bytes")
        self.send_header("Content-Disposition", 'attachment; filename="server-name.zip"')
        self.send_header("Content-Length", str(end - start + 1))
        if match:
            self.send_header("Content-Range", f"bytes {start}-{end}/{len(PAYLOAD)}")
        self.end_headers()
        if not head:
            try:
                self.wfile.write(PAYLOAD[start:end + 1])
            except (BrokenPipeError, ConnectionResetError, ConnectionAbortedError):
                pass

    def log_message(self, *_args):
        pass


def wait_for(check, label, timeout=20):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if check():
            return
        threading.Event().wait(0.05)
    raise AssertionError(f"Timeout: {label}")


def browser_executable(name):
    paths = {
        "chrome": ["Google/Chrome/Application/chrome.exe"],
        "edge": ["Microsoft/Edge/Application/msedge.exe"],
        "brave": ["BraveSoftware/Brave-Browser/Application/brave.exe"],
        "opera": ["Programs/Opera/opera.exe", "Opera/opera.exe"],
    }
    for root in [os.environ.get("LOCALAPPDATA"), os.environ.get("ProgramFiles"), os.environ.get("ProgramFiles(x86)")]:
        if root:
            for relative in paths.get(name, []):
                path = Path(root) / relative
                if path.is_file():
                    return str(path)
    return None


def await_global_capture(worker):
    return worker.evaluate('''async () => {
      await captureSettingsMessage({action:'settings:setGlobal',enabled:true},
        {url:chrome.runtime.getURL('popup.html')});
      return (await chrome.declarativeNetRequest.getDynamicRules()).length === 1;
    }''')


def run_browser(playwright, name, binary_dir, artifact_root, fixture_url, extension_source, headed=False, gui=False, tray_hidden=False):
    result = {"browser": name, "checks": [], "errors": []}
    executable = browser_executable(name)
    if name != "chromium" and not executable:
        return {**result, "status": "unavailable"}

    run = artifact_root / name
    run.mkdir()
    config = run / "config"
    config.mkdir()
    default_folder = run / "default-folder"
    (config / "settings.json").write_text(json.dumps({"apiEnabled": False, "downloadDir": str(default_folder)}), encoding="utf-8")
    env = {**os.environ, "RDLM_CONFIG_DIR": str(config), "RDLM_NO_WAKE": "1"}
    host_name = "com.rdlm.qa_" + uuid.uuid4().hex
    extension = run / "extension"
    shutil.copytree(extension_source, extension, ignore=shutil.ignore_patterns("*.test.cjs", "README.md"))
    extension_manifest = json.loads((extension / "manifest.json").read_text(encoding="utf-8"))
    extension_manifest["background"]["service_worker"] = "qa-background.js"
    # Only synthetic fixture origins are pre-granted in this isolated QA copy.
    extension_manifest["host_permissions"] = list(dict.fromkeys([
        *extension_manifest.get("host_permissions", []), "https://panel.example.test/*",
        "https://files.example.test/*", "http://*/*", "https://*/*"
    ]))
    (extension / "manifest.json").write_text(json.dumps(extension_manifest), encoding="utf-8")
    # The adapter runs on every worker start, so a restart cannot reach a production host.
    (extension / "qa-background.js").write_text("""const qaNative = chrome.runtime.sendNativeMessage.bind(chrome.runtime);
globalThis.qaWorkerGeneration = crypto.randomUUID();
chrome.runtime.sendNativeMessage = async (name, message) => {
  if (name !== 'com.rdlm.native_host') throw Error('Unexpected native host');
  await chrome.storage.session.set({ ['qa-native:' + message.id]: message.content.action });
  return qaNative(%s, message);
};
importScripts('background.js');
""" % json.dumps(host_name), encoding="utf-8")
    registry_root = r"Software\Microsoft\Edge\NativeMessagingHosts" if name == "edge" else r"Software\Google\Chrome\NativeMessagingHosts"
    registry_key = registry_root + "\\" + host_name
    context = None
    engine = None
    registered = False
    log = (run / "engine.log").open("w", encoding="utf-8")
    try:
        engine = subprocess.Popen([str(binary_dir / ("rdlm-gui.exe" if gui else "rdlm-server.exe"))], env=env, stdout=log, stderr=log, creationflags=subprocess.CREATE_NO_WINDOW)
        wait_for(lambda: (config / "app.port").is_file(), "isolated engine ready")
        options = {"headless": not headed, "no_viewport": True, "accept_downloads": True, "downloads_path": str(run / "browser-downloads"), "env": env,
                   "args": ["--enable-unsafe-extension-debugging", "--no-first-run", "--no-default-browser-check"]}
        if name == "chrome":
            # CDP loading still respects Playwright's default extension-disable flag.
            options["ignore_default_args"] = ["--disable-extensions"]
        if name != "chrome":
            options["args"] += [f"--disable-extensions-except={extension}", f"--load-extension={extension}"]
        if executable:
            options["executable_path"] = executable
        else:
            options["channel"] = "chromium"
        context = playwright.chromium.launch_persistent_context(str(run / "profile"), **options)
        context.set_default_timeout(15000)
        context.on("page", lambda page: page.on("pageerror", lambda error: result["errors"].append(str(error))))
        cdp = context.browser.new_browser_cdp_session()
        if name == "chrome":
            loaded = cdp.send("Extensions.loadUnpacked", {"path": str(extension)})
            extension_id = loaded["id"]
            # Wake the lazy MV3 worker with a settings-only message, never a native call.
            wake_page = context.new_page()
            wake_page.goto(f"chrome-extension://{extension_id}/manifest.json")
            wake_page.evaluate("() => chrome.runtime.sendMessage({action:'settings:get'})")
            worker = next((item for item in context.service_workers if extension_id in item.url), None)
            if not worker:
                worker = context.wait_for_event("serviceworker", predicate=lambda item: extension_id in item.url)
            wake_page.close()
        else:
            worker = context.service_workers[0] if context.service_workers else context.wait_for_event("serviceworker")
            extension_id = worker.url.split("/")[2]
        result["version"] = context.browser.version
        manifest = run / "native-host.json"
        manifest.write_text(json.dumps({"name": host_name, "description": "RDLM isolated approval UI QA",
            "path": str(binary_dir / "rdlm-native-host.exe"), "type": "stdio",
            "allowed_origins": [f"chrome-extension://{extension_id}/"]}), encoding="utf-8")
        with winreg.CreateKey(winreg.HKEY_CURRENT_USER, registry_key) as key:
            winreg.SetValueEx(key, "", 0, winreg.REG_SZ, str(manifest))
        registered = True
        def native_adds():
            return worker.evaluate("""async () => Object.entries(await chrome.storage.session.get(null))
              .filter(([key, action]) => key.startsWith('qa-native:') && ['add','addWithFolder'].includes(action)).length""")

        def downloads_snapshot():
            return worker.evaluate("""async () => (await chrome.downloads.search({})).map(item => ({
              id:item.id, state:item.state, filename:item.filename, byExtensionId:item.byExtensionId,
              bytesReceived:item.bytesReceived, totalBytes:item.totalBytes, error:item.error, paused:item.paused
            }))""")

        def engine_items():
            reply = subprocess.run([str(binary_dir / "rdlm.exe"), "list"], env=env, capture_output=True, text=True, timeout=10, creationflags=subprocess.CREATE_NO_WINDOW)
            assert reply.returncode == 0, reply.stderr
            return json.loads(reply.stdout)

        def fixture(route):
            route.fulfill(status=200, content_type="text/html", body=f'<!doctype html><html lang="en"><title>RDLM controlled fixture, not Drive</title><a href="{fixture_url}" download="server-name.zip">Download fixture</a><a href="/rdlm-ordinary-qa">Ordinary navigation</a></html>')

        context.route("https://drive.google.com/**", fixture)
        early_requests = []

        def early_fixture(route):
            if "/download?" in route.request.url or "/export?" in route.request.url:
                early_requests.append(route.request.url)
                route.fulfill(content_type="application/zip", headers={
                    "Content-Disposition": 'attachment; filename="fixture.zip"'
                }, body=PAYLOAD)
                return
            route.fulfill(content_type="text/html", body=f'''<!doctype html><html lang="en">
<title>RDLM synthetic download fixture</title>
<button id="open">Session open</button><button id="frame">Session frame</button>
<button id="generated">Generated download</button>
<script>
document.querySelector('#open').onclick = () => window.open('/cpsess123456/download?file=fixture.zip');
document.querySelector('#frame').onclick = () => {{
  const frame = document.createElement('iframe'); frame.name = 'download_box_fixture';
  frame.style.display = 'none'; document.body.appendChild(frame);
  frame.src = '/cpsess123456/download?file=fixture.zip';
}};
document.querySelector('#generated').onclick = () => {{
  const link = document.createElement('a'); link.href = {json.dumps(fixture_url)};
  link.download = 'fixture.zip'; document.body.appendChild(link); link.click(); link.remove();
}};
</script></html>''')

        context.route("https://panel.example.test/**", early_fixture)
        context.route("https://files.example.test/**", early_fixture)
        popup = context.new_page()
        popup.goto(f"chrome-extension://{extension_id}/popup.html")
        expect(popup.locator("#connection-status")).to_have_text("Terhubung ke RDM")
        assert native_adds() == 0
        result["checks"].append("popup handshake reaches isolated engine without adding items")
        for origin in ["https://panel.example.test", "https://files.example.test"]:
            worker.evaluate("""async origin => captureSettingsMessage(
              {action:'settings:setSite',origin,enabled:true}, {url:chrome.runtime.getURL('popup.html')})""", origin)
        for url, selector in [
            ("https://panel.example.test/cpsess123456/frontend/meridian/index.html#/files", "#open"),
            ("https://panel.example.test/cpsess123456/frontend/meridian/index.html#/files", "#frame"),
            ("https://files.example.test/reports", "#generated"),
        ]:
            probe = context.new_page()
            probe.goto(url)
            probe.wait_for_selector("html[data-rdlm-capture]", state="attached")
            before_downloads = downloads_snapshot()
            before_requests = len(Fixture.requests)
            before_pages = len(context.pages)
            with context.expect_page() as opened:
                probe.locator(selector).click()
            review = opened.value
            expect(review.locator("#accept")).to_be_enabled()
            expect(review.get_by_text("Chrome belum memulai unduhan. Pilih tempat melanjutkan.", exact=True)).to_be_visible()
            probe.wait_for_timeout(300)
            assert len(context.pages) == before_pages + 1, "Expected exactly one approval and no extra browser window"
            assert downloads_snapshot() == before_downloads
            assert len(Fixture.requests) == before_requests and not early_requests
            assert native_adds() == 0 and not engine_items()
            with review.expect_event("close"):
                review.get_by_role("button", name="Batalkan unduhan").click()
            assert downloads_snapshot() == before_downloads and native_adds() == 0
            result["checks"].append(f"real registered extension {selector}: one early approval, no file request/browser download/native delivery; cancel stays idle")
            probe.close()
        source = context.new_page()
        source.goto(SOURCE)
        source.wait_for_selector("html[data-rdlm-capture]", state="attached")

        def approval():
            with context.expect_page() as opened:
                source.get_by_role("link", name="Download fixture").click()
            page = opened.value
            expect(page.locator("#accept")).to_be_enabled()
            assert source.url == SOURCE
            return page

        generated = context.new_page()
        generated.goto("https://files.example.test/reports")
        generated.wait_for_selector("html[data-rdlm-capture]", state="attached")
        with context.expect_page() as opened:
            generated.locator("#generated").click()
        first = opened.value
        expect(first.locator("#accept")).to_be_enabled()
        assert native_adds() == 0 and not engine_items()
        result["checks"].append("link opens approval before navigation or native delivery")
        first.locator("#folder").fill(str(run / "discarded-choice"))
        first.get_by_role("button", name="Pakai bawaan").click()
        expect(first.locator("#folder")).to_have_value("")
        first.locator("#name").fill("chosen-name.zip")
        expect(first.locator("#name")).to_have_value("chosen-name.zip")
        first.locator("#folder").fill("relative-folder")
        first.get_by_role("button", name="Unduh lewat RDM").click()
        expect(first.locator("#status")).to_contain_text("path folder absolut")
        expect(first.locator("#accept")).to_be_enabled()
        assert native_adds() == 0
        result["checks"].append("invalid folder blocks send and keeps approval editable")
        chosen_folder = run / "chosen-folder"
        first.locator("#folder").fill(str(chosen_folder))
        if tray_hidden:
            from pywinauto import Desktop, win32functions
            main_window = Desktop(backend="uia").window(process=engine.pid, title_re="Reverse Download Manager.*")
            main_window.wait("visible", timeout=15)
            main_handle = main_window.handle
            win32functions.PostMessage(main_handle, 0x0010, 0, 0)
            main_window.wait_not("visible", timeout=10)
            first.wait_for_timeout(1000)
            result["checks"].append("root closed to real tray before browser approval")
        with first.expect_event("close"):
            first.get_by_role("button", name="Unduh lewat RDM").dblclick()
        if gui:
            from pywinauto import Desktop
            progress = Desktop(backend="uia").window(process=engine.pid, title="Proses unduhan · RDM")
            progress.wait("visible", timeout=15)
            progress.wait("active", timeout=8)
            if tray_hidden:
                assert not win32functions.IsWindowVisible(main_handle), "progress must not reveal root window"
                result["checks"].append("browser approval wakes progress while root stays hidden in tray")
            result["checks"].append("approval hands foreground focus to progress without manual activation")
        output = chosen_folder / "chosen-name.zip"
        wait_for(lambda: output.is_file() and output.read_bytes() == PAYLOAD, "chosen filename and folder output")
        assert native_adds() == 1 and len(engine_items()) == 1
        generated.close()
        result["checks"].append(f"double-click delivers once; chosen file and folder contain exactly {len(PAYLOAD)} bytes")
        if gui:
            from pywinauto import Desktop
            progress = Desktop(backend="uia").window(process=engine.pid, title="Proses unduhan · RDM")
            progress.wait("visible", timeout=15)
            labels = [control.window_text() for control in progress.descendants()]
            assert "chosen-name.zip" in labels, labels
            assert "Lokasi file" in labels, labels
            progress.capture_as_image().save(run / "browser-native-progress.png")
            result["checks"].append("browser approval opens accessible native GUI progress for exact delivered item")

        second = approval()
        second.locator("#name").fill("chosen-name.zip")
        expect(second.locator("#name")).to_have_value("chosen-name.zip")
        second.locator("#folder").fill(str(chosen_folder))
        second.get_by_text("Opsi lanjutan", exact=True).click()
        second.locator("#conflict").select_option("replace")
        expect(second.locator("#replace-warning")).to_be_visible()
        second.get_by_role("button", name="Unduh lewat RDM").click()
        expect(second.locator("#status")).to_contain_text("Setujui penghapusan")
        assert native_adds() == 1 and output.read_bytes() == PAYLOAD
        result["checks"].append("replace without separate consent leaves existing fixture intact and sends nothing")
        second.locator("#conflict").select_option("numbered")
        with second.expect_event("close"):
            second.get_by_role("button", name="Unduh lewat RDM").click()
        numbered = chosen_folder / "chosen-name (1).zip"
        wait_for(lambda: numbered.is_file() and numbered.read_bytes() == PAYLOAD, "numbered fixture copy")
        assert output.read_bytes() == PAYLOAD and native_adds() == 2
        result["checks"].append("numbered collision keeps original intact and writes a second exact file")
        if tray_hidden:
            def progress_files_visible():
                windows = Desktop(backend="uia").windows(process=engine.pid, title="Proses unduhan · RDM")
                labels = {control.window_text() for window in windows for control in window.descendants()}
                return len(windows) == 2 and {"chosen-name.zip", "chosen-name (1).zip"} <= labels

            wait_for(progress_files_visible, "one progress window per accepted item")
            assert not win32functions.IsWindowVisible(main_handle)
            result["checks"].append("two accepted items have separate progress windows with root still hidden")

        cancelled = approval()
        with cancelled.expect_event("close"):
            cancelled.get_by_role("button", name="Batalkan unduhan").click()
        assert native_adds() == 2
        result["checks"].append("cancel closes approval without starting either download")

        fallback = approval()
        with fallback.expect_event("close"):
            fallback.get_by_role("button", name="Lanjut di Chrome").click()
        wait_for(lambda: any(item['state'] == 'complete' for item in downloads_snapshot()), "browser fallback completed")
        browser_downloads = [item for item in downloads_snapshot() if item['state'] == 'complete']
        result["browser_fallback"] = browser_downloads
        assert len(browser_downloads) == 1, f"Fallback completed {len(browser_downloads)} downloads instead of one"
        assert Path(browser_downloads[0]["filename"]).read_bytes() == PAYLOAD, "Fallback file bytes differ"
        assert browser_downloads[0].get("byExtensionId") == extension_id, "Fallback not attributed to extension"
        assert native_adds() == 2, "Fallback unexpectedly reached native delivery"
        result["checks"].append("explicit browser fallback completes exact file once without recapture or native send")

        popup.locator("#global-capture").uncheck()
        expect(popup.locator("#global-status")).to_contain_text("nonaktif")
        source.wait_for_selector("html:not([data-rdlm-capture])", state="attached")
        with source.expect_download() as download_info:
            source.get_by_role("link", name="Download fixture").click()
        assert Path(download_info.value.path()).read_bytes() == PAYLOAD
        popup.reload()
        expect(popup.locator("#global-capture")).not_to_be_checked()
        assert worker.evaluate("async () => (await chrome.scripting.getRegisteredContentScripts()).length") == 0
        assert native_adds() == 2
        result["checks"].append("global off permits browser download and survives popup reload with no scripts")
        disabled_source = context.new_page()
        disabled_source.goto("https://files.example.test/reports")
        with disabled_source.expect_download() as disabled_download:
            disabled_source.locator("#generated").click()
        assert Path(disabled_download.value.path()).read_bytes() == PAYLOAD
        assert native_adds() == 2
        disabled_source.close()
        result["checks"].append("global off leaves generated download links to the browser without native delivery")

        def manual_approval(url):
            popup.locator("#url").fill(url)
            with context.expect_page() as opened:
                popup.locator("#url").press("Enter")
            page = opened.value
            expect(page.locator("#accept")).to_be_enabled()
            expect(popup.locator("#status")).to_contain_text("Persetujuan dibuka")
            return page

        before = native_adds()
        before_items = len(engine_items())
        cookie_permission_before = worker.evaluate("() => chrome.permissions.contains({permissions:['cookies']})")
        private = manual_approval("https://example.invalid/rdlm-controlled-private.zip")
        assert worker.evaluate("() => chrome.permissions.contains({permissions:['cookies']})") == cookie_permission_before
        assert native_adds() == before and len(engine_items()) == before_items
        with private.expect_event("close"):
            private.get_by_role("button", name="Batalkan unduhan").click()
        result["checks"].append("manual HTTPS Enter opens approval while global is off, without cookie consent or native delivery")

        manual = manual_approval(fixture_url)
        expect(manual.locator("#folder")).to_have_attribute("placeholder", str(default_folder))
        assert native_adds() == before and len(engine_items()) == before_items
        manual.locator("#name").fill("manual-default.zip")
        manual.locator("#folder").fill(str(run / "discarded-manual-folder"))
        manual.get_by_role("button", name="Pakai bawaan").click()
        with manual.expect_event("close"):
            manual.get_by_role("button", name="Unduh lewat RDM").click()
        wait_for(lambda: (default_folder / "manual-default.zip").is_file() and
                 (default_folder / "manual-default.zip").read_bytes() == PAYLOAD, "manual default folder output")
        assert native_adds() == before + 1 and len(engine_items()) == before_items + 1
        expect(popup.locator("#global-capture")).not_to_be_checked()
        result["checks"].append("manual approval delivers once to the isolated app default folder without enabling capture")

        before = native_adds()
        with context.expect_page() as opened:
            worker.evaluate("""async url => {
              const [tab] = await chrome.tabs.query({url:'https://drive.google.com/*'});
              if (!tab) throw Error('Fixture source tab missing');
              await approveContextLink({menuItemId:'rdlm-add', linkUrl:url, pageUrl:tab.url}, tab);
            }""", fixture_url)
        context_approval = opened.value
        expect(context_approval.locator("#accept")).to_be_enabled()
        assert native_adds() == before
        assert "Persetujuan" in worker.evaluate("() => chrome.action.getTitle({})")
        context_approval.locator("#name").fill("context-default.zip")
        with context_approval.expect_event("close"):
            context_approval.get_by_role("button", name="Unduh lewat RDM").click()
        context_output = default_folder / "context-default.zip"
        wait_for(lambda: context_output.is_file() and context_output.read_bytes() == PAYLOAD, "context handler output")
        assert native_adds() == before + 1
        result["checks"].append("real context-menu callback opens approval; only its approval click delivers the exact file")

        replace_output = default_folder / "replace-approved.zip"
        old_bytes = b"RDLM isolated QA previous file"
        replace_output.write_bytes(old_bytes)
        before = native_adds()
        replace = manual_approval(fixture_url)
        replace.locator("#name").fill(replace_output.name)
        replace.get_by_text("Opsi lanjutan", exact=True).click()
        replace.locator("#conflict").select_option("replace")
        replace.get_by_role("button", name="Unduh lewat RDM").click()
        expect(replace.locator("#status")).to_contain_text("Setujui penghapusan")
        assert replace_output.read_bytes() == old_bytes and native_adds() == before
        replace.locator("#replace-confirmed").check()
        with replace.expect_event("close"):
            replace.get_by_role("button", name="Unduh lewat RDM").click()
        wait_for(lambda: replace_output.is_file() and replace_output.read_bytes() == PAYLOAD, "explicitly approved replacement")
        assert native_adds() == before + 1
        assert json.loads((config / "settings.json").read_text(encoding="utf-8"))["downloadDir"] == str(default_folder)
        result["checks"].append("replacement deletes only the QA file after separate consent; custom approvals do not change app defaults")

        pending = manual_approval(fixture_url)
        pending.locator("#name").fill("worker-restart.zip")
        before = native_adds()
        old_generation = worker.evaluate("() => qaWorkerGeneration")
        page_cdp = context.new_cdp_session(popup)
        page_cdp.send("ServiceWorker.enable")
        page_cdp.send("ServiceWorker.stopAllWorkers")
        popup.evaluate("() => chrome.runtime.sendMessage({action:'settings:get'})")
        worker = next((item for item in context.service_workers if extension_id in item.url), None)
        if not worker:
            worker = context.wait_for_event("serviceworker", predicate=lambda item: extension_id in item.url)
        assert worker.evaluate("() => qaWorkerGeneration") != old_generation, "Worker was not restarted"
        expect(pending.locator("#accept")).to_be_enabled()
        expect(pending.locator("#name")).to_have_value("worker-restart.zip")
        assert native_adds() == before
        assert worker.evaluate("async () => (await chrome.scripting.getRegisteredContentScripts()).length") == 0
        with pending.expect_event("close"):
            pending.get_by_role("button", name="Unduh lewat RDM").dblclick()
        restarted_output = default_folder / "worker-restart.zip"
        wait_for(lambda: restarted_output.is_file() and restarted_output.read_bytes() == PAYLOAD, "approval after worker restart")
        assert native_adds() == before + 1
        popup.reload()
        expect(popup.locator("#global-capture")).not_to_be_checked()
        result["checks"].append("terminated MV3 worker restores pending approval and global-off choice; double-click after restart still sends once")

        failure = manual_approval(fixture_url)
        before = native_adds()
        before_items = len(engine_items())
        before_browser = len(downloads_snapshot())
        winreg.DeleteKey(winreg.HKEY_CURRENT_USER, registry_key)
        registered = False
        failure.get_by_role("button", name="Unduh lewat RDM").click()
        expect(failure.locator("#status")).to_contain_text("Status kiriman belum pasti")
        expect(failure.locator("#accept")).to_be_disabled()
        expect(failure.locator("#chrome")).to_be_enabled()
        assert native_adds() == before + 1 and len(engine_items()) == before_items
        failure.reload()
        expect(failure.locator("#accept")).to_be_disabled()
        assert native_adds() == before + 1
        with failure.expect_event("close"):
            failure.get_by_role("button", name="Lanjut di Chrome").click()
        wait_for(lambda: len(downloads_snapshot()) == before_browser + 1 and
                 downloads_snapshot()[-1]["state"] == "complete", "browser recovery after native failure")
        recovered = downloads_snapshot()[-1]
        assert Path(recovered["filename"]).read_bytes() == PAYLOAD
        assert native_adds() == before + 1 and len(engine_items()) == before_items
        with winreg.CreateKey(winreg.HKEY_CURRENT_USER, registry_key) as key:
            winreg.SetValueEx(key, "", 0, winreg.REG_SZ, str(manifest))
        registered = True
        result["checks"].append("real missing-native-host failure survives approval reload, blocks resend, and permits one explicit browser recovery")

        # QA-only host grants; production still requires the user's global consent.
        assert await_global_capture(worker)
        context.add_cookies([{'name': 'rdlm_qa_session', 'value': 'fixture-only',
                             'url': fixture_url.rsplit('/', 1)[0], 'httpOnly': True, 'sameSite': 'Lax'}])
        before = native_adds()
        before_browser = len(downloads_snapshot())
        attachment_source = context.new_page()
        source_url = fixture_url.rsplit('/', 1)[0] + '/attachment-page'
        with context.expect_page() as opened:
            attachment_source.goto(source_url)
            source_nonce = attachment_source.evaluate('window.sourceDocumentNonce')
        information = opened.value
        information.wait_for_url(f'chrome-extension://{extension_id}/attachment.html#**')
        expect(information.locator('#status')).to_contain_text('Pilih Unduh lewat RDM')
        deadline = time.monotonic() + 15
        while not any('/confirm.html#' in p.url and 'attachment=1' in p.url for p in context.pages):
            assert time.monotonic() < deadline, 'attachment approval page not registered'
            information.wait_for_timeout(100)
        attachment = next(p for p in context.pages if '/confirm.html#' in p.url and 'attachment=1' in p.url)
        approval_window = attachment.evaluate('() => chrome.windows.getCurrent()')
        assert approval_window['type'] == 'popup', approval_window
        if headed:
            assert approval_window['width'] == 520 and approval_window['height'] == 640, approval_window
        expect(attachment.locator('#accept')).to_be_enabled()
        expect(attachment.locator('#name')).to_have_value('')
        assert native_adds() == before and len(downloads_snapshot()) == before_browser
        assert attachment_source.url == source_url and attachment_source.evaluate('window.sourceDocumentNonce') == source_nonce
        assert information != attachment_source and information != attachment
        assert 'opaque-ticket' not in information.url and 'opaque-ticket' not in attachment.url
        attachment.locator('#folder').fill(str(run / 'attachment-output'))
        with attachment.expect_event('close'):
            attachment.locator('#accept').dblclick()
        attachment_output = run / 'attachment-output' / 'server-name.zip'
        wait_for(lambda: attachment_output.is_file() and attachment_output.read_bytes() == PAYLOAD,
                 'async attachment native output and server-derived filename')
        assert native_adds() == before + 1 and len(downloads_snapshot()) == before_browser
        wait_for(information.is_closed, 'information tab closes after native acknowledgment')
        assert attachment_source.url == source_url and attachment_source.evaluate('window.sourceDocumentNonce') == source_nonce
        source_tab = worker.evaluate('async url => (await chrome.tabs.query({})).find(tab=>tab.url===url)', source_url)
        assert source_tab['active'], 'Original source was not reactivated'
        result['checks'].append('authenticated HTTP loopback attachment: separate information and compact popup, double-click delivers exact server-named file once; information closes and original source document stays intact and active')

        def wait_browser(check, label):
            deadline = time.monotonic() + 20
            while time.monotonic() < deadline:
                if check():
                    return
                popup.wait_for_timeout(50)
            raise AssertionError('Timeout: ' + label)

        def attachment_case(label):
            origin = context.new_page()
            url = source_url + '?case=' + label
            with context.expect_page() as opened:
                origin.goto(url)
                nonce = origin.evaluate('window.sourceDocumentNonce')
            info = opened.value
            info.wait_for_url(f'chrome-extension://{extension_id}/attachment.html#**')
            expect(info.locator('#status')).to_contain_text('Pilih Unduh lewat RDM')
            token = info.url.split('#', 1)[1]
            review_url = f'chrome-extension://{extension_id}/confirm.html#token={token}&attachment=1'
            wait_browser(lambda: any(p.url == review_url for p in context.pages), 'attachment review registered')
            review = next(p for p in context.pages if p.url == review_url)
            expect(review.locator('#accept')).to_be_enabled()
            return origin, nonce, info, review, token

        def phase(token):
            return worker.evaluate('async token => (await chrome.storage.local.get(`early:${token}`))[`early:${token}`]?.phase', token)

        def intact(origin, nonce, active=False):
            assert origin.evaluate('window.sourceDocumentNonce') == nonce
            if active:
                tab = worker.evaluate('async url => (await chrome.tabs.query({})).find(tab=>tab.url===url)', origin.url)
                assert tab['active'], 'Source not reactivated'

        for label in ['cancel', 'close-popup', 'close-information']:
            before = native_adds()
            browser_before = downloads_snapshot()
            origin, nonce, info, review, token = attachment_case(label)
            if label == 'cancel':
                review.get_by_role('button', name='Batalkan unduhan').click()
            elif label == 'close-popup':
                review.close()
            else:
                info.close()
            wait_browser(lambda: info.is_closed() and review.is_closed(), label + ' closes both surfaces')
            wait_browser(lambda: phase(token) == 'closed', label + ' persists closed')
            intact(origin, nonce, active=True)
            assert native_adds() == before and downloads_snapshot() == browser_before
            result['checks'].append('attachment ' + label + ': closes both surfaces, returns to unchanged source, no native send/browser download')

        origin, nonce, info, review, token = attachment_case('expired')
        before = native_adds()
        worker.evaluate('''async token => {
          const key = `early:${token}`, entry = (await chrome.storage.local.get(key))[key];
          entry.expires = Date.now() + 100;
          await chrome.storage.local.set({[key]:entry});
          await chrome.alarms.create(key,{when:entry.expires});
        }''', token)
        wait_browser(lambda: phase(token) == 'expired', 'real expiry alarm')
        assert not info.is_closed() and not review.is_closed()
        review.reload()
        expect(review.locator('#accept')).to_be_disabled()
        expect(review.locator('#status')).to_contain_text('Persetujuan berakhir')
        intact(origin, nonce)
        assert native_adds() == before
        review.close()
        info.close()
        result['checks'].append('attachment real expiry alarm: surfaces stay visible, reload blocks send, source document unchanged')

        origin, nonce, info, review, token = attachment_case('restart')
        before = native_adds()
        review.locator('#folder').fill('relative-folder')
        review.locator('#accept').click()
        expect(review.locator('#status')).to_contain_text('path folder absolut')
        assert phase(token) == 'approval' and not info.is_closed() and native_adds() == before
        review.locator('#folder').fill(str(run / 'attachment-restart'))
        generation = worker.evaluate('() => qaWorkerGeneration')
        page_cdp.send('ServiceWorker.stopAllWorkers')
        popup.evaluate("() => chrome.runtime.sendMessage({action:'settings:get'})")
        worker = next((item for item in context.service_workers if extension_id in item.url), None)
        if not worker:
            worker = context.wait_for_event('serviceworker', predicate=lambda item: extension_id in item.url)
        assert worker.evaluate('() => qaWorkerGeneration') != generation
        info.locator('#reopen').click()
        expect(info.locator('#reopen')).to_be_enabled()
        assert len([p for p in context.pages if p.url == review.url]) == 1
        expect(review.locator('#folder')).to_have_value(str(run / 'attachment-restart'))
        review.locator('#accept').dblclick()
        wait_browser(lambda: info.is_closed() and review.is_closed(), 'attachment cleanup after restart')
        output = run / 'attachment-restart' / 'server-name.zip'
        wait_for(lambda: output.is_file() and output.read_bytes() == PAYLOAD, 'attachment restarted output')
        assert native_adds() == before + 1
        intact(origin, nonce, active=True)
        result['checks'].append('attachment invalid folder keeps approval; MV3 restart and reopen reuse one popup, preserve edits, send once and return to unchanged source')

        origin, nonce, info, review, token = attachment_case('uncertain')
        before, items_before = native_adds(), len(engine_items())
        winreg.DeleteKey(winreg.HKEY_CURRENT_USER, registry_key)
        registered = False
        review.locator('#accept').click()
        expect(review.locator('#status')).to_contain_text('Status kiriman belum pasti')
        assert phase(token) == 'uncertain' and not info.is_closed()
        review.reload()
        expect(review.locator('#accept')).to_be_disabled()
        assert not info.is_closed() and native_adds() == before + 1 and len(engine_items()) == items_before
        intact(origin, nonce)
        review.get_by_role('button', name='Batalkan unduhan').click()
        wait_browser(lambda: info.is_closed() and review.is_closed(), 'uncertain explicit cancel cleanup')
        intact(origin, nonce, active=True)
        with winreg.CreateKey(winreg.HKEY_CURRENT_USER, registry_key) as key:
            winreg.SetValueEx(key, '', 0, winreg.REG_SZ, str(manifest))
        registered = True
        result['checks'].append('attachment missing QA native host: uncertain keeps information, reload blocks resend; only explicit cancel closes surfaces and returns source')

        first_case = attachment_case('concurrent-one')
        second_case = attachment_case('concurrent-two')
        assert first_case[4] != second_case[4]
        before = native_adds()
        for index, (origin, nonce, info, review, token) in enumerate([first_case, second_case]):
            folder = run / f'attachment-concurrent-{index}'
            review.locator('#folder').fill(str(folder))
            review.locator('#accept').dblclick()
            wait_browser(lambda: info.is_closed() and review.is_closed(), 'concurrent cleanup')
            wait_for(lambda: (folder / 'server-name.zip').is_file() and (folder / 'server-name.zip').read_bytes() == PAYLOAD, 'concurrent output')
            intact(origin, nonce, active=True)
            assert phase(token) == 'accepted' and native_adds() == before + index + 1
            if index == 0:
                assert not second_case[2].is_closed() and not second_case[3].is_closed()
        assert len(downloads_snapshot()) == before_browser
        result['checks'].append('two concurrent attachments: distinct approvals, each double-click sends once, no cross-close, exact files and original source focus per acknowledgment')

        result["native_add_attempts"] = native_adds()
        result["engine_items"] = len(engine_items())
        assert not result["errors"], result["errors"]
        result["status"] = "passed"
    except Exception as error:
        result["status"] = "failed"
        result["error"] = f"{type(error).__name__}: {error}"
        result["output_files_at_failure"] = [str(path.relative_to(run)) for folder in [run / "chosen-folder", default_folder]
                                             if folder.is_dir() for path in folder.iterdir() if path.is_file()]
        try:
            result["engine_items_at_failure"] = engine_items()
        except Exception:
            pass
        try:
            result["downloads_at_failure"] = downloads_snapshot()
        except Exception:
            pass
        if context:
            try:
                result["targets"] = [{"type": item["type"], "url": item["url"]} for item in cdp.send("Target.getTargets")["targetInfos"]]
            except Exception:
                pass
        if context:
            for index, page in enumerate(context.pages):
                if not page.is_closed():
                    try:
                        page.screenshot(path=str(run / f"failure-{index}.png"))
                    except Exception:
                        pass
    finally:
        if context:
            context.close()
        if registered:
            winreg.DeleteKey(winreg.HKEY_CURRENT_USER, registry_key)
            result["qa_host_removed"] = True
        if engine:
            if engine.poll() is None:
                try:
                    subprocess.run([str(binary_dir / "rdlm.exe"), "exit"], env=env, capture_output=True, timeout=10, creationflags=subprocess.CREATE_NO_WINDOW)
                    engine.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    engine.terminate()
                    engine.wait(timeout=10)
            result["isolated_engine_stopped"] = engine.poll() is not None
        log.close()
    return result


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--browsers", nargs="+", choices=["chromium", "chrome", "edge", "brave", "opera"], default=["chromium", "chrome", "edge", "brave"])
    parser.add_argument("--bin", type=Path, default=ROOT / "target" / "debug")
    parser.add_argument("--extension", type=Path, default=ROOT / "browser-extension")
    parser.add_argument("--headed", action="store_true", help="Verify native popup dimensions without headless window emulation")
    parser.add_argument("--gui", action="store_true", help="Run desktop GUI instead of headless engine")
    parser.add_argument("--tray-hidden", action="store_true", help="Close GUI to tray before approving first download")
    args = parser.parse_args()
    if args.tray_hidden and not args.gui:
        parser.error("--tray-hidden requires --gui")
    for name in ["rdlm.exe", "rdlm-server.exe", "rdlm-native-host.exe"]:
        if not (args.bin / name).is_file():
            parser.error(f"Build missing: {args.bin / name}")
    artifact_root = Path(tempfile.mkdtemp(prefix="rdlm-approval-ui-qa-", dir=TEMP))
    server = ThreadingHTTPServer(("127.0.0.1", 0), Fixture)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    try:
        with sync_playwright() as playwright:
            results = [run_browser(playwright, browser, args.bin.resolve(), artifact_root,
                                   f"http://127.0.0.1:{server.server_port}/fixture.zip", args.extension.resolve(), args.headed, args.gui, args.tray_hidden) for browser in args.browsers]
    finally:
        server.shutdown()
        server.server_close()
    report = {"artifacts": str(artifact_root), "binary_dir": str(args.bin.resolve()),
              "extension_source": str(args.extension.resolve()), "fixture_bytes": len(PAYLOAD), "results": results,
              "limitations": ["Unpacked QA load, not store installation", "Controlled Drive/Meridian/generic fixtures, not real user accounts", "Synthetic panel/files host permissions pre-granted only in copied QA manifest; no global permission prompt bypass", "Native host name redirected by per-run worker bootstrap, including after worker restart", "Context-menu callback is real; browser-shell menu click is not exercised headless", "Native folder dialog, OS Save As and closed-app wake are not exercised in this run"]}
    report_path = artifact_root / "report.json"
    report_path.write_text(json.dumps(report, indent=2, ensure_ascii=False), encoding="utf-8")
    # Windows redirected stdout may use cp1252; the saved report remains UTF-8.
    print(json.dumps(report, indent=2, ensure_ascii=True))
    raise SystemExit(1 if any(item["status"] == "failed" for item in results) else 0)


if __name__ == "__main__":
    main()
