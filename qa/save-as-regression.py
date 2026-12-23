"""Detect real Chrome Save As, with positive control and isolated capture modes.

No production profile, registry, native host, clipboard, or user download is used.
The fixture tests Downloads API interception, independently of early/DNR hooks.
"""

import argparse
import importlib.util
import json
import os
from pathlib import Path
import shutil
import sys
import tempfile
import threading
import time

from playwright.sync_api import sync_playwright
from pywinauto import Desktop

from desktop_guard import DesktopGuard, descends_from


ROOT = Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location("capture_fixture", ROOT / "qa/browser-capture-e2e.py")
shared = importlib.util.module_from_spec(spec)
spec.loader.exec_module(shared)


def run_mode(playwright, root, url, mode):
    run = root / mode
    extension = run / "extension"
    extension.mkdir(parents=True)
    shutil.copy2(ROOT / "browser-extension/capture.js", extension / "capture.js")
    (extension / "manifest.json").write_text(json.dumps({
        "manifest_version": 3, "name": "RDLM isolated Save As regression", "version": "1.0",
        "permissions": ["downloads", "alarms", "storage"],
        "background": {"service_worker": "worker.js"}
    }), encoding="utf-8")
    (extension / "confirm.html").write_text('<!doctype html><html lang="id"><title>RDLM fixture approval</title><h1>Persetujuan fixture</h1></html>', encoding="utf-8")
    (extension / "worker.js").write_text("""
globalThis.events = [];
const captureAllowed = async () => CAPTURE_ALLOWED;
const add = async () => { throw Error('Native delivery forbidden in this fixture'); };
chrome.downloads.onCreated.addListener(item => events.push({event:'created',id:item.id,time:Date.now()}));
chrome.downloads.onChanged.addListener(delta => events.push({event:'changed',delta,time:Date.now()}));
chrome.runtime.onMessage.addListener(() => {});
""".replace("CAPTURE_ALLOWED", "false" if mode == "excluded" else "true") + ("""
const pause = chrome.downloads.pause.bind(chrome.downloads);
chrome.downloads.pause = async id => {
  events.push({event:'intercept',mode:%s,time:Date.now()});
  return %s;
};
importScripts('capture.js');
""" % (json.dumps(mode), "chrome.downloads.cancel(id)" if mode == "cancel" else "pause(id)") if mode in ["pause", "cancel"] else
        "importScripts('capture.js');" if mode in ["production", "excluded"] else
        "chrome.downloads.onCreated.addListener(item => { chrome.downloads.cancel(item.id); });" if mode == "immediate" else
        "chrome.downloads.onDeterminingFilename.addListener((item, suggest) => { chrome.downloads.cancel(item.id).finally(() => suggest()); return true; });" if mode == "filename" else ""), encoding="utf-8")
    profile = run / "profile"
    (profile / "Default").mkdir(parents=True)
    (profile / "Default/Preferences").write_text(json.dumps({"download": {
        "prompt_for_download": True, "default_directory": str(run / "downloads")
    }}), encoding="utf-8")
    context = playwright.chromium.launch_persistent_context(str(profile), headless=False,
        executable_path=shared.browser_executable("chrome"), accept_downloads=False,
        ignore_default_args=["--disable-extensions"], args=["--enable-unsafe-extension-debugging",
            "--no-first-run", "--no-default-browser-check", "--lang=en-US"])
    result = {"mode": mode, "saveAs": False, "approval": False}
    try:
        cdp = context.browser.new_browser_cdp_session()
        # Restore Chrome's real picker; Playwright's allow/deny behavior hides it.
        cdp.send("Browser.setDownloadBehavior", {"behavior": "default"})
        pid = next(item["id"] for item in cdp.send("SystemInfo.getProcessInfo")["processInfo"] if item["type"] == "browser")
        extension_id = cdp.send("Extensions.loadUnpacked", {"path": str(extension)})["id"]
        page = context.pages[0]
        page.goto(f"chrome-extension://{extension_id}/confirm.html")
        page.evaluate("chrome.runtime.sendMessage({wake:true})")
        worker = next((item for item in context.service_workers if extension_id in item.url), None)
        if not worker:
            worker = context.wait_for_event("serviceworker")
        page.goto(url + "/source", wait_until="domcontentloaded")
        page.locator("a").click(no_wait_after=True)
        deadline = time.monotonic() + 5
        dialogs = []
        while time.monotonic() < deadline:
            parents = DesktopGuard.parents()
            dialogs = [window for window in Desktop(backend="win32").windows(class_name="#32770", visible_only=True)
                if descends_from(window.process_id(), parents, {pid})]
            if dialogs:
                result["saveAs"] = True
                result["dialogTitles"] = [window.window_text() for window in dialogs]
                dialogs[0].capture_as_image().save(run / "save-as.png")
                break
            page.wait_for_timeout(50)
        result["approval"] = any("confirm.html?id=" in item.url for item in context.pages)
        result["events"] = worker.evaluate("events")
        result["downloads"] = worker.evaluate("chrome.downloads.search({})")
        result["chromeVersion"] = context.browser.version
        for dialog in dialogs:
            dialog.close()
    finally:
        context.close()
    return result


class Fixture(shared.Fixture):
    def do_GET(self):
        if self.path != "/source":
            return super().do_GET()
        body = b'<!doctype html><html lang="en"><title>RDLM isolated source</title><a href="/fixture.zip">Download local fixture</a></html>'
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--modes", nargs="+", choices=["off", "production", "excluded", "pause", "cancel", "immediate", "filename"], default=["off", "production", "excluded", "pause", "cancel", "immediate", "filename"])
    args = parser.parse_args()
    DesktopGuard.interactive()
    root = Path(tempfile.mkdtemp(prefix="rdlm-save-as-", dir=shared.TEMP))
    server = shared.ThreadingHTTPServer(("127.0.0.1", 0), Fixture)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    report = {"artifacts": str(root), "results": []}
    try:
        with sync_playwright() as playwright:
            for mode in args.modes:
                report["results"].append(run_mode(playwright, root, f"http://127.0.0.1:{server.server_port}", mode))
        report["positiveControl"] = any(item["mode"] == "off" and item["saveAs"] for item in report["results"])
        production = next((item for item in report["results"] if item["mode"] == "production"), None)
        excluded = next((item for item in report["results"] if item["mode"] == "excluded"), None)
        report["status"] = "failed" if not report["positiveControl"] or (production and (production["saveAs"] or not production["approval"])) or (excluded and (not excluded["saveAs"] or excluded["approval"])) else "passed" if production else "mechanism-comparison"
    finally:
        server.shutdown()
        server.server_close()
        (root / "report.json").write_text(json.dumps(report, indent=2), encoding="utf-8")
        print(json.dumps(report, indent=2))
    if report["status"] == "failed":
        sys.exit(1)


if __name__ == "__main__":
    main()
