"""Record a manually reproduced download in an isolated Chrome profile, then cancel it."""

import argparse
import json
import os
from pathlib import Path
import tempfile
import time
from urllib.parse import urlsplit

from playwright.sync_api import sync_playwright


def public_url(value):
    try:
        url = urlsplit(value)
        # Signed paths and query strings stay out of the console and summary.
        return f'{url.scheme}://{url.hostname}/[path omitted]'
    except ValueError:
        return '[invalid URL]'


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--url', required=True)
    parser.add_argument('--timeout', type=int, default=600)
    args = parser.parse_args()
    temp = Path(os.environ['LOCALAPPDATA']) / 'Temp/opencode'
    root = Path(tempfile.mkdtemp(prefix='rdlm-download-diagnosis-', dir=temp))
    report = {'status': 'waiting', 'artifacts': str(root), 'extensionLoaded': False,
              'isolatedProfile': True, 'requests': [], 'download': None}
    with sync_playwright() as playwright:
        context = playwright.chromium.launch_persistent_context(
            str(root / 'profile'), channel='chrome', headless=False,
            accept_downloads=False, viewport=None,
        )
        attached = set()

        def attach(page):
            if page in attached:
                return
            attached.add(page)
            cdp = context.new_cdp_session(page)
            cdp.send('Network.enable')

            def request(event):
                if event.get('type') != 'Document':
                    return
                initiator = event.get('initiator', {})
                frames = initiator.get('stack', {}).get('callFrames', [])
                report['requests'].append({
                    'url': public_url(event['request']['url']),
                    'method': event['request']['method'],
                    'initiator': initiator.get('type'),
                    'stack': [{'function': f.get('functionName'), 'line': f.get('lineNumber'),
                               'source': public_url(f.get('url', ''))} for f in frames[:12]],
                })
                report['requests'] = report['requests'][-100:]

            def downloaded(download):
                download.cancel()
                report['download'] = {'url': public_url(download.url),
                                      'filename': download.suggested_filename,
                                      'cancelled': True}
                report['status'] = 'captured'

            cdp.on('Network.requestWillBeSent', request)
            page.on('download', downloaded)

            def capture_source():
                try:
                    # Private local evidence can contain signed links. Never print its contents.
                    html = page.content()
                    (root / f'page-{len(attached)}.html').write_text(html, encoding='utf-8')
                except Exception:
                    pass

            page.on('domcontentloaded', capture_source)

        context.on('page', attach)
        for page in context.pages:
            attach(page)
        page = context.pages[0] if context.pages else context.new_page()
        print(f'Isolated Chrome ready. Complete normal site verification, then reproduce download. Artifacts: {root}', flush=True)
        try:
            page.goto(args.url, wait_until='domcontentloaded', timeout=45000)
            deadline = time.monotonic() + args.timeout
            # Playwright dispatches network/download events while waiting for the manual click.
            while report['status'] == 'waiting' and time.monotonic() < deadline and context.pages:
                context.pages[0].wait_for_timeout(250)
            if report['status'] == 'waiting':
                report['status'] = 'not_reproduced'
        except Exception as error:
            report['status'] = 'interrupted'
            report['errorType'] = type(error).__name__
        finally:
            (root / 'report.json').write_text(json.dumps(report, indent=2), encoding='utf-8')
            context.close()
        print(json.dumps(report), flush=True)


if __name__ == '__main__':
    main()
