"""Local browser regression for early capture; no native host or user profile.

Runtime messaging is stubbed. This verifies DOM/navigation interception, not
extension registration, native delivery or Chrome's OS Save As dialog.
"""

import json
from pathlib import Path

from playwright.sync_api import sync_playwright


ROOT = Path(__file__).resolve().parents[1]
ORIGIN = "https://panel.example.test"


def main():
    with sync_playwright() as playwright:
        browser = playwright.chromium.launch(headless=True)
        try:
            context = browser.new_context(accept_downloads=True)
            requests, downloads, errors = [], [], []

            def fixture(route):
                path = route.request.url
                if "/download?" in path or "/export?" in path:
                    requests.append(path)
                    route.fulfill(content_type="application/zip", headers={
                        "Content-Disposition": 'attachment; filename="fixture.zip"'
                    }, body=b"PK\x03\x04fixture")
                else:
                    route.fulfill(content_type="text/html", body="""<!doctype html>
<html lang="en"><title>Local early-capture fixture</title>
<button id="open">Open session download</button>
<button id="frame">Hidden session download</button>
<button id="generated">Generated download link</button>
<script>
document.querySelector('#open').onclick = () => window.open('/cpsess123456/download?file=fixture.zip');
document.querySelector('#frame').onclick = () => {
  const frame = document.createElement('iframe');
  frame.name = 'download_box_fixture'; frame.style.display = 'none';
  document.body.appendChild(frame); frame.src = '/cpsess123456/download?file=fixture.zip';
};
document.querySelector('#generated').onclick = () => {
  const link = document.createElement('a'); link.href = '/export?id=fixture';
  link.download = 'fixture.zip'; document.body.appendChild(link); link.click(); link.remove();
};
</script></html>""")

            context.route(f"{ORIGIN}/**", fixture)
            bootstrap = """globalThis.qaApprovals = [];
globalThis.chrome = {storage:{onChanged:{addListener(){}}},runtime:{async sendMessage(message){
  if(message.action === 'settings:allowed') return {ok:true,enabled:true};
  qaApprovals.push(message); return {ok:true};
}}};
"""
            context.add_init_script(bootstrap + (ROOT / "browser-extension/direct-links.js").read_text(encoding="utf-8")
                                    + (ROOT / "browser-extension/cpanel-download.js").read_text(encoding="utf-8"))
            for selector in ["#open", "#frame", "#generated"]:
                page = context.new_page()
                page.on("download", lambda item: downloads.append(item.suggested_filename))
                page.on("pageerror", lambda error: errors.append(str(error)))
                page.goto(f"{ORIGIN}/cpsess123456/frontend/meridian/index.html#/files")
                page.wait_for_selector("html[data-rdlm-capture]", state="attached")
                page.click(selector)
                try:
                    page.wait_for_function("qaApprovals.length === 1", timeout=3000)
                except Exception as error:
                    raise AssertionError({"case": selector, "approvals": page.evaluate("qaApprovals"),
                                          "requests": requests, "downloads": downloads, "errors": errors}) from error
                page.wait_for_timeout(200)
                assert not requests, requests
                assert not downloads, downloads
                assert not errors, errors
                print(json.dumps({"case": selector, "approvals": 1, "download_requests": 0,
                                  "browser_downloads": 0, "page_errors": 0}))
                page.close()
            context.close()
        finally:
            browser.close()


if __name__ == "__main__":
    main()
