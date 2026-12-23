const { test } = require('node:test');
const assert = require('node:assert/strict');
const vm = require('node:vm');
const fs = require('node:fs');

function setup(initial = {}, origins = ['http://*/*', 'https://*/*']) {
  const data = structuredClone(initial), scripts = new Map(), events = {};
  let granted = origins;
  const event = name => ({ addListener(fn) { events[name] = fn; } });
  const context = vm.createContext({ URL, self:{addEventListener(){}}, hostPattern(link) {
    const url = new URL(link); return `${url.protocol}//${url.hostname}/*`;
  }, chrome: {
    runtime: { getURL: path => `chrome-extension://rdm/${path}`, onStartup: event('startup') },
    webRequest:{onBeforeRedirect:event('redirect')},tabs:{onRemoved:event('tabRemoved')},windows:{onRemoved:event('windowRemoved')},
    storage: { local: {
      async get(keys) { return Object.fromEntries((Array.isArray(keys) ? keys : [keys]).map(key => [key, structuredClone(data[key])])); },
      async set(values) { Object.assign(data, structuredClone(values)); }
    } },
    permissions: { onAdded: event('added'), onRemoved: event('removed'), async getAll() { return { origins: granted }; },
      async contains(request) { return request.origins.every(pattern => granted.includes(pattern) || granted.includes(`${new URL(pattern).protocol}//*/*`)); } },
    scripting: {
      async getRegisteredContentScripts({ ids }) { return [...scripts.values()].filter(script => ids.includes(script.id)); },
      async registerContentScripts(values) { for (const value of values) scripts.set(value.id, structuredClone(value)); },
      async updateContentScripts(values) { for (const value of values) scripts.set(value.id, structuredClone(value)); },
      async unregisterContentScripts({ ids }) { for (const id of ids) scripts.delete(id); }
    }
  } });
  vm.runInContext(fs.readFileSync(__dirname + '/attachment-capture.js', 'utf8'), context);
  vm.runInContext(fs.readFileSync(__dirname + '/capture-settings.js', 'utf8'), context);
  return { data, scripts, events, run: code => vm.runInContext(code, context),
    revoke() { granted = []; }, message(message, sender = { url: 'chrome-extension://rdm/popup.html' }) {
      context.message = message; context.sender = sender;
      return vm.runInContext('captureSettingsMessage(message, sender)', context);
    } };
}

test('fresh install initializes enabled without cookie permission or native calls', async () => {
  const h = setup();
  await h.run("initializeCaptureSettings({reason:'install'})");
  assert.equal(h.data.autoCapture, true);
  assert.equal(h.data.captureGlobalOffer, false);
  assert.equal(h.scripts.size, 2);
  assert.equal(h.scripts.get('rdm-direct-links').allFrames,true);
  assert.deepEqual(h.scripts.get('rdm-direct-links').js, ['media.js','direct-links.js']);
  assert.deepEqual(h.scripts.get('rdm-direct-links').matches, ['http://*/*', 'https://*/*']);
});
test('iframe reports require both origins and route only to the same tab top frame', async () => {
  const h=setup({captureExcludedSites:['https://blocked.test/*']});
  h.run('chrome.tabs.sendMessage = async (id,m,target) => globalThis.sent=[id,m.frame,target.frameId,m.player]');
  const sender={tab:{id:7,url:'https://site.test/page'},url:'https://player.test/embed',frameId:4};
  const message={action:'settings:mediaFrame',items:[]};
  for (const change of [{tab:{...sender.tab,incognito:true}},{tab:{...sender.tab,url:'https://blocked.test/'}},{url:'https://blocked.test/embed'},{frameId:0}]) {
    assert.equal((await h.message(message,{...sender,...change})).ok,false);
  }
  assert.equal(h.run('globalThis.sent'),undefined);
  assert.equal((await h.message(message,sender)).ok,true);
  assert.deepEqual([...h.run('sent')],[7,4,0,'https://player.test']);
});
test('migration offers global once and preserves disabled choice and exclusions through restart/update', async () => {
  const h = setup({autoCapture:false, captureExcludedSites:['https://private.test/*']});
  await h.run("initializeCaptureSettings({reason:'update'})");
  assert.equal(h.data.captureGlobalOffer, true);
  assert.equal(h.data.autoCapture, false);
  assert.equal(h.scripts.size, 0);
  await h.message({action:'settings:setGlobal',enabled:false});
  await h.run("initializeCaptureSettings({reason:'update'})");
  await h.events.startup();
  assert.equal(h.data.captureGlobalOffer, false);
  assert.equal(h.data.autoCapture, false);
  assert.deepEqual(h.data.captureExcludedSites, ['https://private.test/*']);
});
test('site exception controls both registrations and runtime eligibility, persists across re-enable', async () => {
  const h = setup();
  await h.message({action:'settings:setSite',origin:'https://private.test:2083',enabled:false});
  assert.equal(await h.run("captureAllowed('https://private.test:2083/archive.zip')"), false);
  assert.equal(await h.run("captureAllowed('https://public.test/archive.zip')"), true);
  for (const script of h.scripts.values()) assert.deepEqual(script.excludeMatches, ['https://private.test/*']);
  await h.message({action:'settings:setGlobal',enabled:false});
  assert.equal(h.scripts.size, 0);
  await h.message({action:'settings:setGlobal',enabled:true});
  assert.equal(await h.run("captureAllowed('https://private.test/archive.zip')"), false);
});
test('revoked permission disables eligibility and unregisters scripts without changing preference', async () => {
  const h = setup({autoCapture:true});
  await h.run('refreshCaptureScripts()');
  h.revoke();
  h.events.removed();
  await h.run('captureSettingsQueue');
  assert.equal(h.scripts.size, 0);
  assert.equal(h.data.autoCapture, true);
  assert.equal(await h.run("captureAllowed('https://public.test/file.zip')"), false);
  assert.equal((await h.message({action:'settings:get'})).globalPermission, false);
});
test('website and confirmation pages cannot mutate capture preferences', async () => {
  const h = setup();
  for (const url of ['https://example.test', 'chrome-extension://rdm/confirm.html']) {
    await assert.rejects(h.message({action:'settings:setGlobal',enabled:false},{url,tab:{id:1},frameId:0}), /Popup/);
  }
  assert.equal(h.data.autoCapture, undefined);
  await assert.rejects(h.message({action:'settings:allowed'},{url:'https://example.test',tab:{id:1},frameId:1}), /Tab sumber/);
});
test('enabling global without consent fails without changing disabled preference', async () => {
  const h = setup({autoCapture:false}, []);
  await assert.rejects(h.message({action:'settings:setGlobal',enabled:true}), /Izin semua situs/);
  assert.equal(h.data.autoCapture, false);
});
test('legacy broad session permission does not silently activate global capture', async () => {
  const h = setup({autoCapture:true});
  await h.run("initializeCaptureSettings({reason:'update'})");
  assert.equal(h.data.captureScope, 'sites');
  assert.equal(h.scripts.size, 0);
  assert.equal(await h.run("captureAllowed('https://public.test/file.zip')"), false);
  await h.message({action:'settings:setSite',origin:'https://private.test',enabled:true});
  assert.equal(await h.run("captureAllowed('https://private.test/file.zip')"), true);
  assert.equal(await h.run("captureAllowed('https://public.test/file.zip')"), false);
  await h.message({action:'settings:setGlobal',enabled:true});
  assert.equal(h.data.captureScope, 'global');
  assert.equal(await h.run("captureAllowed('https://public.test/file.zip')"), true);
});
test('migration preserves registered legacy sites without broadening scope', async () => {
  const h = setup({autoCapture:true});
  h.scripts.set('rdlm-direct-links', {id:'rdlm-direct-links',matches:['https://private.test/*']});
  await h.run("initializeCaptureSettings({reason:'update'})");
  assert.deepEqual(h.data.captureSitePatterns, ['https://private.test/*']);
  assert.deepEqual([...h.scripts.keys()], ['rdm-direct-links', 'rdm-cpanel-download']);
  assert.equal(await h.run("captureAllowed('https://private.test/file.zip')"), true);
  assert.equal(await h.run("captureAllowed('https://public.test/file.zip')"), false);
});
test('draft version without scope migrates conservatively and keeps disabled preference', async () => {
  const h = setup({captureSettingsVersion:1,autoCapture:false});
  await h.run('initializeCaptureSettings()');
  assert.equal(h.data.captureScope, 'sites');
  assert.equal(h.data.captureGlobalOffer, true);
  assert.equal(h.data.autoCapture, false);
  assert.equal(h.scripts.size, 0);
});
test('parallel site changes keep both exclusions and registrations in sync', async () => {
  const h = setup({captureSettingsVersion:1,captureScope:'global',autoCapture:true});
  await Promise.all(['one','two','three'].map(site => h.message({action:'settings:setSite',origin:`https://${site}.test`,enabled:false})));
  const expected = ['https://one.test/*','https://two.test/*','https://three.test/*'];
  assert.deepEqual(h.data.captureExcludedSites, expected);
  for (const script of h.scripts.values()) assert.deepEqual(script.excludeMatches, expected);
});
test('failed queued mutation does not block next valid setting', async () => {
  const h = setup();
  const results = await Promise.allSettled([
    h.message({action:'settings:setSite',origin:'file:///invalid',enabled:true}),
    h.message({action:'settings:setGlobal',enabled:false})
  ]);
  assert.equal(results[0].status, 'rejected');
  assert.equal(results[1].status, 'fulfilled');
  assert.equal(h.data.autoCapture, false);
  assert.equal(h.scripts.size, 0);
});
