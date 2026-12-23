// Run after cargo build --workspace: node --test qa/native-session.test.cjs
const { test } = require('node:test');
const assert = require('node:assert/strict');
const http = require('node:http');
const { spawn, execFile } = require('node:child_process');
const { promisify } = require('node:util');
const fs = require('node:fs/promises');
const os = require('node:os');
const path = require('node:path');
const { once } = require('node:events');
const exec = promisify(execFile);
// Override with RDLM_QA_BIN to run the same flow against shipped binaries.
const bin = process.env.RDLM_QA_BIN
  ? path.resolve(process.env.RDLM_QA_BIN)
  : path.resolve(__dirname, '../target/debug');
const delay = ms => new Promise(resolve => setTimeout(resolve, ms));

async function waitFor(check, label) {
  for (let attempt = 0; attempt < 100; attempt++) {
    if (await check()) return;
    await delay(100);
  }
  throw Error(`Timeout: ${label}`);
}

async function nativeMessage(env, payload) {
  const child = spawn(path.join(bin, 'rdlm-native-host.exe'), [], { env, windowsHide: true });
  const chunks = [];
  let stderr = '';
  child.stdout.on('data', chunk => chunks.push(chunk));
  child.stderr.on('data', chunk => { stderr += chunk; });
  const exited = once(child, 'close');
  const body = Buffer.from(JSON.stringify({ id: 'B_session_fixture', content: {
    action: 'add', isError: false, payload: JSON.stringify(payload),
  } }));
  const length = Buffer.alloc(4);
  length.writeUInt32LE(body.length);
  child.stdin.end(Buffer.concat([length, body]));
  const timeout = setTimeout(() => child.kill(), 15000);
  try {
    const [code] = await exited;
    assert.equal(code, 0, stderr);
    const output = Buffer.concat(chunks);
    assert.ok(output.length >= 4, 'native host returns framed response');
    assert.equal(output.readUInt32LE(), output.length - 4);
    const reply = JSON.parse(output.subarray(4));
    assert.equal(reply.id, 'B_session_fixture');
    assert.equal(reply.content.isError, false);
    assert.equal(reply.content.payload, 'true');
  } finally { clearTimeout(timeout); }
}

test('real native host transfers authenticated archive and rejects login HTML', { timeout: 45000 }, async () => {
  const root = await fs.mkdtemp(path.join(os.tmpdir(), 'rdlm-native-session-'));
  const env = { ...process.env, RDLM_CONFIG_DIR: root, RDLM_NO_WAKE: '1' };
  const bytes = Buffer.alloc(524288);
  for (let i = 0; i < bytes.length; i++) bytes[i] = i % 251;
  bytes.write('PK\x03\x04', 0, 'binary');
  const requests = [];
  let origin;
  const fixture = http.createServer((req, res) => {
    const authorized = req.headers.cookie === 'session=FIXTURE_ONLY'
      && req.headers.referer === `${origin}/cpsess123456/filemanager`;
    requests.push({ method: req.method, range: req.headers.range, authorized });
    if (!authorized) {
      res.writeHead(200, { 'Content-Type': 'text/html' });
      res.end('<html><body>Fixture login required</body></html>');
      return;
    }
    let start = 0, end = bytes.length - 1;
    if (req.headers.range) {
      const match = /^bytes=(\d+)-(\d*)$/.exec(req.headers.range);
      assert.ok(match, 'valid single range');
      start = Number(match[1]);
      end = match[2] ? Math.min(Number(match[2]), end) : end;
    }
    res.writeHead(req.headers.range ? 206 : 200, {
      'Content-Type': 'application/zip', 'Accept-Ranges': 'bytes',
      'Content-Disposition': 'attachment; filename="app.zip"',
      'Content-Length': end - start + 1,
      ...(req.headers.range ? { 'Content-Range': `bytes ${start}-${end}/${bytes.length}` } : {}),
    });
    res.end(req.method === 'HEAD' ? undefined : bytes.subarray(start, end + 1));
  });
  fixture.listen(0, '127.0.0.1');
  await once(fixture, 'listening');
  origin = `http://127.0.0.1:${fixture.address().port}`;
  await fs.writeFile(path.join(root, 'settings.json'), JSON.stringify({ apiEnabled: false }));
  const server = spawn(path.join(bin, 'rdlm-server.exe'), [], { env, windowsHide: true, stdio: 'ignore' });
  const serverExited = once(server, 'close');
  const cli = (...args) => exec(path.join(bin, 'rdlm.exe'), args, { env, windowsHide: true, timeout: 10000 });
  try {
    await waitFor(async () => {
      try { await fs.access(path.join(root, 'app.port')); return true; } catch { return false; }
    }, 'isolated RPC ready');
    const link = `${origin}/download?id=fixture&export=download`;
    await nativeMessage(env, { items: [{ type: 'http', link, headers: {
      Cookie: 'session=FIXTURE_ONLY', Referer: `${origin}/cpsess123456/filemanager`,
    }, conflictPolicy: 'numbered' }], options: { silentAdd: true, silentStart: false } });
    const output = path.join(root, 'Downloads/app.zip');
    await waitFor(async () => {
      try { return (await fs.readFile(output)).equals(bytes); } catch { return false; }
    }, 'exact archive output').catch(async error => {
      console.error('Fixture requests:', requests);
      console.error('Fixture downloads:', await fs.readdir(path.join(root, 'Downloads')).catch(() => []));
      console.error('Fixture engine:', (await cli('list')).stdout);
      throw error;
    });
    assert.ok(requests.some(request => request.range === 'bytes=0-255' && request.authorized));
    assert.ok(requests.some(request => request.range !== 'bytes=0-255' && request.authorized));
    assert.ok(requests.every(request => request.authorized));

    await nativeMessage(env, { items: [{ type: 'http', link, headers: {
      Cookie: 'session=FIXTURE_ONLY', Referer: `${origin}/cpsess123456/filemanager`,
    }, conflictPolicy: 'numbered' }], options: { silentAdd: true, silentStart: false } });
    await waitFor(async () => {
      try { return (await fs.readFile(path.join(root, 'Downloads/app (1).zip'))).equals(bytes); }
      catch { return false; }
    }, 'server filename collision keeps numbered copy');
    assert.ok((await fs.readFile(output)).equals(bytes), 'first archive unchanged');

    await nativeMessage(env, { items: [{ type: 'http', link, headers: {
      Cookie: 'session=FIXTURE_ONLY', Referer: `${origin}/cpsess123456/filemanager`,
    }, suggestedName: 'pilihan-pengguna.zip', conflictPolicy: 'numbered' }],
    options: { silentAdd: true, silentStart: false } });
    await waitFor(async () => {
      try { return (await fs.readFile(path.join(root, 'Downloads/pilihan-pengguna.zip'))).equals(bytes); }
      catch { return false; }
    }, 'explicit user filename preserved');

    await nativeMessage(env, { items: [{ type: 'http', link, headers: {
      Cookie: 'session=FIXTURE_ONLY', Referer: `${origin}/cpsess123456/filemanager`,
    }, conflictPolicy: 'reject' }], options: { silentAdd: true, silentStart: false } });
    await waitFor(async () => {
      const { stdout } = await cli('list');
      return JSON.parse(stdout).some(item => item.status === 'Error');
    }, 'server filename conflict rejected');
    assert.ok((await fs.readFile(output)).equals(bytes), 'rejected conflict keeps original bytes');

    await nativeMessage(env, { items: [{ type: 'http', link, headers: {},
      suggestedName: 'missing-session.zip', conflictPolicy: 'numbered',
    }], options: { silentAdd: true, silentStart: false } });
    await waitFor(async () => {
      const { stdout } = await cli('list');
      return JSON.parse(stdout).some(item => item.name === 'missing-session.zip' && item.status === 'Error');
    }, 'missing session rejected');
    await assert.rejects(fs.access(path.join(root, 'Downloads/missing-session.zip')));
    assert.ok(requests.some(request => !request.authorized));
    console.log('524288 bytes matched; server filename resolved; numbered/reject conflicts and explicit user name preserved; Cookie+Referer on probe/transfer; missing session rejected.');
  } finally {
    try { await cli('exit'); } catch { server.kill(); }
    await serverExited;
    await new Promise(resolve => fixture.close(resolve));
    await fs.rm(root, { recursive: true, force: true });
  }
});
