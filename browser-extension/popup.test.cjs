const { test } = require('node:test');
const assert = require('node:assert/strict');
const vm = require('node:vm');
const fs = require('node:fs');

function setup(tab = {}, connected = true, options = {}) {
  let enabled = false;
  let granted = false;
  let excludedSites = [];
  const nodes = new Map();
  for (const key of ['#global-capture', '#global-status', '#grant-capture', '#status', '#site-capture', '#site-status', '#add', '#url', '#manual-form', '#settings', '#check-connection', '#connection-status', '#connection-detail', '.connection-state']) {
    nodes.set(key, { value: '', textContent: '', dataset: {}, attributes: {}, listeners: {},
      setAttribute(name, value) { this.attributes[name] = value; }, removeAttribute(name) { delete this.attributes[name]; }, focus() { this.focused = true; },
      addEventListener(event, fn) { this.listeners[event] = fn; } });
  }
  const opened = [], messages = [], permissionRequests = [];
  const context = vm.createContext({ URL, setTimeout() {}, clearTimeout() {}, setInterval() {}, document: { querySelector: key => nodes.get(key) }, chrome: {
    runtime: { id: 'rdlm-test', async sendMessage(message) {
      messages.push(message);
       if (message.action === 'status') return connected ? { ok: true, connected: true } : { ok: false, error: 'Host tidak tersedia' };
       if (message.action === 'approval:open') return options.approvalReply || { ok: true, opened: true };
      if (message.action === 'settings:setGlobal') enabled = message.enabled;
      if (message.action === 'settings:setSite') excludedSites = message.enabled ? [] : ['https://example.test/*'];
      return { ok: true, enabled, excludedSites, globalPermission: granted };
    } },
    tabs: { async query() { return [tab]; }, async create(value) { opened.push(value.url); } },
   storage: { local: { async set() { throw Error('Popup must not reset preferences'); } } }, permissions: { async contains() { return granted; }, async request(request) { permissionRequests.push(request); granted = options.deny !== true; return granted; } },
  } });
  vm.runInContext(fs.readFileSync(__dirname + '/popup.js', 'utf8'), context);
  return { nodes, opened, messages, permissionRequests, submit: () => nodes.get('#manual-form').listeners.submit({ preventDefault() {} }),
    settle: () => new Promise(resolve => setImmediate(resolve)) };
}
test('missing or internal tab URL shows helpful text; connection is independent', async () => {
  for (const tab of [{}, { url: 'chrome://extensions/' }, { url: 'invalid' }]) {
    const h = setup(tab);
    await h.settle();
    assert.match(h.nodes.get('#site-status').textContent, /Buka situs HTTP\/HTTPS/);
    assert.equal(h.nodes.get('#site-capture').disabled, true);
    assert.equal(h.nodes.get('#connection-status').textContent, 'Terhubung ke RDM');
    await h.nodes.get('#settings').listeners.click();
    assert.deepEqual(h.opened, ['chrome://extensions/?id=rdlm-test']);
  }
});
test('failed RPC status never displays connected and can be checked again', async () => {
  const h = setup({ url: 'https://example.test' }, false);
  await h.settle();
  assert.equal(h.nodes.get('.connection-state').dataset.state, 'disconnected');
  assert.equal(h.nodes.get('#check-connection').disabled, false);
  await h.nodes.get('#check-connection').listeners.click();
  assert.deepEqual(h.messages.filter(message => message.action === 'status').map(m => m.wake), [true, true]);
  assert.doesNotMatch(h.nodes.get('#connection-detail').textContent, /Host tidak tersedia/);
});
test('popup preserves disabled global choice until explicit permission grant', async () => {
  const h = setup({url:'https://example.test/files'});
  await h.settle();
  assert.equal(h.nodes.get('#global-capture').checked, false);
  assert.equal(h.messages.some(message => message.action === 'settings:setGlobal'), false);
  await h.nodes.get('#grant-capture').listeners.click();
  assert.equal(h.nodes.get('#global-capture').checked, true);
  assert.equal(h.nodes.get('#grant-capture').hidden, true);
  h.nodes.get('#site-capture').checked = false;
  await h.nodes.get('#site-capture').listeners.change();
  assert.match(h.nodes.get('#site-status').textContent, /dikecualikan/);
  h.nodes.get('#global-capture').checked = false;
  await h.nodes.get('#global-capture').listeners.change();
  assert.equal(h.nodes.get('#global-capture').checked, false);
});
test('denied global permission leaves stored disabled preference unchanged', async () => {
  const h = setup({url:'https://example.test/files'}, true, {deny:true});
  await h.settle();
  h.nodes.get('#global-capture').checked = true;
  await h.nodes.get('#global-capture').listeners.change();
  assert.equal(h.nodes.get('#global-capture').checked, false);
  assert.equal(h.messages.some(message => message.action === 'settings:setGlobal'), false);
  assert.match(h.nodes.get('#status').textContent, /ditolak/);
});
test('manual HTTPS link opens approval even without cookie permission', async () => {
  const h = setup({ url: 'https://example.test/files' }, true, { deny: true });
  await h.settle();
  h.nodes.get('#url').value = 'https://cdn.example.test/private.zip';
  await h.submit();
  const request = h.messages.find(message => message.action === 'approval:open');
  assert.equal(request?.url, 'https://cdn.example.test/private.zip');
  assert.equal(request.useSession, undefined);
  assert.deepEqual(h.permissionRequests, []);
  assert.equal(h.messages.some(message => message.action === 'add'), false);
  assert.match(h.nodes.get('#status').textContent, /Persetujuan dibuka/);
});
test('manual URL validation focuses invalid field without opening or sending', async () => {
  const h = setup();
  await h.settle();
  for (const url of ['javascript:alert(1)', 'https://user:secret@example.test/a.zip', 'invalid']) {
    h.nodes.get('#url').value = url;
    await h.submit();
    assert.equal(h.nodes.get('#url').attributes['aria-invalid'], 'true');
    assert.equal(h.nodes.get('#url').focused, true);
  }
  assert.equal(h.messages.some(message => message.action === 'approval:open' || message.action === 'add'), false);
  h.nodes.get('#url').listeners.input();
  assert.equal(h.nodes.get('#url').attributes['aria-invalid'], undefined);
});
test('parallel manual submits open one approval until the response arrives', async () => {
  let resolve;
  const h = setup({}, true, { approvalReply: new Promise(done => { resolve = done; }) });
  await h.settle();
  h.nodes.get('#url').value = 'https://example.test/a.zip';
  const pending = h.submit();
  await h.submit();
  assert.equal(h.nodes.get('#add').disabled, true);
  assert.equal(h.messages.filter(message => message.action === 'approval:open').length, 1);
  resolve({ ok: true, opened: true });
  await pending;
  assert.equal(h.nodes.get('#add').disabled, false);
});
