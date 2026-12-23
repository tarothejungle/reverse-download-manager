"""Compare existing capture with a response-header redirect in isolated browser copies.

This is a mechanism probe, not a production extension build. No native host is
registered or invoked. The four-byte payload is served only on loopback.
"""

import argparse
import json
import os
from pathlib import Path
import shutil
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

from playwright.sync_api import sync_playwright


ROOT = Path(__file__).resolve().parents[1]
TEMP = Path(os.environ['LOCALAPPDATA']) / 'Temp/opencode'
PAYLOAD = b'RDLM'


class Fixture(BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path.startswith('/redeem'):
            self.send_response(302)
            self.send_header('Location', '/opaque?ticket=local%26only&part=2')
            self.end_headers()
            return
        if self.path.startswith('/opaque'):
            self.send_response(200)
            self.send_header('Content-Type', 'application/octet-stream')
            self.send_header('Content-Disposition', 'attachment; filename="fixture.bin"')
            self.send_header('Content-Length', str(len(PAYLOAD)))
            self.end_headers()
            try:
                self.wfile.write(PAYLOAD)
            except (BrokenPipeError, ConnectionResetError, ConnectionAbortedError):
                pass
            return
        body = b'''<!doctype html><html lang="en"><title>Local attachment fixture</title>
<button id="manual">Async same-tab</button><button id="newtab">Async new-tab</button>
<button id="auto">Countdown</button><a href="/ordinary">Ordinary page</a>
<script>
async function resolveDownloadUrl() {
  await new Promise(resolve => setTimeout(resolve, 25));
  return '/redeem';
}
document.querySelector('#manual').onclick = async () => { location.href = await resolveDownloadUrl(); };
document.querySelector('#newtab').onclick = async () => { window.open(await resolveDownloadUrl(), '_blank', 'noopener'); };
document.querySelector('#auto').onclick = () => {
  setTimeout(async () => { location.href = await resolveDownloadUrl(); }, 100);
};
</script></html>'''
        self.send_response(200)
        self.send_header('Content-Type', 'text/html; charset=utf-8')
        self.send_header('Content-Length', str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *_args):
        pass


def executable(name):
    suffix = {
        'chrome': 'Google/Chrome/Application/chrome.exe',
        'edge': 'Microsoft/Edge/Application/msedge.exe',
        'brave': 'BraveSoftware/Brave-Browser/Application/brave.exe',
        'opera': 'Programs/Opera/opera.exe',
    }[name]
    for key in ['LOCALAPPDATA', 'ProgramFiles', 'ProgramFiles(x86)']:
        if os.environ.get(key):
            path = Path(os.environ[key]) / suffix
            if path.is_file():
                return str(path)
    return None


def probe(playwright, browser, mode, root, origin):
    binary = executable(browser)
    if not binary:
        return {'browser': browser, 'mode': mode, 'status': 'unavailable'}
    run = root / f'{browser}-{mode}'
    extension = run / 'extension'
    shutil.copytree(ROOT / 'browser-extension', extension,
                    ignore=shutil.ignore_patterns('*.test.cjs', 'README.md'))
    manifest = json.loads((extension / 'manifest.json').read_text(encoding='utf-8'))
    manifest['host_permissions'].append('http://127.0.0.1/*')
    if mode == 'production':
        manifest['host_permissions'] += ['http://*/*', 'https://*/*']
    manifest['background']['service_worker'] = 'qa-background.js'
    if mode == 'candidate':
        manifest['permissions'].append('declarativeNetRequestWithHostAccess')
        manifest['web_accessible_resources'].append({
            'resources': ['qa-intercept.html', 'qa-intercept.js'],
            'matches': ['http://127.0.0.1/*'],
        })
        (extension / 'qa-intercept.html').write_text(
            '<!doctype html><html lang="en"><title>QA intercepted</title>'
            '<script src="qa-intercept.js"></script></html>', encoding='utf-8')
        (extension / 'qa-intercept.js').write_text(
            "document.documentElement.dataset.originalUrl = location.hash.slice(1);", encoding='utf-8')
    (extension / 'manifest.json').write_text(json.dumps(manifest), encoding='utf-8')
    (extension / 'qa-background.js').write_text('''
chrome.runtime.sendNativeMessage = async () => { throw Error('Native messaging forbidden in probe'); };
importScripts('background.js');
''', encoding='utf-8')
    options = {
        'executable_path': binary, 'headless': True, 'accept_downloads': True,
        'args': ['--enable-unsafe-extension-debugging', '--no-first-run', '--no-default-browser-check'],
    }
    if browser == 'edge':
        options['args'] += [f'--disable-extensions-except={extension}', f'--load-extension={extension}']
    else:
        options['ignore_default_args'] = ['--disable-extensions']
    options['timeout'] = 20000
    result = {'browser': browser, 'mode': mode, 'checks': [], 'errors': []}
    print(f'{browser}/{mode}: launching isolated browser', flush=True)
    context = playwright.chromium.launch_persistent_context(str(run / 'profile'), **options)
    try:
        context.set_default_timeout(10000)
        context.on('weberror', lambda error: result['errors'].append(str(error.error)))
        cdp = context.browser.new_browser_cdp_session()
        print(f'{browser}/{mode}: loading QA extension', flush=True)
        if browser == 'edge':
            worker = context.service_workers[0] if context.service_workers else context.wait_for_event('serviceworker')
            extension_id = worker.url.split('/')[2]
        else:
            extension_id = cdp.send('Extensions.loadUnpacked', {'path': str(extension)})['id']
        page = context.new_page()
        page.goto(f'chrome-extension://{extension_id}/manifest.json')
        page.evaluate("() => chrome.runtime.sendMessage({action:'settings:get'})")
        page.close()
        worker = context.service_workers[0] if context.service_workers else context.wait_for_event('serviceworker')
        extension_id = worker.url.split('/')[2]
        result['version'] = context.browser.version
        await_setup = '''async origin => {
          await chrome.storage.local.set({autoCapture:true, captureSettingsVersion:1,
            captureScope:'global', captureExcludedSites:[], captureSitePatterns:[]});
          await refreshCaptureScripts();
          return await chrome.scripting.getRegisteredContentScripts();
        }'''
        worker.evaluate(await_setup, origin)
        if mode == 'candidate':
            worker.evaluate('''async () => {
              await chrome.declarativeNetRequest.updateDynamicRules({removeRuleIds:[900001], addRules:[{
                id:900001, priority:1,
                action:{type:'redirect',redirect:{regexSubstitution:chrome.runtime.getURL('qa-intercept.html')+'#\\\\0'}},
                condition:{regexFilter:'^http://127[.]0[.]0[.]1:[0-9]+/.*', resourceTypes:['main_frame'],
                  requestMethods:['get'],responseHeaders:[{header:'content-disposition',values:['attachment','attachment;*']}]}
              }]});
            }''')
        destination = 'confirm.html' if mode == 'production' else 'qa-intercept.html'
        for trigger in ['manual', 'auto', 'newtab']:
            page = context.new_page()
            page.goto(origin)
            page.wait_for_function("document.documentElement.hasAttribute('data-rdlm-capture')")
            downloads = []
            observed = []

            def attach(target):
                observed.append(target)
                target.on('download', lambda download: downloads.append(download))

            attach(page)
            context.on('page', attach)
            try:
                if trigger == 'auto':
                    page.wait_for_function('!navigator.userActivation.isActive')
                    session = context.new_cdp_session(page)
                    activation = session.send('Runtime.evaluate', {
                        'expression': 'navigator.userActivation.isActive', 'userGesture': False,
                    })
                    assert activation['result']['value'] is False, 'Countdown must have no user activation'
                    session.send('Runtime.evaluate', {
                        'expression': "document.querySelector('#auto').click()", 'userGesture': False,
                    })
                    session.detach()
                else:
                    page.click('#' + trigger)
                # Event-driven completion: existing source creates a Chrome download;
                # candidate commits the extension redirect instead.
                if mode == 'baseline':
                    worker.evaluate('''async () => {
                      for (let i=0;i<200;i++) {
                        if ((await chrome.downloads.search({})).length) return;
                        await new Promise(resolve=>setTimeout(resolve,25));
                      }
                      throw Error('No baseline browser download');
                    }''')
                else:
                    target = next((p for p in observed if f'/{destination}' in p.url), None)
                    if target is None and mode == 'production':
                        target = next((p for p in observed if '/confirm.html' in p.url), None)
                        if target is None:
                            target = context.wait_for_event('page', predicate=lambda p: '/confirm.html' in p.url)
                    elif target is None and trigger == 'newtab':
                        target = next((p for p in observed if p != page), None)
                        if target is None:
                            target = context.wait_for_event('page')
                    target = target or page
                    target.wait_for_url(f'chrome-extension://{extension_id}/{destination}#**')
                    if mode == 'production':
                        target.wait_for_function("document.querySelector('#accept').disabled === false")
                        target.wait_for_function("document.querySelector('#url').textContent.startsWith('http')")
                        assert target.locator('#url').text_content() == origin + '/opaque?ticket=local%26only&part=2', 'Original URL changed'
                        assert target.locator('#name').input_value() == '', 'Opaque URL became filename: ' + target.locator('#name').input_value()
                        assert 'Chrome belum memulai' in target.locator('.lead').inner_text(), 'Unexpected approval state'
                    else:
                        target.wait_for_function("document.documentElement.dataset.originalUrl !== undefined")
                        assert target.evaluate('document.documentElement.dataset.originalUrl') == origin + '/opaque?ticket=local%26only&part=2'
                items = worker.evaluate('async () => await chrome.downloads.search({})')
                count = len(items)
                assert count > 0 if mode == 'baseline' else count == 0, f'Unexpected browser downloads: {count}'
                result['checks'].append({'trigger': trigger, 'browserDownloads': count,
                    'earlyCapture': mode != 'baseline', 'originalUrlPreserved': mode != 'baseline'})
                if mode == 'production' and trigger == 'manual':
                    target.click('#chrome')
                    fallback = worker.evaluate('''async () => {
                      for (let i=0;i<200;i++) {
                        const items = await chrome.downloads.search({});
                        if (items.some(item=>item.state==='interrupted')) throw Error('Fallback interrupted');
                        if (items.length===1 && items[0].state==='complete') return items[0].byExtensionId;
                        await new Promise(resolve=>setTimeout(resolve,25));
                      }
                      throw Error('Fallback did not complete exactly once');
                    }''')
                    assert fallback == extension_id
                    result['checks'].append({'approvalChromeButton': 'complete once', 'recaptureLoop': False})
                worker.evaluate('''async () => {
                  for (const item of await chrome.downloads.search({})) {
                    try {await chrome.downloads.cancel(item.id);} catch {}
                  }
                  await chrome.downloads.erase({});
                }''')
            finally:
                context.remove_listener('page', attach)
                for target in observed:
                    if not target.is_closed():
                        target.close()
                for target in list(context.pages):
                    if '/confirm.html' in target.url:
                        target.close()
        page = context.new_page()
        page.goto(origin + '/ordinary')
        assert page.title() == 'Local attachment fixture'
        result['checks'].append({'ordinaryNavigation': 'pass'})
        if mode == 'production':
            for label, values in [
                ('globalOff', {'autoCapture': False}),
                ('excludedSource', {'autoCapture': True, 'captureExcludedSites': ['http://127.0.0.1/*']}),
            ]:
                await_state = worker.evaluate('''async values => {
                  await chrome.storage.local.set(values);
                  await refreshCaptureScripts();
                  return await chrome.declarativeNetRequest.getDynamicRules();
                }''', values)
                if label == 'globalOff':
                    assert not await_state, 'Disabled capture left a persisted redirect rule'
                page = context.new_page()
                page.goto(origin)
                with page.expect_download() as download:
                    page.click('#manual')
                assert download.value.failure() is None
                result['checks'].append({label: 'browser download allowed'})
                page.close()
        if mode == 'candidate':
            # Extension-owned fallback must not be redirected back into approval.
            fallback = worker.evaluate('''async url => {
              const id = await chrome.downloads.download({url});
              for (let i=0;i<200;i++) {
                const [item] = await chrome.downloads.search({id});
                if (item?.state === 'complete') return {state:item.state, owner:item.byExtensionId};
                if (item?.state === 'interrupted') throw Error(item.error);
                await new Promise(resolve=>setTimeout(resolve,25));
              }
              throw Error('Fallback download did not complete');
            }''', origin + '/opaque?ticket=local%26only&part=2')
            assert fallback == {'state': 'complete', 'owner': extension_id}, fallback
            result['checks'].append({'explicitChromeFallback': 'complete', 'recaptureLoop': False})

            # Verify browser semantics before designing settings integration.
            rule = worker.evaluate('async () => (await chrome.declarativeNetRequest.getDynamicRules())[0]')
            worker.evaluate('''async () => {
              await chrome.declarativeNetRequest.updateDynamicRules({removeRuleIds:[900001]});
              await chrome.storage.local.set({autoCapture:false});
            }''')
            page = context.new_page()
            page.goto(origin)
            with page.expect_download() as download:
                page.click('#manual')
            assert download.value.failure() is None
            result['checks'].append({'removedRuleGlobalOff': 'browser download allowed'})
            page.close()

            rule['condition']['excludedInitiatorDomains'] = ['127.0.0.1']
            worker.evaluate('''async rule => {
              await chrome.declarativeNetRequest.updateDynamicRules({addRules:[rule]});
            }''', rule)
            page = context.new_page()
            page.goto(origin)
            with page.expect_download() as download:
                page.click('#manual')
            assert download.value.failure() is None
            result['checks'].append({'excludedSourceDomain': 'browser download allowed'})
            page.close()
        result['status'] = 'pass'
    except Exception as error:
        result['status'] = 'failed'
        result['error'] = str(error)
    finally:
        print(f'{browser}/{mode}: closing isolated browser ({result.get("status")})', flush=True)
        context.close()
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--browsers', nargs='+', default=['chrome', 'edge', 'brave', 'opera'])
    parser.add_argument('--modes', nargs='+', choices=['baseline', 'candidate', 'production'], default=['baseline', 'candidate'])
    args = parser.parse_args()
    root = Path(tempfile.mkdtemp(prefix='rdlm-attachment-probe-', dir=TEMP))
    server = ThreadingHTTPServer(('127.0.0.1', 0), Fixture)
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    results = []
    try:
        with sync_playwright() as playwright:
            for browser in args.browsers:
                for mode in args.modes:
                    result = probe(playwright, browser, mode, root, f'http://127.0.0.1:{server.server_port}')
                    results.append(result)
                    print(json.dumps(result), flush=True)
    finally:
        server.shutdown()
        server.server_close()
        thread.join(timeout=5)
        (root / 'report.json').write_text(json.dumps(results, indent=2), encoding='utf-8')
        print(f'Artifacts: {root}', flush=True)
    return 1 if any(result['status'] == 'failed' for result in results) else 0


if __name__ == '__main__':
    raise SystemExit(main())
