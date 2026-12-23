const { test } = require('node:test');
const assert = require('node:assert/strict');
const vm = require('node:vm');
const fs = require('node:fs');

function setup(replies, hash = '', stored = {}) {
  const nodes = new Map();
  for (const key of ['#folder', '#folder-help', '#folder-status', '#browse-folder', '#default-folder', '#status', '#conflict', '#replace-warning', '#replace-confirmed', '#session', '#drive-options', '#name', '#source', '#url', '#size', '#accept', '#chrome', '#cancel', '.lead', 'footer']) {
    nodes.set(key, { id: key.slice(1), value: key === '#conflict' ? 'numbered' : '', checked: false, disabled: false, hidden: key === '#drive-options', textContent: '', listeners: {}, addEventListener(event, fn) { this.listeners[event] = fn; } });
  }
  const calls = [];
  const messages = [];
  const permissionRequests = [];
  let poll;
  const context = vm.createContext({ URL, URLSearchParams, setInterval(fn) { poll = fn; }, location: { search: '?id=7', hash },
    document: { querySelector: key => nodes.get(key), querySelectorAll: () => ['#accept', '#chrome', '#cancel'].map(key => nodes.get(key)) },
    window: { close() { calls.push('close'); } },
    chrome: {
      runtime: { async sendMessage(message) {
        if (message.action === 'status') return { ok: true, connected: true, defaultFolder: 'C:\\RDLM\\Downloads' };
        if (message.action === 'chooseFolder') return stored.chooseFolder || { ok: true, folder: 'D:\\Arsip' };
        calls.push(message.action); messages.push(message); return replies.shift();
      } },
      permissions: { async request(request) { permissionRequests.push(request); return true; } },
      storage: { local: { async get(key) { return { [key]: stored[key] }; }, async set() {} } },
    },
  });
  vm.runInContext(fs.readFileSync(__dirname + '/session-policy.js', 'utf8'), context);
  vm.runInContext(fs.readFileSync(__dirname + '/confirm.js', 'utf8'), context);
  return { nodes, calls, messages, permissionRequests, poll: () => poll(), run: code => vm.runInContext(code, context), settle: () => new Promise(resolve => setImmediate(resolve)) };
}
const approval = phase => ({ ok: true, phase, item: { filename: 'file.zip', url: 'https://example.test/file', size: 100 } });
test('approval enables consented sessions for HTTP loopback only', async () => {
  for (const host of ['localhost', '127.0.0.1', '127.42.3.4', '[::1]', 'localhost.evil.test', '192.168.1.2']) {
    const local = ['localhost', '127.0.0.1', '127.42.3.4', '[::1]'].includes(host);
    const h = setup([{ ...approval('approval'), item: { filename: '', url: `http://${host}:8002/file`, size: -1 } }, { ok: true }]);
    await h.settle();
    await h.run("act('accept')");
    assert.equal(h.messages.find(m => m.action === 'capture:accept').useSession, local);
    assert.equal(h.permissionRequests.length, local ? 1 : 0);
  }
});
test('denied loopback cookie permission leaves approval retryable without delivery', async () => {
  const item = { filename: '', url: 'http://localhost:8002/private', size: -1 };
  const h = setup([{ ...approval('approval'), item }, { ...approval('approval'), item }]);
  await h.settle();
  h.run('chrome.permissions.request = async () => false');
  await h.run("act('accept')");
  assert.equal(h.calls.includes('capture:accept'), false);
  assert.equal(h.nodes.get('#accept').disabled, false);
  assert.match(h.nodes.get('#status').textContent, /Izin cookie ditolak/);
});
test('early unknown name stays automatic while explicit user filename is preserved', async () => {
  for (const name of ['', 'pilihan-pengguna.rar']) {
    const h = setup([{ ok: true }, { ...approval('approval'), item: {
      filename: '', url: 'https://drive.usercontent.google.com/download?id=fixture', size: -1,
    } }, { ok: true }], '#link=https%3A%2F%2Fdrive.usercontent.google.com%2Fdownload&token=12345678-1234-1234-1234-123456789abc');
    await h.settle();
    assert.equal(h.nodes.get('#name').value, '');
    assert.match(h.nodes.get('#name').placeholder, /Otomatis dari server/);
    h.nodes.get('#name').value = name;
    if (name) h.nodes.get('#name').listeners.input();
    await h.run("act('accept')");
    assert.equal(h.messages.find(message => message.action === 'early:accept').name, name);
  }
});
test('pending HTTPS permission shows progress before native delivery; unknown size is allowed', async () => {
  const h = setup([{ ok: true }, { ...approval('approval'), item: {
    filename: 'tailscale-setup-latest.exe', url: 'https://pkgs.tailscale.com/stable/tailscale-setup-latest.exe', size: -1,
  } }, { ok: true }], '#link=https%3A%2F%2Fpkgs.tailscale.com%2Fstable%2Ftailscale-setup-latest.exe&token=12345678-1234-1234-1234-123456789abc');
  await h.settle();
  h.run('chrome.permissions.request = () => new Promise(resolve => globalThis.finishPermission = resolve)');
  const pending = h.run("act('accept')");
  await h.settle();
  assert.match(h.nodes.get('#status').textContent, /izin Chrome/);
  assert.equal(h.nodes.get('#accept').disabled, true);
  assert.equal(h.calls.includes('early:accept'), false);
  h.run('finishPermission(true)');
  await pending;
  assert.equal(h.calls.filter(action => action === 'early:accept').length, 1);
  assert.equal(h.calls.at(-1), 'close');
});
test('early approval closes only after successful acknowledgment and stays open on failure', async () => {
  const hash = '#link=https%3A%2F%2Fexample.test%2Ffile.zip&token=12345678-1234-1234-1234-123456789abc';
  const success = setup([{ ok: true }, approval('approval'), { ok: true }], hash);
  await success.settle();
  assert.equal(success.calls.includes('close'), false);
  await success.run("act('accept')");
  assert.equal(success.calls.at(-1), 'close');
  const failure = setup([{ ok: true }, approval('approval'), { ok: false, error: 'Native gagal' }, approval('uncertain')], hash);
  await failure.settle();
  await failure.run("act('accept')");
  assert.equal(failure.calls.includes('close'), false);
  assert.equal(failure.nodes.get('#accept').disabled, true);
});

test('expired approval disables actions and replaces stale paused message', async () => {
  const h = setup([approval('approval'), { ok: false, error: 'Unduhan tidak lagi dijeda.' }, { ok: false, error: 'Persetujuan berakhir.' }]);
  await h.settle();
  await h.run("act('accept')");
  for (const key of ['#accept', '#chrome', '#cancel']) assert.equal(h.nodes.get(key).disabled, true);
  assert.match(h.nodes.get('.lead').textContent, /tidak lagi tersedia/);
  await h.run("act('accept')");
  assert.equal(h.calls.filter(call => call === 'capture:accept').length, 1);
});

test('uncertain delivery blocks resend but keeps Chrome recovery available', async () => {
  const h = setup([approval('approval'), { ok: false, error: 'Status kiriman belum pasti.' }, approval('uncertain')]);
  await h.settle();
  await h.run("act('accept')");
  assert.equal(h.nodes.get('#accept').disabled, true);
  assert.equal(h.nodes.get('#chrome').disabled, false);
  assert.match(h.nodes.get('.lead').textContent, /belum pasti/);
});

test('acknowledged delivery labels retry as Chrome cancellation only', async () => {
  const h = setup([approval('accepted')]);
  await h.settle();
  assert.equal(h.nodes.get('#accept').textContent, 'Batalkan salinan Chrome saja');
  assert.equal(h.nodes.get('#accept').disabled, false);
  assert.match(h.nodes.get('.lead').textContent, /sudah menerima/);
});

test('missing replacement consent remains correctable without native delivery', async () => {
  const h = setup([approval('approval'), approval('approval')]);
  await h.settle();
  h.nodes.get('#conflict').value = 'replace';
  await h.run("act('accept')");
  assert.equal(h.nodes.get('#accept').disabled, false);
  assert.equal(h.calls.includes('capture:accept'), false);
  assert.match(h.nodes.get('#status').textContent, /Setujui penghapusan/);
});

test('acknowledged cancellation retry needs no new replacement or cookie permission', async () => {
  const h = setup([approval('accepted'), { ok: true }]);
  await h.settle();
  h.nodes.get('#conflict').value = 'replace';
  h.nodes.get('#session').checked = true;
  await h.run("act('accept')");
  assert.ok(h.calls.includes('capture:accept'));
  assert.ok(h.calls.includes('close'));
});

test('poll updates server name but preserves user edits including empty input', async () => {
  const archive = { ...approval('approval'), item: { ...approval('approval').item, filename: 'archive.rar' } };
  const h = setup([approval('approval'), archive, approval('approval'), archive]);
  await h.settle();
  await h.poll();
  assert.equal(h.nodes.get('#name').value, 'archive.rar');
  h.nodes.get('#name').value = 'chosen.rar';
  h.nodes.get('#name').listeners.input();
  await h.poll();
  assert.equal(h.nodes.get('#name').value, 'chosen.rar');
  h.nodes.get('#name').value = '';
  h.nodes.get('#name').listeners.input();
  await h.poll();
  assert.equal(h.nodes.get('#name').value, '');
});

test('in-flight poll cannot reset a focused filename selection before the first input event', async () => {
  let resolvePoll;
  const pending = new Promise(resolve => { resolvePoll = resolve; });
  const h = setup([approval('approval'), pending, { ok: true }]);
  await h.settle();
  const polling = h.poll();
  h.run("document.activeElement = document.querySelector('#name')");
  resolvePoll({ ...approval('approval'), item: { ...approval('approval').item, filename: 'server-name.zip' } });
  await polling;
  assert.equal(h.nodes.get('#name').value, 'file.zip');
  h.nodes.get('#name').value = 'chosen-name.zip';
  h.nodes.get('#name').listeners.input();
  h.run('document.activeElement = null');
  await h.run("act('accept')");
  assert.equal(h.messages.find(message => message.action === 'capture:accept').name, 'chosen-name.zip');
});

test('poll expires approval without requiring button click', async () => {
  const h = setup([approval('approval'), { ok: false, error: 'Persetujuan berakhir.' }]);
  await h.settle();
  await h.poll();
  assert.equal(h.nodes.get('#accept').disabled, true);
  assert.match(h.nodes.get('.lead').textContent, /tidak lagi tersedia/);
});

test('stale poll cannot overwrite accepted state while native action runs', async () => {
  let resolvePoll;
  const pending = new Promise(resolve => { resolvePoll = resolve; });
  const h = setup([approval('approval'), pending, { ok: false, error: 'cancel failed' }, approval('accepted')]);
  await h.settle();
  const polling = h.poll();
  await h.poll();
  assert.equal(h.calls.filter(action => action === 'capture:get').length, 2);
  await h.run("act('accept')");
  resolvePoll(approval('approval'));
  await polling;
  assert.equal(h.nodes.get('#accept').textContent, 'Batalkan salinan Chrome saja');
  assert.match(h.nodes.get('.lead').textContent, /sudah menerima/);
});
test('HTTPS session uses approval click without extra checkbox', async () => {
  const html = fs.readFileSync(__dirname + '/confirm.html', 'utf8');
  assert.doesNotMatch(html, /id="session"/);
  assert.match(html, /sesi browser untuk HTTPS atau HTTP loopback lokal/);
  const fresh = setup([approval('approval'), {ok:true}]);
  await fresh.settle();
  await fresh.settle();
  await fresh.run("act('accept')");
  assert.equal(fresh.permissionRequests.length, 1);
  assert.ok(fresh.calls.includes('capture:accept'));
});
test('accept requests a port-less cookie host pattern for cPanel-style URLs', async () => {
  const item = { filename: 'app.zip', url: 'https://panel.example.test:2083/cpsess123456/download?file=app.zip', size: 100 };
  const h = setup([{ ok: true, phase: 'approval', item }, { ok: true }]);
  await h.settle();
  await h.settle();
  await h.run("document.querySelector('#session').checked = true");
  await h.run("act('accept')");
  assert.deepEqual(Array.from(h.permissionRequests[0].origins), ['https://panel.example.test/*']);
  assert.equal(h.calls.filter(action => action === 'capture:accept').length, 1);
});
test('early approval shows not-started state and accepted reload blocks all actions', async () => {
  const hash = '#link=https%3A%2F%2Fexample.test%2Ffile.rar&token=12345678-1234-1234-1234-123456789abc';
  const h = setup([{ ok: true }, approval('approval')], hash);
  await h.settle();
  assert.match(h.nodes.get('.lead').textContent, /belum memulai/);
  assert.match(h.nodes.get('footer').textContent, /tidak otomatis/);
  assert.deepEqual(h.calls, ['early:create', 'early:get']);
  const accepted = setup([{ ok: true }, approval('accepted')], hash);
  await accepted.settle();
  for (const key of ['#accept', '#chrome', '#cancel']) assert.equal(accepted.nodes.get(key).disabled, true);
});

test('folder default stays empty, custom choice survives polls and reaches both approval paths', async () => {
  for (const hash of ['', '#link=https%3A%2F%2Fexample.test%2Ffile&token=12345678-1234-1234-1234-123456789abc']) {
    const h = setup([...(hash ? [{ ok: true }] : []), approval('approval'), approval('approval'), { ok: true }], hash);
    await h.settle();
    assert.equal(h.nodes.get('#folder').value, '');
    assert.equal(h.nodes.get('#folder').placeholder, 'C:\\RDLM\\Downloads');
    await h.nodes.get('#browse-folder').listeners.click();
    assert.equal(h.nodes.get('#folder').value, 'D:\\Arsip');
    await h.poll();
    assert.equal(h.nodes.get('#folder').value, 'D:\\Arsip');
    await h.run("act('accept')");
    assert.equal(h.messages.find(message => message.action.endsWith(':accept')).folder, 'D:\\Arsip');
  }
});

test('cancelled picker preserves path, default resets and expired approval disables folder controls', async () => {
  const h = setup([approval('approval'), { ok: false, error: 'expired' }], '', { chooseFolder: { ok: true, folder: null } });
  await h.settle();
  h.nodes.get('#folder').value = 'D:\\Manual';
  await h.nodes.get('#browse-folder').listeners.click();
  assert.equal(h.nodes.get('#folder').value, 'D:\\Manual');
  h.nodes.get('#default-folder').listeners.click();
  assert.equal(h.nodes.get('#folder').value, '');
  await h.poll();
  for (const key of ['#folder', '#browse-folder', '#default-folder']) assert.equal(h.nodes.get(key).disabled, true);
});
