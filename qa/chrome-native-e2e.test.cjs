// One flow: real Chrome extension -> real native host EXE -> real RDLM server -> file.
// Uses a per-run HKCU QA host name, removed in cleanup. Does not touch com.rdlm.native_host.
const { test } = require('node:test');
const assert = require('node:assert/strict');
const { spawn, execFileSync } = require('node:child_process');
const crypto = require('node:crypto');
const http = require('node:http');
const fs = require('node:fs/promises');
const os = require('node:os');
const path = require('node:path');
const { once } = require('node:events');

const bin = process.env.RDLM_QA_BIN
  ? path.resolve(process.env.RDLM_QA_BIN)
  : path.resolve(__dirname, '../target/debug');
const chromePath = 'C:/Program Files/Google/Chrome/Application/chrome.exe';
const delay = ms => new Promise(resolve => setTimeout(resolve, ms));

async function waitFor(check, label, attempts = 150) {
  for (let i = 0; i < attempts; i++) {
    if (await check()) return;
    await delay(100);
  }
  throw Error(`Timeout: ${label}`);
}

function extensionIdFromKey(der) {
  const hex = crypto.createHash('sha256').update(der).digest('hex').slice(0, 32);
  return [...hex].map(c => String.fromCharCode(97 + parseInt(c, 16))).join('');
}

function cdpClient(streams) {
  let sequence = 0, buffer = '';
  const pending = new Map();
  streams[4].on('data', chunk => {
    buffer += chunk;
    let end;
    while ((end = buffer.indexOf('\0')) !== -1) {
      const message = JSON.parse(buffer.slice(0, end));
      buffer = buffer.slice(end + 1);
      const task = pending.get(message.id);
      if (!task) continue;
      pending.delete(message.id);
      message.error ? task.reject(Error(JSON.stringify(message.error))) : task.resolve(message.result);
    }
  });
  return (method, params = {}, sessionId) => new Promise((resolve, reject) => {
    const id = ++sequence;
    const timer = setTimeout(() => {
      pending.delete(id);
      reject(Error(`CDP timeout: ${method}`));
    }, 20000);
    pending.set(id, {
      resolve(value) { clearTimeout(timer); resolve(value); },
      reject(error) { clearTimeout(timer); reject(error); },
    });
    streams[3].write(JSON.stringify({ id, method, params, ...(sessionId ? { sessionId } : {}) }) + '\0');
  });
}

test('Chrome extension, native host and engine deliver one archive end to end', { timeout: 120000 }, async () => {
  const root = await fs.mkdtemp(path.join(os.tmpdir(), 'rdlm-chrome-native-'));
  const configDir = path.join(root, 'config');
  const extension = path.join(root, 'extension');
  const hostName = `com.rdlm.native_host.qa${crypto.randomBytes(4).toString('hex')}`;
  const registryKey = `HKCU\\Software\\Google\\Chrome\\NativeMessagingHosts\\${hostName}`;
  const { publicKey } = crypto.generateKeyPairSync('rsa', { modulusLength: 2048 });
  const der = publicKey.export({ type: 'spki', format: 'der' });
  const extensionId = extensionIdFromKey(der);
  const bytes = Buffer.alloc(262144);
  for (let i = 0; i < bytes.length; i++) bytes[i] = (i * 7) % 251;
  bytes.write('PK\x03\x04', 0, 'binary');

  let chrome, server;
  let serverExited, chromeExited;
  let fixture;
  try {
    await fs.mkdir(configDir, { recursive: true });
    await fs.writeFile(path.join(configDir, 'settings.json'), JSON.stringify({ apiEnabled: false }));
    await fs.cp(path.resolve(__dirname, '../browser-extension'), extension, { recursive: true });
    const backgroundPath = path.join(extension, 'background.js');
    const background = await fs.readFile(backgroundPath, 'utf8');
    await fs.writeFile(backgroundPath, background.replace("'com.rdlm.native_host'", `'${hostName}'`));
    const manifestPath = path.join(extension, 'manifest.json');
    const manifest = JSON.parse(await fs.readFile(manifestPath, 'utf8'));
    manifest.key = der.toString('base64');
    await fs.writeFile(manifestPath, JSON.stringify(manifest));

    // Loopback fixture: 206 probe plus a full body, server-side archive name.
    fixture = http.createServer((req, res) => {
      let start = 0, end = bytes.length - 1;
      if (req.headers.range) {
        const match = /^bytes=(\d+)-(\d*)$/.exec(req.headers.range);
        start = Number(match[1]);
        if (match[2]) end = Math.min(Number(match[2]), end);
      }
      res.writeHead(req.headers.range ? 206 : 200, {
        'Content-Type': 'application/zip',
        'Accept-Ranges': 'bytes',
        'Content-Disposition': 'attachment; filename="app.zip"',
        'Content-Length': end - start + 1,
        ...(req.headers.range ? { 'Content-Range': `bytes ${start}-${end}/${bytes.length}` } : {}),
      });
      res.end(req.method === 'HEAD' ? undefined : bytes.subarray(start, end + 1));
    });
    fixture.listen(0, '127.0.0.1');
    await once(fixture, 'listening');
    const link = `http://127.0.0.1:${fixture.address().port}/cpsess123456/download?skipfile=1&file=app.zip`;

    const env = { ...process.env, RDLM_CONFIG_DIR: configDir, RDLM_NO_WAKE: '1' };
    server = spawn(path.join(bin, 'rdlm-server.exe'), [], { env, windowsHide: true, stdio: 'ignore' });
    serverExited = once(server, 'close');
    await waitFor(async () => {
      try { await fs.access(path.join(configDir, 'app.port')); return true; } catch { return false; }
    }, 'isolated engine ready');

    const hostManifest = path.join(root, 'native-host.json');
    await fs.writeFile(hostManifest, JSON.stringify({
      name: hostName,
      description: 'RDLM QA native host',
      path: path.join(bin, 'rdlm-native-host.exe'),
      type: 'stdio',
      allowed_origins: [`chrome-extension://${extensionId}/`],
    }));
    execFileSync('reg.exe', ['ADD', registryKey, '/ve', '/t', 'REG_SZ', '/d', hostManifest, '/f']);

    chrome = spawn(chromePath, [
      '--headless=new', '--remote-debugging-pipe', '--enable-unsafe-extension-debugging',
      `--user-data-dir=${path.join(root, 'profile')}`, '--no-first-run', '--no-default-browser-check',
      'about:blank',
    ], { stdio: ['ignore', 'ignore', 'pipe', 'pipe', 'pipe'], windowsHide: true, env });
    chromeExited = once(chrome, 'close');
    let chromeLog = '';
    chrome.stderr.on('data', chunk => { chromeLog += chunk; });
    const cdp = cdpClient(chrome.stdio);

    const loaded = await cdp('Extensions.loadUnpacked', { path: extension });
    assert.equal(loaded.id, extensionId, 'manifest key fixes the extension id');

    let worker;
    for (let i = 0; i < 60 && !worker; i++) {
      const { targetInfos } = await cdp('Target.getTargets');
      worker = targetInfos.find(t => t.type === 'service_worker' && t.url.startsWith(`chrome-extension://${extensionId}/`));
      if (!worker) await delay(100);
    }
    assert.ok(worker, `extension worker started: ${chromeLog.slice(-400)}`);
    const attached = await cdp('Target.attachToTarget', { targetId: worker.targetId, flatten: true });
    await cdp('Runtime.enable', {}, attached.sessionId);
    await cdp('Runtime.runIfWaitingForDebugger', {}, attached.sessionId);

    const result = await cdp('Runtime.evaluate', {
      expression: `(async () => {
        const ping = await send('ping', null);
        await add(${JSON.stringify(link)});
        return { ping };
      })()`,
      awaitPromise: true, returnByValue: true,
    }, attached.sessionId);
    assert.equal(result.exceptionDetails, undefined, JSON.stringify(result.exceptionDetails));
    assert.equal(result.result.value.ping, true, 'native host answered through Chrome');

    const output = path.join(configDir, 'Downloads/app.zip');
    await waitFor(async () => {
      try { return (await fs.readFile(output)).equals(bytes); } catch { return false; }
    }, 'archive written by engine').catch(async error => {
      console.error('Chrome log:', chromeLog.slice(-1500));
      console.error('Downloads:', await fs.readdir(path.join(configDir, 'Downloads')).catch(() => []));
      console.error('Items:', await fs.readFile(path.join(configDir, 'app.port'), 'utf8').catch(() => ''));
      throw error;
    });
    assert.equal((await fs.readFile(output)).length, bytes.length);
    console.log('Chrome -> native host -> engine: 262144 bytes matched at Downloads/app.zip with server-provided name.');
  } finally {
    if (chrome) { chrome.kill(); if (chromeExited) await chromeExited.catch(() => {}); }
    try { execFileSync('reg.exe', ['DELETE', registryKey, '/f'], { stdio: 'ignore' }); } catch {}
    if (server) {
      server.kill();
      if (serverExited) await serverExited.catch(() => {});
    }
    if (fixture) await new Promise(resolve => fixture.close(resolve));
    await fs.rm(root, { recursive: true, force: true });
  }
});
