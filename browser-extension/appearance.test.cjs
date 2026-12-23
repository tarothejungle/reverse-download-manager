const { test } = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const vm = require('node:vm');

test('appearance defaults to system, saves manual choice and follows storage changes', async () => {
  const root = { dataset: {} };
  const writes = [];
  let change, storageChange;
  const picker = { value: '', addEventListener(_event, handler) { change = handler; } };
  vm.runInNewContext(fs.readFileSync(__dirname + '/appearance.js', 'utf8'), {
    document: { documentElement: root, querySelector: () => picker },
    chrome: { storage: {
      local: { async get() { return {}; }, async set(value) { writes.push(value); } },
      onChanged: { addListener(handler) { storageChange = handler; } },
    } },
  });
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(root.dataset.theme, 'system');
  picker.value = 'dark';
  change();
  assert.equal(root.dataset.theme, 'dark');
  assert.equal(writes[0].appearance, 'dark');
  storageChange({ appearance: { newValue: 'light' } }, 'local');
  assert.equal(root.dataset.theme, 'light');
  storageChange({ appearance: { newValue: 'invalid' } }, 'local');
  assert.equal(root.dataset.theme, 'system');
});

test('clay layer owns the page surface and loads after legacy stylesheets', () => {
  const clay = fs.readFileSync(__dirname + '/clay.css', 'utf8');
  assert.match(clay, /body\{[^}]*background:var\(--canvas\);color:var\(--ink\)/);
  for (const [page, legacy] of [['confirm.html', 'confirm.css']]) {
    const html = fs.readFileSync(__dirname + '/' + page, 'utf8');
    const base = html.indexOf(legacy);
    const clayLink = html.indexOf('clay.css');
    assert.ok(base >= 0 && clayLink > base, `${page} loads clay.css after ${legacy}`);
  }
});

test('popup B fixes intrinsic width and keeps capture before manual actions', () => {
  const html = fs.readFileSync(__dirname + '/popup.html', 'utf8');
  const css = fs.readFileSync(__dirname + '/popup.css', 'utf8');
  assert.ok(html.indexOf('clay.css') < html.indexOf('popup.css'));
  assert.match(css, /html\{width:368px;min-width:368px\}/);
  assert.match(css, /max-width:none/);
  assert.ok(html.indexOf('id="site-capture"') < html.indexOf('id="url"'));
  assert.doesNotMatch(html, /Kirim tautan, lanjut bekerja/);
  assert.doesNotMatch(html, /id="(?:auto-capture|session|ping|extension-id|early-enable|early-disable)"/);
  for (const id of ['site-capture', 'appearance', 'url', 'add', 'status']) {
    assert.equal((html.match(new RegExp(`id="${id}"`, 'g')) || []).length, 1, id);
  }
});
