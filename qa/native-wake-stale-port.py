"""Verify real native-host recovery using only a loopback fixture and QA config."""

import argparse
import json
import os
from pathlib import Path
import shutil
import struct
import subprocess
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer


class Fixture(BaseHTTPRequestHandler):
    def do_HEAD(self):
        self.respond(False)

    def do_GET(self):
        self.respond(True)

    def respond(self, body):
        self.send_response(200)
        self.send_header('Content-Length', '4')
        self.send_header('Content-Type', 'application/octet-stream')
        self.end_headers()
        if body:
            self.wfile.write(b'RDLM')

    def log_message(self, *_args):
        pass


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--host', type=Path, required=True)
    parser.add_argument('--server-bin', type=Path, required=True)
    args = parser.parse_args()
    root = Path(tempfile.mkdtemp(prefix='rdlm-stale-wake-', dir=Path(os.environ['LOCALAPPDATA']) / 'Temp/opencode'))
    shutil.copy2(args.host, root / 'rdlm-native-host.exe')
    for name in ['rdlm-server.exe', 'rdlm.exe']:
        shutil.copy2(args.server_bin / name, root / name)
    config = root / 'config'
    config.mkdir()
    (config / 'app.port').write_text('1')
    env = {**os.environ, 'RDLM_CONFIG_DIR': str(config)}
    env.pop('RDLM_NO_WAKE', None)
    server = ThreadingHTTPServer(('127.0.0.1', 0), Fixture)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    try:
        payload = {'items': [{'type': 'http', 'link': f'http://127.0.0.1:{server.server_port}/fixture.bin'}],
                   'options': {'silentAdd': True, 'silentStart': False, 'folder': str(root / 'downloads')}}
        message = json.dumps({'id': 'wake-fixture', 'content': {'action': 'add', 'isError': False,
                                                               'payload': json.dumps(payload)}}).encode()
        host = subprocess.Popen([str(root / 'rdlm-native-host.exe')], env=env,
                                stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
        timer = threading.Timer(20, host.kill)
        timer.start()
        try:
            host.stdin.write(struct.pack('<I', len(message)) + message)
            host.stdin.flush()
            length = host.stdout.read(4)
            assert len(length) == 4, 'native reply timeout or missing frame'
            reply = json.loads(host.stdout.read(struct.unpack('<I', length)[0]))
            assert reply['content']['isError'] is False, reply
        finally:
            host.stdin.close()
            host.wait(timeout=5)
            timer.cancel()
        output = root / 'downloads/fixture.bin'
        for _ in range(100):
            if output.is_file() and output.read_bytes() == b'RDLM':
                break
            threading.Event().wait(0.05)
        assert output.read_bytes() == b'RDLM'
        print(json.dumps({'status': 'passed', 'check': 'stale port wakes real headless engine and acknowledges native add',
                          'artifacts': str(root)}))
    finally:
        subprocess.run([str(root / 'rdlm.exe'), 'exit'], env=env, capture_output=True, timeout=15)
        server.shutdown()
        server.server_close()


if __name__ == '__main__':
    main()
