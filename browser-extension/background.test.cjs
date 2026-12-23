// Run with node --test browser-extension/background.test.cjs.
const { test } = require('node:test');
const assert = require('node:assert/strict');
const vm = require('node:vm');
const fs = require('node:fs');

function harness(options = {}) {
  const sent = [];
  const actions = [];
  const approvals = [], badges = [], titles = [];
  let listener;
  let contextClick;
  let reads = 0;
  const noop = { addListener() {} };
  const context = vm.createContext({ URL, importScripts() {}, crypto: require('node:crypto').webcrypto,
    async openLinkApproval(url, name, referrer) {
      if (options.approvalFails) throw Error('Persetujuan gagal dibuka');
      approvals.push({ url, name, referrer });
      return { ok: true, opened: true };
    }, chrome: {
    runtime: { id: 'rdm-test', getURL: path => `chrome-extension://rdm-test/${path}`, onInstalled: noop, onMessage: { addListener(fn) { listener = fn; } }, sendNativeMessage: async (_, message) => {
      actions.push(message.content.action);
      sent.push(JSON.parse(message.content.payload)); return options.nativeReply || { content: { isError: false } };
    } },
    permissions: { contains: async request => { options.permissionRequests?.push(request); return options.granted !== false; } },
    cookies: { getAll: async request => { reads++; options.cookieRequests?.push(request); return options.cookies || [{ name: 'SID', value: 'TEST_SESSION', secure: true }]; } },
    contextMenus: { onClicked: { addListener(fn) { contextClick = fn; } } },
    action: { async setBadgeText(value) { badges.push(value.text); }, async setBadgeBackgroundColor() {}, async setTitle(value) { titles.push(value.title); } },
  } });
  vm.runInContext(fs.readFileSync(__dirname + '/session-policy.js', 'utf8'), context);
  vm.runInContext(fs.readFileSync(__dirname + '/background.js', 'utf8'), context);
  return { sent, actions, approvals, badges, titles, contextClick: (info, tab) => contextClick(info, tab),
    message: (message, sender) => new Promise(resolve => listener(message, sender, resolve)), reads: () => reads, run: code => vm.runInContext(code, context) };
}

test('video review sends only the selected page, never cookies or an automatic transfer', async () => {
  const h = harness();
  const info = { menuItemId: 'rdm-video', pageUrl: 'https://example.org/watch?v=1#fragment' };
  await h.contextClick(info, { incognito: true });
  await h.contextClick({ ...info, linkUrl: 'file:///private' }, {});
  assert.equal(h.sent.length, 0);
  await h.contextClick(info, {});
  assert.deepEqual(h.sent, [{ items: [{ type: 'videoReview', link: 'https://example.org/watch?v=1', headers: {} }], options: { silentStart: true } }]);
  assert.equal(h.reads(), 0);
});

test('YouTube SPA checks current tab and rejects stale video requests', async () => {
  const h = harness();
  const video = 'jNQXAC9IVRw';
  const sender = {id:'rdm-test', url:'https://www.youtube.com/', frameId:0, tab:{url:`https://www.youtube.com/watch?v=${video}`}};
  await h.message({action:'videoChoices',payload:{video}},sender);
  sender.tab.url = 'https://www.youtube.com/watch?v=abcdefghijk';
  assert.equal((await h.message({action:'videoChoices',payload:{video}},sender)).error,'navigation');
  assert.deepEqual(h.actions,['videoChoices']);
  sender.tab.url = `https://www.youtube.com/shorts/${video}`;
  await h.message({action:'videoChoices',payload:{video}},sender);
  assert.deepEqual(h.actions,['videoChoices','videoChoices']);
  sender.tab.url = 'https://www.youtube.com/shorts/abcdefghijk';
  assert.equal((await h.message({action:'videoChoices',payload:{video}},sender)).error,'navigation');
  sender.tab.url = 'https://www.youtube.com/feed/subscriptions';
  assert.equal((await h.message({action:'videoChoices',payload:{}},sender)).error,'navigation');
});

test('YouTube panel attaches to the Shorts player below its own controls', () => {
  const el = () => ({style:{},append(){},setAttribute(){},addEventListener(){}});
  let selector, host;
  const player = {querySelector:()=>true,append(node){host=node}};
  const document = {querySelector(value){selector=value;return player},addEventListener(){},createElement:()=>({...el(),attachShadow(){return {...el(),host:this}}})};
  vm.runInNewContext(fs.readFileSync(__dirname+'/youtube.js','utf8'),{document,chrome:{extension:{}},URL,window:{addEventListener(){}},location:new URL('https://www.youtube.com/shorts/jNQXAC9IVRw')});
  assert.equal(selector,'#shorts-player');
  assert.equal(host.style.top,'72px');
});

test('YouTube panel retries only the probe and groups equivalent streams', async () => {
  const el = () => ({children:[],append(...nodes){this.children.push(...nodes)},setAttribute(){},replaceChildren(){this.children=[]},addEventListener(){},focus(){},isConnected:true});
  let root, probes=0, queued=0;
  const document = {querySelector:()=>({querySelector:()=>true,append(){}}),addEventListener(){},createElement:()=>({...el(),attachShadow(){return root={...el(),host:this}}})};
  const choices = ['270','137','399','616'].map((id,i)=>({id,ext:'mkv',height:1080,audio:false,fps:i===2?60:30,hdr:i===3,direct:i===1}));
  const chrome = {extension:{},runtime:{async sendMessage({action,payload}){
    if(action==='videoChoices') return ++probes===1 ? {error:'navigation'} : {choices};
    queued++; assert.equal(payload.id,'137'); return {queued:1};
  }}};
  vm.runInNewContext(fs.readFileSync(__dirname+'/youtube.js','utf8'),{document,chrome,URL,window:{addEventListener(){}},location:new URL('https://www.youtube.com/watch?v=jNQXAC9IVRw'),setTimeout:fn=>fn()});
  const [,bar,panel]=root.children;
  bar.children[0].onclick({isTrusted:true});
  await new Promise(setImmediate);
  assert.equal(probes,2);
  assert.equal(panel.children.filter(b=>b.textContent.includes('1080p')).length,3);
  panel.children[1].onclick({isTrusted:true});
  assert.equal(queued,1);
});

test('YouTube panel accepts only matching public top-level requests without cookies', async () => {
  const h = harness();
  const video = 'jNQXAC9IVRw';
  const sender = {id:'rdm-test', url:`https://www.youtube.com/watch?v=${video}&list=private`, frameId:0, tab:{}};
  const payload = {video};
  for (const change of [{frameId:1}, {tab:{incognito:true}}, {url:'https://www.youtube.com.example/watch?v='+video}, {url:sender.url+'2', id:'other'}, {url:sender.url.replace(video,'abcdefghijk')}]) {
    void h.message({action:'queueVideo', payload}, {...sender,...change});
  }
  await h.message({action:'videoChoices',payload},sender);
  assert.deepEqual(h.sent,[{video}]);
  await h.message({action:'queueVideo',payload:{video,id:':mp3',ext:'mp3',title:'Test'}},sender);
  assert.deepEqual(h.actions,['videoChoices','queueVideo']);
  assert.equal(h.reads(),0);
  assert.equal(fs.readFileSync(__dirname+'/youtube.js','utf8'),fs.readFileSync(__dirname+'/../firefox-extension/youtube.js','utf8'));
});

test('approved media carries only player origin and browser UA, cookies scoped to CDN', async () => {
  const cookieRequests=[];
  const h=harness({cookieRequests});
  await h.run(`globalThis.navigator={userAgent:'Fixture UA'}; globalThis.captureAllowed=async () => true`);
  const call=`add('https://cdn.test/file',true,undefined,'reject','https://player.test/watch?token=PRIVATE',undefined,true)`;
  await h.run(call);
  assert.equal(cookieRequests[0].url,'https://cdn.test/file');
  assert.deepEqual(h.sent[0].items[0].headers,{Referer:'https://player.test/','User-Agent':'Fixture UA',Cookie:'SID=TEST_SESSION'});
  await h.run('globalThis.captureAllowed=async () => false');
  await h.run(call);
  assert.equal(h.sent[1].items[0].headers.Referer,undefined);
  await h.run(call.replace(',true,',',false,'));
  assert.deepEqual(h.sent[2].items[0].headers,{});
});
test('plain sends never read cookies', async () => {
  const h = harness();
  await h.run("add('https://drive.usercontent.google.com/download?id=test')");
  assert.equal(h.reads(), 0);
  assert.deepEqual(h.sent[0].items[0].headers, {});
});
test('session rejects insecure and credential-bearing URLs', async () => {
  const h = harness();
  for (const url of ['http://example.com/file', 'http://drive.google.com/file', 'https://user:pass@example.com/file']) {
    await assert.rejects(h.run(`add(${JSON.stringify(url)}, true)`));
  }
  assert.equal(h.reads(), 0);
});

test('HTTP loopback session requires consent and sends exact URL cookies', async () => {
  for (const host of ['localhost', '127.0.0.1', '127.42.3.4', '[::1]']) {
    const h = harness();
    await h.run(`add('http://${host}:8002/file', true)`);
    assert.equal(h.reads(), 1);
    assert.equal(h.sent[0].items[0].headers.Cookie, 'SID=TEST_SESSION');
    const denied = harness({ granted: false });
    await assert.rejects(denied.run(`add('http://${host}:8002/file', true)`), /Izin sesi/);
    assert.equal(denied.reads(), 0);
    assert.equal(denied.sent.length, 0);
  }
});

test('HTTP public, LAN and lookalike hosts never receive browser sessions', async () => {
  for (const host of ['localhost.evil.test', 'evil-localhost', '192.168.1.2', '128.0.0.1', '[::ffff:7f00:1]']) {
    const h = harness();
    await assert.rejects(h.run(`add('http://${host}/file', true)`));
    assert.equal(h.reads(), 0);
    assert.equal(h.sent.length, 0);
  }
});
test('explicit browser session supports non-Google HTTPS download host', async () => {
  const h = harness();
  await h.run("add('https://files.example.test/private/app.zip', true)");
  assert.equal(h.reads(), 1);
  assert.equal(h.sent[0].items[0].headers.Cookie, 'SID=TEST_SESSION');
});
test('explicit session passed only in native download headers', async () => {
  const h = harness();
  await h.run("add('https://drive.usercontent.google.com/download?id=test', true)");
  assert.equal(h.reads(), 1);
  assert.equal(h.sent[0].items[0].headers.Cookie, 'SID=TEST_SESSION');
});
test('missing host consent prevents cookie read and native send', async () => {
  const h = harness({ granted: false });
  await assert.rejects(h.run("add('https://files.example.test/private.zip', true)"), /Izin sesi/);
  assert.equal(h.reads(), 0);
  assert.equal(h.sent.length, 0);
});
test('session lookup uses exact file URL and excludes partitioned cookies', async () => {
  const cookieRequests = [], permissionRequests = [];
  const h = harness({ cookieRequests, permissionRequests, cookies: [
    { name: 'SID', value: 'ALLOWED' },
    { name: 'PARTITIONED', value: 'EXCLUDED', partitionKey: { topLevelSite: 'https://other.test' } },
  ] });
  await h.run("add('https://files.example.test/private/app.zip?token=test', true)");
  assert.equal(cookieRequests[0].url, 'https://files.example.test/private/app.zip?token=test');
  assert.deepEqual(Array.from(permissionRequests[0].origins), ['https://files.example.test/*']);
  assert.equal(h.sent[0].items[0].headers.Cookie, 'SID=ALLOWED');
});
test('cPanel download retains port and session path with consented same-origin Referer', async () => {
  const permissionRequests = [];
  const h = harness({ permissionRequests });
  await h.run("add('https://panel.example.test:2083/cpsess123456/download?skipencode=1&file=%2Fhome%2Fdemo%2Fapp.zip', true, 'app.zip', 'numbered', 'https://panel.example.test:2083/cpsess123456/frontend/jupiter/filemanager/index.html')");
  const item = h.sent[0].items[0];
  assert.equal(new URL(item.link).port, '2083');
  assert.equal(new URL(item.link).pathname, '/cpsess123456/download');
  assert.deepEqual(Array.from(permissionRequests[0].origins), ['https://panel.example.test/*'], 'host consent must be port-less so the cookies API matches');
  assert.equal(item.headers.Cookie, 'SID=TEST_SESSION');
  assert.equal(item.headers.Referer, 'https://panel.example.test:2083/cpsess123456/frontend/jupiter/filemanager/index.html');
});
test('public HTTPS without cookies still reaches native delivery', async () => {
  const h = harness({ cookies: [] });
  await h.run("add('https://panel.example.test:2083/cpsess123456/download', true)");
  assert.equal(h.sent.length, 1);
  assert.equal(h.sent[0].items[0].headers.Cookie, undefined);
});
test('Referer is never forwarded without session consent or across origins', async () => {
  const h = harness();
  await h.run("add('https://panel.example.test:2083/download', false, 'app.zip', 'numbered', 'https://panel.example.test:2083/private')");
  await h.run("add('https://panel.example.test:2083/download', true, 'app.zip', 'numbered', 'https://other.test/private')");
  for (const payload of h.sent) assert.equal(payload.items[0].headers.Referer, undefined);
});
test('custom absolute folder reaches native options; empty folder keeps app default', async () => {
  const h = harness();
  await h.run("add('https://example.test/a.zip', false, undefined, 'numbered', undefined, 'D:\\\\Arsip')");
  assert.equal(h.sent[0].options.folder, 'D:\\Arsip');
  assert.equal(h.actions[0], 'addWithFolder', 'old native hosts must reject instead of ignoring custom folder');
  await h.run("add('https://example.test/a.zip', false, undefined, 'numbered', undefined, '')");
  assert.equal(h.sent[1].options.folder, undefined);
  for (const folder of ['relative/path', 'D:relative', 'D:\\bad\npath', 7]) {
    await assert.rejects(h.run(`add('https://example.test/a.zip', false, undefined, 'numbered', undefined, ${JSON.stringify(folder)})`), error => error.preSend === true);
  }
  assert.equal(h.sent.length, 2);
});
test('status checks app payload and blocks content scripts from native dialog', async () => {
  const sender = { id: 'rdm-test', url: 'chrome-extension://rdm-test/popup.html' };
  const h = harness({ nativeReply: { content: { payload: JSON.stringify({ connected: true, defaultFolder: 'D:\\Downloads' }) } } });
  const reply = await h.message({ action: 'status' }, sender);
  assert.equal(reply.connected, true);
  assert.equal(reply.defaultFolder, 'D:\\Downloads');
  const denied = await h.message({ action: 'chooseFolder' }, { ...sender, url: 'https://example.test' });
  assert.equal(denied.ok, false);
  assert.equal(h.sent.length, 1);
  await h.message({ action: 'status', wake: true }, sender);
  await h.message({ action: 'status', wake: true }, { ...sender, url: 'chrome-extension://rdm-test/confirm.html' });
  assert.deepEqual(h.actions, ['status', 'connect', 'status']);
  const legacy = harness({ nativeReply: { content: { payload: 'true' } } });
  assert.equal((await legacy.message({ action: 'status' }, sender)).ok, false);
});
test('legacy popup add opens approval without reading cookies or sending native', async () => {
  const h = harness();
  const reply = await h.message({ action: 'add', url: 'https://example.test/private.zip', useSession: true,
    referrer: 'https://example.test/files' }, { id: 'rdm-test', url: 'chrome-extension://rdm-test/popup.html' });
  assert.equal(h.sent.length, 0);
  assert.equal(h.reads(), 0);
  assert.equal(reply.opened, true);
  assert.equal(h.approvals[0].url, 'https://example.test/private.zip');
});
test('context link opens approval with source referrer, not native delivery', async () => {
  const h = harness();
  await h.contextClick({ menuItemId: 'rdm-add', linkUrl: 'https://cdn.example.test/a.zip',
    pageUrl: 'https://example.test/files', frameUrl: 'https://example.test/frame' }, { id: 3 });
  assert.equal(h.sent.length, 0);
  assert.equal(h.reads(), 0);
  assert.deepEqual(h.approvals, [{ url: 'https://cdn.example.test/a.zip', name: undefined, referrer: 'https://example.test/frame' }]);
  assert.match(h.titles.at(-1), /Persetujuan/);
});
test('context link rejects incognito and reports window failure without delivery', async () => {
  const h = harness();
  await h.contextClick({ menuItemId: 'rdm-add', linkUrl: 'https://example.test/a.zip' }, { incognito: true });
  assert.equal(h.sent.length, 0);
  assert.equal(h.approvals.length, 0);
  assert.equal(h.badges.at(-1), '!');
  const failure = harness({ approvalFails: true });
  await failure.contextClick({ menuItemId: 'rdm-add', linkUrl: 'https://example.test/a.zip' }, {});
  assert.equal(failure.sent.length, 0);
  assert.match(failure.titles.at(-1), /gagal dibuka/);
});
test('direct add is rejected from confirmation pages, not treated as consent', async () => {
  const h = harness();
  const reply = await h.message({ action: 'add', url: 'https://example.test/a.zip' },
    { id: 'rdm-test', url: 'chrome-extension://rdm-test/confirm.html' });
  assert.equal(reply.ok, false);
  assert.equal(h.sent.length, 0);
  assert.equal(h.approvals.length, 0);
});
