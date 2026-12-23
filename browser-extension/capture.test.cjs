const { test } = require('node:test');
const assert = require('node:assert/strict');
const vm = require('node:vm');
const fs = require('node:fs');
function setup(options = {}) {
  const data = { autoCapture: true };
  const calls = [];
  const listeners = {};
  const event = name => ({ addListener(fn) { listeners[name] = fn; } });
  const item = { id: 7, url: 'https://example.com/a.zip', finalUrl: 'https://example.com/a.zip', filename: 'C:\\Downloads\\a.zip', totalBytes: 1000, state: 'in_progress', paused: false, danger: 'safe', ...options.item };
  const context = vm.createContext({ URL, Date, captureAllowed: async () => options.allowed !== false, chrome: {
    storage: { local: {
      async get(key) { return structuredClone(key === null ? data : { [key]: data[key] }); },
      async set(value) { Object.assign(data, structuredClone(value)); },
      async remove(key) { delete data[key]; },
    }, onChanged: event('changed') },
    downloads: {
      onCreated: event('created'), onDeterminingFilename: event('filename'), async search() { return [item]; },
      async pause() { calls.push('pause'); item.paused = true; },
      async resume() { calls.push('resume'); item.paused = false; },
      async download(options) { calls.push({ download: options }); return 8; },
      async cancel() { calls.push('cancel'); if (options.cancelFails) throw Error('cancel failed'); item.state = 'interrupted'; item.error = 'USER_CANCELED'; item.paused = false; },
    },
    alarms: { async create() {}, async clear() {}, onAlarm: event('alarm') },
    windows: { async create() { calls.push('window'); if (options.windowFails) throw Error('window failed'); return { id: 9 }; }, onRemoved: event('removed') },
    runtime: { getURL: s => s, onStartup: event('startup') },
    permissions: { onAdded: event('permission') },
  }, async add(...args) { calls.push('native'); options.nativeArgs?.push(args); if (options.onNative) await options.onNative(); if (options.nativeError) throw options.nativeError; if (options.nativeFails) throw Error('host unavailable'); } });
  vm.runInContext(fs.readFileSync(__dirname + '/capture.js', 'utf8'), context);
  return { item, data, calls, listeners, run: code => vm.runInContext(code, context) };
}
test('excluded or ungranted source never pauses browser download', async () => {
  const h = setup({allowed:false});
  await h.listeners.created(h.item);
  assert.deepEqual(h.calls, []);
});
test('capture cancels browser before approval; accept delivers once', async () => {
  const h = setup(); await h.run('captureCreated(' + JSON.stringify(h.item) + ')');
   assert.deepEqual(h.calls, ['cancel', 'window']);
  await h.run("handleCaptureMessage({id:7,action:'capture:accept'})");
   assert.deepEqual(h.calls, ['cancel', 'window', 'native']);
  assert.equal(h.data['capture:7'], undefined);
});
test('filename event missing extension attribution never recaptures browser fallback', async () => {
  const h = setup({ item: { byExtensionId: 'rdlm-extension' } });
  const eventItem = { ...h.item };
  delete eventItem.byExtensionId;
  let suggested = false;
  h.listeners.filename(eventItem, () => { suggested = true; });
  await h.run('captureUpdates.get(7)');
  await Promise.resolve();
  assert.equal(suggested, true);
  assert.deepEqual(h.calls, []);
  assert.equal(h.data['capture:7'], undefined);
});
test('capture forwards custom folder exactly once before cancelling Chrome', async () => {
  const nativeArgs = [];
  const h = setup({ nativeArgs });
  await h.run('captureCreated(' + JSON.stringify(h.item) + ')');
  await h.run("handleCaptureMessage({id:7,action:'capture:accept',folder:'D:\\\\Arsip'})");
  assert.equal(nativeArgs[0][5], 'D:\\Arsip');
  assert.equal(nativeArgs.length, 1);
   assert.equal(h.calls.at(-1), 'native');
});
test('native error leaves Chrome available and prevents duplicate sends', async () => {
  const h = setup({ nativeFails: true }); await h.run('captureCreated(' + JSON.stringify(h.item) + ')');
  await assert.rejects(h.run("handleCaptureMessage({id:7,action:'capture:accept'})"));
  await assert.rejects(h.run("handleCaptureMessage({id:7,action:'capture:accept'})"));
  assert.equal(h.calls.filter(c => c === 'native').length, 1);
   assert.equal(h.calls.filter(c => c === 'cancel').length, 1);
  await h.run("handleCaptureMessage({id:7,action:'capture:chrome'})");
  assert.equal(h.item.paused, false);
});
test('pre-send failure keeps approval retryable without duplicate delivery', async () => {
  const nativeError = Object.assign(new Error('Cookie sesi untuk panel.example.test tidak ditemukan.'), { preSend: true });
  const h = setup({ nativeError });
  await h.run('captureCreated(' + JSON.stringify(h.item) + ')');
  await assert.rejects(h.run("handleCaptureMessage({id:7,action:'capture:accept'})"), /Cookie sesi/);
  assert.equal(h.data['capture:7'].phase, 'approval');
  await assert.rejects(h.run("handleCaptureMessage({id:7,action:'capture:accept'})"), /Cookie sesi/);
  assert.equal(h.calls.filter(call => call === 'native').length, 2);
   assert.equal(h.calls.filter(c => c === 'cancel').length, 1);
   assert.equal(h.item.state, 'interrupted');
});
test('closing approval does not restart canceled Chrome request', async () => {
  const h = setup(); await h.run('captureCreated(' + JSON.stringify(h.item) + ')');
  await h.listeners.removed(9);
   assert.deepEqual(h.calls, ['cancel', 'window']);
});
test('window failure does not silently replay canceled request', async () => {
  const h = setup({ windowFails: true }); await h.run('captureCreated(' + JSON.stringify(h.item) + ')');
   assert.deepEqual(h.calls, ['cancel', 'window']);
   assert.equal(h.data['capture:7'].phase, 'approval');
});
test('disabled, unsafe, blob and other-extension downloads ignored', async () => {
  for (const item of [{ danger: 'dangerous' }, { byExtensionId: 'other-extension' }, { finalUrl: 'blob:https://example.com/123' }, { incognito: true }, { state: 'complete' }]) {
    const h = setup({ item }); await h.run('captureCreated(' + JSON.stringify(h.item) + ')'); assert.deepEqual(h.calls, []);
  }
  const h = setup(); h.data.autoCapture = false;
  await h.run('captureCreated(' + JSON.stringify(h.item) + ')'); assert.deepEqual(h.calls, []);
});
test('failed cancellation never opens approval or delivers', async () => {
  const h = setup({ cancelFails: true }); await h.run('captureCreated(' + JSON.stringify(h.item) + ')');
  await assert.rejects(h.run("handleCaptureMessage({id:7,action:'capture:accept'})"));
  await assert.rejects(h.run("handleCaptureMessage({id:7,action:'capture:accept'})"));
   assert.equal(h.calls.filter(c => c === 'native').length, 0);
   assert.equal(h.data['capture:7'], undefined);
});
test('timeout never replays canceled Chrome request', async () => {
  const h = setup(); await h.run('captureCreated(' + JSON.stringify(h.item) + ')');
   await h.listeners.alarm({ name: 'capture:7' }); assert.equal(h.item.paused, false);
   assert.equal(h.calls.filter(call => call?.download).length, 0);
});
test('replace requires explicit destructive confirmation before native delivery', async () => {
  const h = setup(); await h.run('captureCreated(' + JSON.stringify(h.item) + ')');
  await assert.rejects(h.run("handleCaptureMessage({id:7,action:'capture:accept',conflictPolicy:'replace'})"));
  assert.ok(!h.calls.includes('native'));
  assert.equal(h.data['capture:7'].phase, 'approval');
});
test('approval read rejects Chrome downloads resumed outside approval window', async () => {
  const h = setup(); await h.run('captureCreated(' + JSON.stringify(h.item) + ')');
   h.item.paused = false;
   h.item.state = 'in_progress';
   delete h.item.error;
  await assert.rejects(h.run("handleCaptureMessage({id:7,action:'capture:get'})"), /tidak lagi dijeda/);
  assert.ok(!h.calls.includes('native'));
  assert.equal(h.data['capture:7'], undefined);
});
test('closing Chrome Save As keeps RDLM approval usable and sends once', async () => {
  const h = setup();
  await h.run('captureCreated(' + JSON.stringify(h.item) + ')');
  h.item.state = 'interrupted';
  h.item.paused = false;
  h.item.error = 'USER_CANCELED';
  const reply = await h.run("handleCaptureMessage({id:7,action:'capture:get'})");
  assert.equal(reply.phase, 'approval');
  assert.equal(reply.chromeCancelled, true);
  await h.run("handleCaptureMessage({id:7,action:'capture:accept'})");
  assert.equal(h.calls.filter(call => call === 'native').length, 1);
   assert.equal(h.calls.filter(c => c === 'cancel').length, 1);
  await assert.rejects(h.run("handleCaptureMessage({id:7,action:'capture:accept'})"));
});
test('Chrome fallback after Save As cancellation starts a new copy only on explicit choice', async () => {
  const h = setup();
  await h.run('captureCreated(' + JSON.stringify(h.item) + ')');
  h.item.state = 'interrupted';
  h.item.error = 'USER_CANCELED';
  await h.run("handleCaptureMessage({id:7,action:'capture:chrome'})");
  assert.equal(h.calls.filter(call => call?.download).length, 1);
  assert.equal(h.calls.at(-1).download.url, h.item.finalUrl);
  assert.ok(!h.calls.includes('native'));
});
test('server-derived filename retains archive extension when initial name is generic', async () => {
  const h = setup({ item: { filename: 'download' } });
  await h.run('captureCreated(' + JSON.stringify(h.item) + ')');
  let suggestions = 0;
  h.listeners.filename({ ...h.item, filename: 'real-archive.rar' }, () => { suggestions++; });
  await new Promise(resolve => setImmediate(resolve));
  const reply = await h.run("handleCaptureMessage({id:7,action:'capture:get'})");
  assert.equal(reply.item.filename, 'real-archive.rar');
  assert.equal(suggestions, 1);
});

test('duplicate creation opens one approval and cancels once', async () => {
  const h = setup();
  await Promise.all([h.run('captureCreated(' + JSON.stringify(h.item) + ')'), h.run('captureCreated(' + JSON.stringify(h.item) + ')')]);
   assert.deepEqual(h.calls, ['cancel', 'window']);
});

test('filename metadata cannot restore approval after native delivery starts', async () => {
  let release;
  const waiting = new Promise(resolve => { release = resolve; });
   const h = setup({ onNative: () => waiting });
  await h.run('captureCreated(' + JSON.stringify(h.item) + ')');
  const accepted = h.run("handleCaptureMessage({id:7,action:'capture:accept'})");
  await new Promise(resolve => setImmediate(resolve));
  h.listeners.filename({ ...h.item, filename: 'archive.rar' }, () => {});
  release();
   await accepted;
  await new Promise(resolve => setImmediate(resolve));
   assert.equal(h.data['capture:7'], undefined);
  await assert.rejects(h.run("handleCaptureMessage({id:7,action:'capture:accept'})"));
  assert.equal(h.calls.filter(call => call === 'native').length, 1);
});

test('unknown action cannot cancel acknowledged Chrome copy', async () => {
  const h = setup({ cancelFails: true });
  await h.run('captureCreated(' + JSON.stringify(h.item) + ')');
  await assert.rejects(h.run("handleCaptureMessage({id:7,action:'capture:accept'})"));
  const count = h.calls.length;
  await assert.rejects(h.run("handleCaptureMessage({id:7,action:'capture:unknown'})"), /Aksi tidak dikenal/);
  assert.equal(h.calls.length, count);
});

test('filename event before creation survives generic initial item', async () => {
  const h = setup({ item: { filename: 'download' } });
  h.listeners.filename({ ...h.item, filename: 'early-archive.rar' }, () => {});
  await new Promise(resolve => setImmediate(resolve));
  await h.run('captureCreated(' + JSON.stringify(h.item) + ')');
  const reply = await h.run("handleCaptureMessage({id:7,action:'capture:get'})");
  assert.equal(reply.item.filename, 'early-archive.rar');
});

test('window closing during native delivery waits for acknowledgment before cancel', async () => {
  let release;
  const waiting = new Promise(resolve => { release = resolve; });
  const h = setup({ onNative: () => waiting });
  await h.run('captureCreated(' + JSON.stringify(h.item) + ')');
  const accepted = h.run("handleCaptureMessage({id:7,action:'capture:accept'})");
  await new Promise(resolve => setImmediate(resolve));
  const closed = h.listeners.removed(9);
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(h.calls.includes('resume'), false);
   assert.equal(h.calls.filter(c => c === 'cancel').length, 1);
  release();
  await Promise.all([accepted, closed]);
   assert.deepEqual(h.calls, ['cancel', 'window', 'native']);
  assert.equal(h.data['capture:7'], undefined);
});
