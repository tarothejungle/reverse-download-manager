"""Isolated 204/navigation probe. No native messaging or real browser profiles."""
import importlib.util
import json
from pathlib import Path
import tempfile
import threading
from http.server import ThreadingHTTPServer

from playwright.sync_api import sync_playwright

spec = importlib.util.spec_from_file_location('fixture', Path(__file__).with_name('browser-attachment-capture.py'))
fixture = importlib.util.module_from_spec(spec)
spec.loader.exec_module(fixture)

WORKER = r'''
self.addEventListener('fetch', event => {
  const url = new URL(event.request.url);
  if (url.origin !== new URL(chrome.runtime.getURL('/')).origin || url.pathname !== '/bridge.html') return;
  event.waitUntil(chrome.storage.session.set({['fetch:'+event.resultingClientId]:{url:event.request.url,mode:event.request.mode}}));
  event.respondWith(Promise.resolve(new Response(null, {status:204,headers:{'Content-Type':'text/html; charset=utf-8'}})));
});
chrome.webRequest.onBeforeRedirect.addListener(async d => {
  if (d.redirectUrl !== chrome.runtime.getURL('bridge.html')+'#'+d.url) return;
  const source = await chrome.tabs.get(d.tabId);
  const key = 'redirect:'+d.requestId;
  await chrome.storage.session.set({[key]:{tabId:d.tabId,url:d.url,source:source.url,opener:source.openerTabId,headers:d.responseHeaders}});
  await chrome.tabs.create({url:chrome.runtime.getURL('info.html')+'#'+d.requestId,active:false});
}, {urls:['http://127.0.0.1/*'],types:['main_frame']}, ['responseHeaders']);
'''


def probe(pw, browser, root, origin):
    binary = fixture.executable(browser)
    if not binary:
        return {'browser': browser, 'status': 'unavailable'}
    extension = root / browser / 'extension'
    extension.mkdir(parents=True)
    manifest = {'manifest_version': 3, 'name': 'RDLM source QA', 'version': '1.0',
                'permissions': ['storage', 'tabs', 'webRequest', 'declarativeNetRequestWithHostAccess'],
                'host_permissions': ['http://127.0.0.1/*'],
                'background': {'service_worker': 'worker.js'},
                'web_accessible_resources': [{'resources': ['bridge.html'], 'matches': ['http://127.0.0.1/*']}]}
    (extension / 'manifest.json').write_text(json.dumps(manifest), encoding='utf-8')
    (extension / 'bridge.html').write_text('<title>Probe bridge</title>', encoding='utf-8')
    (extension / 'info.html').write_text('<title>Probe information</title>', encoding='utf-8')
    (extension / 'worker.js').write_text(WORKER, encoding='utf-8')
    options = {'executable_path': binary, 'headless': True, 'accept_downloads': True,
               'args': ['--enable-unsafe-extension-debugging', '--no-first-run', '--no-default-browser-check']}
    if browser == 'edge':
        options['args'] += [f'--disable-extensions-except={extension}', f'--load-extension={extension}']
    else:
        options['ignore_default_args'] = ['--disable-extensions']
    context = pw.chromium.launch_persistent_context(str(root / browser / 'profile'), **options)
    result = {'browser': browser, 'version': context.browser.version, 'checks': []}
    try:
        context.set_default_timeout(10000)
        cdp = context.browser.new_browser_cdp_session()
        if browser == 'edge':
            worker = context.service_workers[0] if context.service_workers else context.wait_for_event('serviceworker')
            eid = worker.url.split('/')[2]
        else:
            eid = cdp.send('Extensions.loadUnpacked', {'path': str(extension)})['id']
        inspector = context.new_page()
        inspector.goto(f'chrome-extension://{eid}/manifest.json')
        worker = context.service_workers[0] if context.service_workers else context.wait_for_event('serviceworker')
        worker.evaluate(r'''async () => chrome.declarativeNetRequest.updateDynamicRules({addRules:[{
          id:1,priority:1,action:{type:'redirect',redirect:{regexSubstitution:chrome.runtime.getURL('bridge.html')+'#\\0'}},
          condition:{regexFilter:'^http://127[.]0[.]0[.]1:[0-9]+/.*',resourceTypes:['main_frame'],requestMethods:['get'],
          responseHeaders:[{header:'content-disposition',values:['attachment','attachment;*']}]}
        }]})''')
        downloads = []
        context.on('page', lambda page: page.on('download', lambda d: downloads.append(d)))
        total = 0
        for scenario in ['warm', 'cold', 'countdown-cold', 'newtab-cold', 'noopener-cold', 'concurrent-cold']:
            pages = [context.new_page() for _ in range(2 if scenario == 'concurrent-cold' else 1)]
            sources = []
            for index, page in enumerate(pages):
                page.goto(f'{origin}/?case={scenario}&index={index}')
                nonce = page.evaluate('window.probeNonce=crypto.randomUUID()')
                tab_id = inspector.evaluate('async url => (await chrome.tabs.query({})).find(t=>t.url===url).id', page.url)
                sources.append((page.url, nonce, tab_id))
            if scenario != 'warm':
                inspector_cdp = context.new_cdp_session(inspector)
                inspector_cdp.send('ServiceWorker.enable')
                inspector_cdp.send('ServiceWorker.stopAllWorkers')
                inspector_cdp.detach()
            for page in pages:
                session = context.new_cdp_session(page)
                expression = "document.querySelector('#auto').click()" if scenario == 'countdown-cold' else (
                    "window.open('/redeem','_blank','noopener')" if scenario == 'noopener-cold' else
                    "window.open('/redeem','_blank')" if scenario == 'newtab-cold' else "location.href='/redeem'")
                session.send('Runtime.evaluate', {'expression': expression, 'userGesture': scenario != 'countdown-cold'})
                session.detach()
            total += len(pages)
            for _ in range(100):
                state = inspector.evaluate('() => chrome.storage.session.get(null)')
                tabs = inspector.evaluate('() => chrome.tabs.query({})')
                if (len([k for k in state if k.startswith('redirect:')]) == total
                        and len([k for k in state if k.startswith('fetch:')]) == total
                        and len([t for t in tabs if '/info.html#' in t.get('url', '')]) == total):
                    break
                inspector.wait_for_timeout(50)
            else:
                raise AssertionError({'scenario':scenario,'expected':total,'state':state,'tabs':tabs})
            records = {k:v for k,v in state.items() if k.startswith('redirect:')}
            for index, page in enumerate(pages):
                same = page.url == sources[index][0] and page.evaluate('window.probeNonce') == sources[index][1]
                matched = [r for r in records.values() if r.get('opener' if scenario in ['newtab-cold','noopener-cold'] else 'tabId') == sources[index][2]]
                mapped = len(matched) == 1
                intact = all(r['url'] == origin+'/opaque?ticket=local%26only&part=2' for r in records.values())
                check = {'scenario': scenario, 'sourceIntact': same, 'correctMapping': mapped,
                         'urlIntact': intact, 'browserDownloads': len(downloads),
                         'downloads': [{'url':d.url,'filename':d.suggested_filename,'failure':d.failure()} for d in downloads],
                         'mapping': matched,
                         'fetchCount': len([k for k in state if k.startswith('fetch:')])}
                result['checks'].append(check)
                page.close()
        result['status'] = 'passed' if all(c['sourceIntact'] and c['correctMapping'] and c['urlIntact'] and not c['browserDownloads'] for c in result['checks']) else 'failed'
    except Exception as error:
        result['status'] = 'failed'
        result['error'] = str(error)
    finally:
        context.close()
    return result


def main():
    root = Path(tempfile.mkdtemp(prefix='rdlm-source-probe-', dir=fixture.TEMP))
    server = ThreadingHTTPServer(('127.0.0.1', 0), fixture.Fixture)
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    try:
        with sync_playwright() as pw:
            results = [probe(pw, browser, root, f'http://127.0.0.1:{server.server_port}')
                       for browser in ['chrome', 'edge', 'brave', 'opera']]
    finally:
        server.shutdown()
        server.server_close()
        thread.join(timeout=5)
    (root/'report.json').write_text(json.dumps(results, indent=2), encoding='utf-8')
    print(json.dumps({'artifacts':str(root),'results':[
        {**r, 'checks':[{k:v for k,v in c.items() if k != 'mapping'} for c in r.get('checks',[])]}
        for r in results]}, indent=2))
    assert all(r['status'] in ['passed', 'unavailable'] for r in results)


if __name__ == '__main__':
    main()
