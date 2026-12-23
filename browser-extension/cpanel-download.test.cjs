const { test } = require('node:test');
const assert = require('node:assert/strict');
const vm = require('node:vm');
const fs = require('node:fs');
const page = 'https://panel.example.test:2083/cpsess123456/frontend/jupiter/filemanager/index.html';
async function setup(options = {}) {
  const opened = [], messages = [], navigation = [];
  const listeners = {};
  const location = { href: options.page || page, origin: new URL(options.page || page).origin, assign(url) { navigation.push(url); } };
  const window = {
    open(...args) { opened.push(args); return 'ORIGINAL'; },
    addEventListener(type, fn) { listeners[type] = fn; },
    postMessage(data, origin) { messages.push(data); listeners.message?.({ source: window, origin, data }); },
  };
  class HTMLIFrameElement {
    constructor() { this.name = ''; this.style = {}; this.value = ''; }
    get src() { return this.value; }
    set src(value) { this.value = String(value); }
  }
  const document = { documentElement: { hasAttribute: () => options.allowed !== false }, body: { appendChild() {} }, createElement() { return new HTMLIFrameElement(); } };
  const common = { URL, location, window, document, HTMLIFrameElement, navigator: { userActivation: { isActive: options.active !== false } } };
  vm.runInNewContext(fs.readFileSync(__dirname + '/direct-links.js', 'utf8'), {
    ...common, setInterval() {}, URLSearchParams, HTMLAnchorElement: class {}, crypto: require('node:crypto').webcrypto,
     document: { documentElement: {removeAttribute() {}, toggleAttribute() {}}, addEventListener() {} }, chrome: { storage: {onChanged: {addListener() {}}}, runtime: { sendMessage(message) {
       if (message.action === 'settings:allowed') return {then(fn) {fn({ok:true,enabled:options.allowed !== false});}};
       const query = new URLSearchParams({ link: message.url, name: message.name, referrer: location.href });
       navigation.push(`chrome-extension://rdlm/confirm.html#${query}`);
       return Promise.resolve({ ok: true });
     } } },
  });
  vm.runInNewContext(fs.readFileSync(__dirname + '/cpanel-download.js', 'utf8'), common);
  await new Promise(resolve => setImmediate(resolve));
  return { window, opened, messages, navigation, listeners, document };
}
test('cPanel downloadFile hidden iframe reaches approval before src navigation', async () => {
  const h = await setup();
  const frame = h.document.createElement('iframe');
  frame.name = 'download_box_0.123';
  frame.style.display = 'none';
  h.document.body.appendChild(frame);
  frame.src = '/cpsess123456/download?skipencode=1&file=%2Fhome%2Fdemo%2Fapp.zip';
  assert.equal(frame.src, '', 'Chrome download navigation must not start');
  assert.equal(h.navigation.length, 1);
  assert.equal(new URLSearchParams(new URL(h.navigation[0]).hash.slice(1)).get('link'),
    'https://panel.example.test:2083/cpsess123456/download?skipencode=1&file=%2Fhome%2Fdemo%2Fapp.zip');
});
test('unrelated iframe navigation and inactive gestures remain unchanged', async () => {
  for (const options of [{}, { active: false }]) {
    for (const [name, display, url] of [
      ['help', 'none', '/help'],
      ['download_box_1', 'none', '/cpsess999/download?file=app.zip'],
      ['download_box_1', 'none', 'https://other.test/cpsess123456/download?file=app.zip'],
      ['ordinary', 'none', '/cpsess123456/download?file=app.zip'],
      ['download_box_1', 'block', '/cpsess123456/download?file=app.zip'],
      ...(options.active === false ? [['download_box_1', 'none', '/cpsess123456/download?file=app.zip']] : []),
    ]) {
      const h = await setup(options), frame = h.document.createElement('iframe');
      frame.name = name;
      frame.style.display = display;
      frame.src = url;
      assert.equal(frame.src, url);
      assert.equal(h.navigation.length, 0);
    }
  }
});
test('cPanel window.open reaches approval without creating a browser download window', async () => {
  const h = await setup();
  assert.equal(h.window.open('/cpsess123456/download?file=%2Fhome%2Fdemo%2Fapp.zip', '_blank'), null);
  assert.equal(h.opened.length, 0);
  assert.equal(h.navigation.length, 1);
  const params = new URLSearchParams(new URL(h.navigation[0]).hash.slice(1));
  assert.equal(params.get('link'), 'https://panel.example.test:2083/cpsess123456/download?file=%2Fhome%2Fdemo%2Fapp.zip');
  assert.equal(params.get('referrer'), page);
});
test('unrelated opens, different sessions, hosts and inactive gestures keep original behavior', async () => {
  for (const value of ['/help', '/cpsess999/download?file=app.zip', '/cpsess123456/download',
    'https://other.test:2083/cpsess123456/download?file=app.zip', 'javascript:alert(1)']) {
    const h = await setup();
    assert.equal(h.window.open(value, '_blank'), 'ORIGINAL');
    assert.equal(h.navigation.length, 0);
  }
  for (const options of [{ active: false }, { page: 'https://panel.example.test:2083/ordinary-page' }]) {
    const h = await setup(options);
    assert.equal(h.window.open('/cpsess123456/download?file=app.zip'), 'ORIGINAL');
  }
});
test('forged bridge messages cannot escape the current cPanel download session', async () => {
  const h = await setup();
  for (const event of [
    { source: {}, origin: new URL(page).origin, data: { type: 'rdlm:cpanel-download', url: '/cpsess123456/download?file=app.zip' } },
    { source: h.window, origin: 'https://other.test', data: { type: 'rdlm:cpanel-download', url: '/cpsess123456/download?file=app.zip' } },
    { source: h.window, origin: new URL(page).origin, data: { type: 'rdlm:cpanel-download', url: 'https://other.test/file.zip' } },
  ]) h.listeners.message(event);
  assert.equal(h.navigation.length, 0);
});
test('cPanel session download interception does not depend on frontend theme', async () => {
  for (const frontend of ['meridian/index.html?view=files#/files', 'custom_theme/files/index.html']) {
    const h = await setup({ page: `https://panel.example.test:2083/cpsess123456/frontend/${frontend}` });
    assert.equal(h.window.open('/cpsess123456/download?file=app.zip'), null);
    assert.equal(h.opened.length, 0);
    assert.equal(h.navigation.length, 1, 'bridge must accept the same session independently of theme');
    const frame = h.document.createElement('iframe');
    frame.name = 'download_box_1';
    frame.style.display = 'none';
    frame.src = '/cpsess123456/download?file=second.zip';
    assert.equal(frame.src, '');
    assert.equal(h.navigation.length, 2);
  }
});
test('theme-independent capture preserves opt-out and session boundaries', async () => {
  const meridian = 'https://panel.example.test:2083/cpsess123456/frontend/meridian/index.html#/files';
  for (const options of [{ page: meridian, allowed: false }, { page: meridian, active: false },
    { page: meridian.replace('https:', 'http:') },
    { page: 'https://panel.example.test:2083/cpsess123456/ordinary/index.html' }]) {
    const h = await setup(options);
    assert.equal(h.window.open('/cpsess123456/download?file=app.zip'), 'ORIGINAL');
    assert.equal(h.navigation.length, 0);
  }
});
