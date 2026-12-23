const { test } = require('node:test');
const assert = require('node:assert/strict');
const vm = require('node:vm');
const fs = require('node:fs');
async function click(options = {}) {
  let handler;
  const navigation = [];
  class Anchor {}
  const anchor = Object.assign(new Anchor(), { href: 'https://example.test/archive.rar', download: 'archive.rar', target: '', hasAttribute: () => true }, options.anchor);
  const event = { isTrusted: true, defaultPrevented: false, button: 0, composedPath: () => [anchor], preventDefault() { this.defaultPrevented = true; }, stopImmediatePropagation() {}, ...options.event };
  vm.runInNewContext(fs.readFileSync(__dirname + '/direct-links.js', 'utf8'), {
    URL, URLSearchParams, setInterval() {}, HTMLAnchorElement: Anchor, navigator: { userActivation: { isActive: options.active === true } }, crypto: { randomUUID: () => '12345678-1234-1234-1234-123456789abc' },
    window: { addEventListener() {} },
    document: { documentElement: { removeAttribute() {}, toggleAttribute() {} }, addEventListener(name, fn) { if (name === 'click') handler = fn; } }, location: { origin: 'https://example.test', href: 'https://example.test/files', assign(url) { navigation.push(url); } },
    chrome: { storage: { onChanged: { addListener() {} } }, runtime: { async sendMessage(message) { if (message.action === 'settings:allowed') return {ok:true,enabled:options.allowed !== false}; navigation.push(message); return { ok: true }; } } },
  });
  await new Promise(resolve => setImmediate(resolve));
  handler(event);
  return { event, navigation };
}
test('trusted download link opens approval before original navigation', async () => {
  const result = await click();
  assert.equal(result.event.defaultPrevented, true);
  assert.equal(result.navigation[0].action, 'early:open');
  assert.equal(result.navigation[0].name, 'archive.rar');
});
test('ordinary links, scripts, unsafe URLs and modified clicks remain untouched', async () => {
  for (const options of [
    { anchor: { href: 'https://example.test/about', hasAttribute: () => false } }, { anchor: { href: 'blob:https://example.test/id' } },
    { anchor: { target: 'named-frame' } }, { event: { isTrusted: false } }, { event: { ctrlKey: true } },
    { event: { shiftKey: true } }, { event: { button: 1 } }, { event: { defaultPrevented: true } },
    { allowed: false },
  ]) assert.equal((await click(options)).navigation.length, 0);
});
test('file links without download attribute and cross-host blank targets request approval', async () => {
  for (const href of ['https://example.test/archive.zip', 'https://cdn.other.test/report.pdf?signature=fixture']) {
    const h = await click({ anchor: { href, hasAttribute: () => false, target: '_blank' } });
    assert.equal(h.event.defaultPrevented, true);
    assert.equal(h.navigation[0].url, href);
  }
});
test('user-activated programmatic HTTP download links reach approval before navigation', async () => {
  const h = await click({ active: true, event: { isTrusted: false }, anchor: { href: 'https://example.test/export?id=fixture' } });
  assert.equal(h.event.defaultPrevented, true);
  assert.equal(h.navigation.length, 1);
  assert.equal(h.navigation[0].url, 'https://example.test/export?id=fixture');
});
test('programmatic capture requires explicit download, activation, safe URL and enabled site', async () => {
  for (const options of [
    { active: false }, { allowed: false },
    { anchor: { hasAttribute: () => false } },
    { anchor: { href: 'blob:https://example.test/id' } },
    { anchor: { href: 'https://user:password@example.test/file.zip' } },
    { anchor: { target: 'named-frame' } },
    { event: { defaultPrevented: true } }, { event: { ctrlKey: true } },
  ]) {
    const h = await click({ active: true, ...options, event: { isTrusted: false, ...options.event } });
    assert.equal(h.navigation.length, 0);
    assert.equal(h.event.defaultPrevented, options.event?.defaultPrevented === true);
  }
});
test('stale eligibility response cannot re-enable capture after newer disabled response', async () => {
  const pending = [];
  let changed;
  let marked = false;
  vm.runInNewContext(fs.readFileSync(__dirname + '/direct-links.js', 'utf8'), {
    URL, HTMLAnchorElement: class {}, location:{href:'https://example.test/files'},
    window:{addEventListener() {}},
    document:{documentElement:{removeAttribute(){marked=false;},toggleAttribute(_name,enabled){marked=enabled;}},addEventListener(){}},
    chrome:{storage:{onChanged:{addListener(fn){changed=fn;}}},runtime:{sendMessage(){return new Promise(resolve=>pending.push(resolve));}}}
  });
  changed({autoCapture:{newValue:false}}, 'local');
  assert.equal(pending.length, 2);
  pending[1]({ok:true,enabled:false});
  await new Promise(resolve=>setImmediate(resolve));
  pending[0]({ok:true,enabled:true});
  await new Promise(resolve=>setImmediate(resolve));
  assert.equal(marked, false);
  changed({'capture:7':{newValue:{phase:'approval'}}}, 'local');
  assert.equal(pending.length, 2, 'unrelated approval writes must not refresh eligibility');
});
