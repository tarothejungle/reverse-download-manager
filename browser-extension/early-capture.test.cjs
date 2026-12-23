const { test } = require('node:test');
const assert = require('node:assert/strict');
const vm = require('node:vm');
const fs = require('node:fs');
const token = '12345678-1234-1234-1234-123456789abc';
function setup(options = {}) {
  const data = {captureScope:'sites',...options.initial};
  const calls = [];
  const listeners = {};
  const context = vm.createContext({ URL, URLSearchParams, Date, self:{addEventListener(){}}, captureAllowed: async () => options.allowed !== false, crypto: require('node:crypto').webcrypto,
    hostPattern(value) { const url = new URL(value); return `${url.protocol}//${url.hostname}/*`; }, chrome: {
    runtime: { getURL: path => `chrome-extension://rdlm/${path}`, onStartup:{addListener(){}} },
    webRequest:{onBeforeRedirect:{addListener(){}}},
    storage: { session:{async get(){return {}; }},local: {
      async get(key) { return Object.fromEntries((Array.isArray(key) ? key : [key]).map(name => [name, structuredClone(data[name])])); },
      async set(value) { Object.assign(data, structuredClone(value)); },
      async remove(key) { delete data[key]; },
    } },
    alarms: { async create() {}, onAlarm: { addListener(fn) { listeners.alarm = fn; } } },
    permissions: { async contains() { return options.granted !== false; }, async getAll(){return {origins:['https://*/*']};}, onAdded:{addListener(){}}, onRemoved:{addListener(){}} },
    downloads: { async download(options) { calls.push({ chrome: options }); } },
    windows: { onRemoved:{addListener(){}},async create(options) { calls.push({ popup: options }); return { id: 7 }; } },
    tabs: { onRemoved:{addListener(){}},async get() { return {url: options.tabUrl || 'https://example.test/files'}; } },
    scripting: {
      async executeScript(script) { calls.push({injection:script}); },
      async getRegisteredContentScripts() { return []; },
      async registerContentScripts(scripts) { calls.push(scripts); },
      async updateContentScripts(scripts) { calls.push(scripts); },
      async unregisterContentScripts() {},
    },
  }, updateCapture: async (_id, fn) => fn(), async add(...args) { calls.push(args); if (options.fail) throw Error('native failed'); } });
  vm.runInContext(fs.readFileSync(__dirname + '/attachment-capture.js', 'utf8'), context);
  vm.runInContext(fs.readFileSync(__dirname + '/capture-settings.js', 'utf8'), context);
  context.captureAllowed = async () => options.allowed !== false && data.autoCapture !== false;
  vm.runInContext(fs.readFileSync(__dirname + '/early-capture.js', 'utf8'), context);
  const sender = { url: 'chrome-extension://rdlm/confirm.html?link=test', tab: { id: 1 } };
  return { data, calls, listeners, open(url, name, referrer) {
    return vm.runInContext(`openLinkApproval(${JSON.stringify(url)}, ${JSON.stringify(name)}, ${JSON.stringify(referrer)})`, context);
  }, async message(action, values = {}, from = sender) {
    context.message = { action: `early:${action}`, token, ...values }; context.sender = from;
    return vm.runInContext('earlyCaptureMessage(message, sender)', context);
  } };
}
test('media approval preserves only iframe origin through acceptance', async () => {
  const h=setup();
  const url='https://cdn.test/video.mp4';
  await h.message('open',{url,media:true,player:'https://player.test/embed?secret=1'},{url:'https://site.test/',tab:{id:1},frameId:0});
  const params=new URLSearchParams(new URL(h.calls[0].popup.url).hash.slice(1));
  assert.equal(params.get('referrer'),'https://player.test/');
  assert.equal(params.get('media'),'1');
  await h.message('create',{url,referrer:params.get('referrer'),media:true});
  await h.message('accept',{useSession:true});
  assert.equal(h.calls[1][4],'https://player.test/');
  assert.equal(h.calls[1][6],true);
});
test('disabled or excluded source cannot open early approval from stale content script', async () => {
  const h = setup({allowed:false});
  await assert.rejects(h.message('open', {url:'https://example.test/a.zip'}, {url:'https://example.test/files',tab:{id:1},frameId:0}), /nonaktif/);
  assert.deepEqual(h.calls, []);
});
test('early approval sends only after explicit accept, without Chrome downloads API', async () => {
  const h = setup();
  await h.message('create', { url: 'https://example.test/file.rar', name: 'file.rar' });
  assert.equal(h.calls.length, 0);
  await h.message('accept', { name: 'file.rar' });
  assert.equal(h.calls.length, 1);
  assert.equal(h.calls[0][0], 'https://example.test/file.rar');
  assert.equal(h.data[`early:${token}`].phase, 'accepted');
  await assert.rejects(h.message('accept'));
  await assert.rejects(h.message('chrome'));
});
test('early approval forwards custom destination once', async () => {
  const h = setup();
  await h.message('create', { url: 'https://example.test/file.rar' });
  await h.message('accept', { folder: 'D:\\Arsip' });
  assert.equal(h.calls[0][5], 'D:\\Arsip');
  await assert.rejects(h.message('accept', { folder: 'D:\\Other' }));
  assert.equal(h.calls.length, 1);
});
test('site enable injects both worlds into current tab before returning', async () => {
  const h = setup();
  await h.message('enable', {origin:'https://example.test',tabId:42}, {url:'chrome-extension://rdlm/popup.html'});
  const scripts = h.calls.filter(call => call.injection).map(call => call.injection);
  assert.deepEqual(scripts.map(script => script.world), ['ISOLATED','MAIN']);
  assert.ok(scripts.every(script => script.target.tabId === 42 && script.injectImmediately));
  const changed = setup({tabUrl:'https://other.test/files'});
  await assert.rejects(changed.message('enable', {origin:'https://example.test',tabId:42}, {url:'chrome-extension://rdlm/popup.html'}), /tab berubah/);
  assert.equal(changed.calls.filter(call => call.injection).length, 0);
  assert.equal(changed.data.captureSitePatterns, undefined);
});
test('legacy site enable preserves global off and does not inject scripts', async () => {
  const h = setup({initial:{autoCapture:false,captureScope:'sites'}});
  const popup = {url:'chrome-extension://rdlm/popup.html'};
  await h.message('enable', {origin:'https://example.test',tabId:42}, popup);
  assert.equal(h.data.autoCapture, false);
  assert.deepEqual(h.data.captureSitePatterns, ['https://example.test/*']);
  assert.equal(h.calls.filter(call => call.injection).length, 0);
  assert.equal((await h.message('status',{origin:'https://example.test'},popup)).enabled, false);
  await h.message('disable',{origin:'https://example.test'},popup);
  assert.deepEqual(h.data.captureExcludedSites, ['https://example.test/*']);
});
test('content script opens compact approval popup without navigating source or sending native', async () => {
  const h = setup();
  await h.message('open', { url: 'https://cdn.other.test/file.zip' },
    { url: 'https://example.test/files', tab: { id: 42 }, frameId: 0 });
  assert.equal(h.calls.length, 1);
  assert.equal(h.calls[0].popup.type, 'popup');
  assert.equal(h.calls[0].popup.width, 520);
  const params = new URLSearchParams(new URL(h.calls[0].popup.url).hash.slice(1));
  assert.equal(params.get('referrer'), 'https://example.test/files');
  assert.equal(params.get('link'), 'https://cdn.other.test/file.zip');
});
test('popup creation rejects ungranted sources, subframes and unsafe destinations', async () => {
  const sender = { url: 'https://example.test/files', tab: { id: 42 }, frameId: 0 };
  await assert.rejects(setup({ granted: false }).message('open', { url: 'https://example.test/a.zip' }, sender));
  await assert.rejects(setup().message('open', { url: 'https://example.test/a.zip' }, { ...sender, frameId: 1 }));
  await assert.rejects(setup().message('open', { url: 'blob:https://example.test/id' }, sender));
});
test('early approval forwards the source page as referer for authenticated hosts', async () => {
  const h = setup();
  const referrer = 'https://panel.example.test:2083/cpsess123456/frontend/jupiter/filemanager/index.html?x=1#frag';
  await h.message('create', { url: 'https://panel.example.test:2083/cpsess123456/download?file=app.zip', referrer });
  await h.message('accept', { useSession: true, name: 'app.zip' });
  assert.equal(h.calls.length, 1);
  assert.equal(h.calls[0][1], true);
  assert.equal(h.calls[0][4], referrer);
});
test('uncertain native delivery blocks resend, permits explicit Chrome fallback', async () => {
  const h = setup({ fail: true });
  await h.message('create', { url: 'https://example.test/file.rar' });
  await assert.rejects(h.message('accept'), /belum pasti/);
  await assert.rejects(h.message('accept'));
  assert.equal(h.calls.length, 1);
  await h.message('chrome');
  assert.equal(h.calls[1].chrome.url, 'https://example.test/file.rar');
});
test('early capture rejects website messages and credential URLs', async () => {
  const h = setup();
  await assert.rejects(h.message('create', { url: 'https://example.test/file' }, { url: 'https://evil.test' }));
  for (const url of ['javascript:alert(1)', 'file:///secret', 'https://user:pass@example.test/file']) {
    await assert.rejects(h.message('create', { url }));
  }
  assert.equal(h.calls.length, 0);
});
test('early replacement requires explicit consent', async () => {
  const h = setup();
  await h.message('create', { url: 'https://example.test/file.rar' });
  await assert.rejects(h.message('accept', { conflictPolicy: 'replace' }), /Konfirmasi/);
  await assert.rejects(h.message('accept', { conflictPolicy: 'replace', replaceConfirmed: 'yes' }), /Konfirmasi/);
  assert.equal(h.calls.length, 0);
});
test('manual approval does not require capture permission or change global off', async () => {
  const h = setup({ granted: false, allowed: false, initial: { autoCapture: false } });
  await h.open('https://cdn.example.test/a.zip', undefined, 'https://example.test/files');
  assert.equal(h.data.autoCapture, false);
  assert.equal(h.calls.length, 1);
  const params = new URLSearchParams(new URL(h.calls[0].popup.url).hash.slice(1));
  assert.equal(params.get('link'), 'https://cdn.example.test/a.zip');
  assert.equal(params.get('referrer'), 'https://example.test/files');
  assert.match(params.get('token'), /^[a-f0-9-]{36}$/);
});
test('manual approval rejects unsafe destinations and drops unsafe referrers', async () => {
  const h = setup();
  for (const url of ['file:///secret', 'blob:https://example.test/id', 'https://user:secret@example.test/a.zip']) await assert.rejects(h.open(url));
  assert.equal(h.calls.length, 0);
  await h.open('https://example.test/a.zip', undefined, 'https://user:secret@example.test/files');
  const params = new URLSearchParams(new URL(h.calls[0].popup.url).hash.slice(1));
  assert.equal(params.get('referrer'), '');
});
test('site registration needs granted permission and exact popup sender', async () => {
  const h = setup({ granted: false });
  await assert.rejects(h.message('enable', { origin: 'https://example.test' }));
  await assert.rejects(h.message('enable', { origin: 'https://example.test' }, { url: 'chrome-extension://rdlm/popup.html' }), /Izin/);
  const allowed = setup();
  await allowed.message('enable', { origin: 'https://example.test' }, { url: 'chrome-extension://rdlm/popup.html' });
  assert.deepEqual(Array.from(allowed.calls[0][0].matches), ['https://example.test/*']);
});
test('site registration drops the port so content scripts match cPanel pages', async () => {
  const h = setup();
  await h.message('enable', { origin: 'https://panel.example.test:2083' }, { url: 'chrome-extension://rdlm/popup.html' });
  assert.deepEqual(Array.from(h.calls[0][0].matches), ['https://panel.example.test/*']);
  assert.equal(h.calls[1][0].world, 'MAIN');
  assert.equal(h.calls[1][0].runAt, 'document_start');
  assert.deepEqual(Array.from(h.calls[1][0].js), ['cpanel-download.js', 'download-frames.js', 'drive-download.js']);
});
test('cPanel early approval derives archive name from file query', async () => {
  const h = setup();
  await h.message('create', { url: 'https://panel.example.test:2083/cpsess123456/download?file=%2Fhome%2Fdemo%2Fapp.zip' });
  assert.equal(h.data[`early:${token}`].item.filename, 'app.zip');
});
test('Drive download endpoint is not offered as a filename or sent as an override', async () => {
  const h = setup();
  const reply = await h.message('create', { url: 'https://drive.usercontent.google.com/download?id=fixture&export=download' });
  assert.equal(reply.item.filename, '');
  await h.message('accept', { name: reply.item.filename });
  assert.equal(h.calls[0][2], undefined);
});
test('expiry and cancel prevent later native delivery', async () => {
  const h = setup();
  await h.message('create', { url: 'https://example.test/file.rar' });
  await h.message('cancel');
  await assert.rejects(h.message('accept'));
  await assert.rejects(h.message('chrome'));
  h.data[`early:${token}`].expires = 0;
  await assert.rejects(h.message('get'), /berakhir/);
  assert.equal(h.calls.length, 0);
});
