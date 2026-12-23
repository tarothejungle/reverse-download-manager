const { test } = require('node:test');
const assert = require('node:assert/strict');
const vm = require('node:vm');
const fs = require('node:fs');

function setup(granted = true) {
  const updates = [];
  const session = {}, local = {autoCapture:true,captureScope:'global'}, tabs = new Map([[4,{id:4,url:'https://site.test/source',windowId:2}]]);
  const calls = [], listeners = {}, locks = new Map();
  const area = data => ({async get(keys) { return keys === null ? structuredClone(data) : Object.fromEntries((Array.isArray(keys) ? keys : [keys]).map(k=>[k,structuredClone(data[k])])); },
    async set(values) { Object.assign(data, structuredClone(values)); }, async remove(key) { delete data[key]; }});
  const context = vm.createContext({ URL, URLSearchParams, Response, Date, crypto: require('node:crypto').webcrypto,
    CAPTURE_ORIGINS: ['http://*/*', 'https://*/*'], captureAllowed: async () => granted,
    updateCapture(id, work) { const next = (locks.get(id) || Promise.resolve()).catch(()=>{}).then(work); locks.set(id,next); return next; },
    self: { addEventListener(name,fn) {listeners[name]=fn;} },
    chrome: { runtime: { getURL: path => 'chrome-extension://rdlm/' + path },
      storage:{session:area(session),local:area(local)},
      alarms:{async create(){},onAlarm:{addListener(fn){listeners.alarm=fn;}}},
      webRequest:{onBeforeRedirect:{addListener(fn){listeners.redirect=fn;}}},
      tabs:{async get(id){if(!tabs.has(id))throw Error('tab closed');return structuredClone(tabs.get(id));},
        async create(options){calls.push({create:structuredClone(options)});const tab={...options,id:tabs.size+10};tabs.set(tab.id,tab);return tab;},
        async query(){return [...tabs.values()].map(t=>structuredClone(t));},
        async update(id,options){calls.push({update:{id,...options}});return tabs.get(id);},
        async remove(id){calls.push({remove:id});tabs.delete(id);},onRemoved:{addListener(fn){listeners.tabRemoved=fn;}}},
      windows:{async create(options){calls.push({popup:structuredClone(options)});return {id:7,tabs:[{id:50}]};},
        async update(id,options){calls.push({window:{id,...options}});},async get(){return {id:7,type:'popup'};},
        async remove(id){calls.push({removeWindow:id});},onRemoved:{addListener(fn){listeners.windowRemoved=fn;}}},
      action:{async setBadgeText(){},async setTitle(){}},
      permissions: { contains: async () => granted },
      declarativeNetRequest: { updateDynamicRules: async value => updates.push(structuredClone(value)) } } });
  vm.runInContext(fs.readFileSync(__dirname + '/attachment-capture.js', 'utf8'), context);
  return { updates, context, session, local, tabs, calls, listeners, async sync(state) {
    context.state = state;
    await vm.runInContext('syncAttachmentCapture(state)', context);
    return updates.at(-1);
  }, async redirect(values={}) {
    context.details={requestId:'request-1',tabId:4,frameId:0,type:'main_frame',method:'GET',url:'https://files.test/opaque?part=local%26only',...values};
    context.details.redirectUrl=values.redirectUrl || 'chrome-extension://rdlm/attachment-bridge.html#'+context.details.url;
    await vm.runInContext('captureAttachmentRedirect(details)',context);
    return Object.values(session).find(v=>v.infoTabId);
  }, async message(entry,action='prepare',sender) {
    context.message={action:'attachment:'+action,token:entry.token};
    context.sender=sender || {url:'chrome-extension://rdlm/attachment.html#'+entry.token,tab:{id:entry.infoTabId},frameId:0};
    return vm.runInContext('attachmentCaptureMessage(message,sender)',context);
  } };
}

test('attachment rules require global consent and remove persisted rule when disabled or site-only', async () => {
  for (const state of [{autoCapture:false,captureScope:'global'}, {autoCapture:true,captureScope:'sites'}]) {
    const value = await setup().sync(state);
    assert.deepEqual(value.removeRuleIds, [41001]);
    assert.deepEqual(value.addRules, []);
  }
  assert.deepEqual((await setup(false).sync({autoCapture:true,captureScope:'global'})).addRules, []);
});
test('attachment rule limits capture to GET main-frame attachments and excludes source plus target', async () => {
  const value = await setup().sync({autoCapture:true,captureScope:'global',captureExcludedSites:['https://private.test/*']});
  const [rule] = value.addRules;
  assert.deepEqual(rule.condition.resourceTypes, ['main_frame']);
  assert.deepEqual(rule.condition.requestMethods, ['get']);
  assert.deepEqual(rule.condition.excludedInitiatorDomains, ['private.test']);
  assert.deepEqual(rule.condition.excludedRequestDomains, ['private.test']);
  assert.equal(rule.action.redirect.regexSubstitution, 'chrome-extension://rdlm/attachment-bridge.html#\\0');
});
test('bridge holds only its own GET navigation with 204 and explicit HTML MIME', async () => {
  const h=setup(); let response;
  h.listeners.fetch({request:{url:'chrome-extension://rdlm/attachment-bridge.html#https://files.test/opaque',method:'GET',mode:'navigate'},respondWith(value){response=value;}});
  const reply=await response;
  assert.equal(reply.status,204);assert.equal(reply.headers.get('content-type'),'text/html; charset=utf-8');
  for(const request of [{url:'https://site.test/attachment-bridge.html',method:'GET',mode:'navigate'},
    {url:'chrome-extension://rdlm/attachment.html',method:'GET',mode:'navigate'},
    {url:'chrome-extension://rdlm/attachment-bridge.html',method:'POST',mode:'navigate'},
    {url:'chrome-extension://rdlm/attachment-bridge.html',method:'GET',mode:'cors'}]) {
    h.listeners.fetch({request,respondWith(){assert.fail('unrelated fetch intercepted');}});
  }
});
test('redirect creates separate information tab and authoritative approval without navigating source',async()=>{
  const h=setup(),entry=await h.redirect();
  assert.equal(entry.returnTabId,4);assert.equal(entry.windowId,2);
  assert.equal(h.tabs.get(4).url,'https://site.test/source');
  assert.equal(h.calls[0].create.url,'chrome-extension://rdlm/attachment.html#'+entry.token);
  assert.equal(h.calls[0].create.openerTabId,4);
  assert.equal(h.local['early:'+entry.token].item.url,'https://files.test/opaque?part=local%26only');
  assert.equal(h.local['early:'+entry.token].item.referrer,'https://site.test/source');
  const reply=await h.message(entry);
  assert.equal(reply.opened, true);
  const popup=h.calls.find(c=>c.popup).popup;
  assert.equal(popup.type,'popup');assert.equal(popup.width,520);assert.equal(popup.height,640);
  const params=new URLSearchParams(new URL(popup.url).hash.slice(1));
  assert.equal(params.get('token'),entry.token);assert.equal(params.get('attachment'),'1');assert.equal(params.has('link'),false);
});
test('redirect correlates by event tabId, and returns empty new tab to its opener',async()=>{
  const h=setup();h.tabs.set(5,{id:5,url:'',pendingUrl:'https://files.test/redeem',openerTabId:4,windowId:2});
  const entry=await h.redirect({tabId:5});assert.equal(entry.returnTabId,4);assert.equal(entry.tabId,5);
  assert.equal(h.tabs.get(5).url,'');
});
test('redirect ignores unrelated redirects, unsafe URLs, non-GET, subframes and incognito',async()=>{
  for(const values of [{redirectUrl:'https://other.test/'},{url:'https://user:secret@files.test/a'},
    {url:'file:///secret'},{method:'POST'},{type:'sub_frame'},{frameId:1},{tabId:-1}]) {
    const h=setup();await h.redirect(values);assert.deepEqual(h.calls,[]);
  }
  const h=setup();h.tabs.get(4).incognito=true;await h.redirect();assert.deepEqual(h.calls,[]);
});
test('global off, site scope and revoked permissions prevent stale redirect from opening popup',async()=>{
  for(const state of [{autoCapture:false},{captureScope:'sites'}]){
    const h=setup();Object.assign(h.local,state);await h.redirect();assert.deepEqual(h.calls,[]);
  }
  const h=setup(false);await h.redirect();assert.deepEqual(h.calls,[]);
});
test('duplicate event, repeated prepare and concurrent requests keep one popup per token',async()=>{
  const h=setup();const [entry]=await Promise.all([h.redirect(),h.redirect()]);
  assert.equal(h.calls.filter(c=>c.create).length,1);
  await Promise.all([h.message(entry),h.message(entry)]);assert.equal(h.calls.filter(c=>c.popup).length,1);
  await h.redirect({requestId:'request-2'});assert.equal(h.calls.filter(c=>c.create).length,2);
});
test('information messages require matching tab, token, frame and permission',async()=>{
  const h=setup(),entry=await h.redirect();
  for(const sender of [{url:'https://site.test/',tab:{id:entry.infoTabId},frameId:0},
    {url:'chrome-extension://rdlm/attachment.html#'+entry.token,tab:{id:entry.infoTabId},frameId:1},
    {url:'chrome-extension://rdlm/attachment.html#'+entry.token,tab:{id:99},frameId:0},
    {url:'chrome-extension://rdlm/attachment.html#'+entry.token,tab:{id:entry.infoTabId,incognito:true},frameId:0}]) await assert.rejects(h.message(entry,'prepare',sender));
  h.context.captureAllowed=async()=>false;await assert.rejects(h.message(entry));
});
test('accepted cleanup closes the information tab and selects the source without raising Chrome',async()=>{
  const h=setup(),entry=await h.redirect();h.context.token=entry.token;
  await vm.runInContext("finishAttachmentCapture(token,'accepted')",h.context);
  assert.ok(h.calls.some(c=>c.remove===entry.infoTabId));
  assert.ok(h.calls.some(c=>c.update?.id===4&&c.update.active===true));
  assert.ok(!h.calls.some(c=>c.window));
  assert.ok(h.calls.every(c=>!c.update?.url));assert.ok(h.tabs.has(4));
});
test('cleanup never closes a navigated information tab or another source after original closes',async()=>{
  const h=setup(),entry=await h.redirect();h.tabs.get(entry.infoTabId).url='https://unrelated.test/';h.tabs.delete(4);
  h.context.token=entry.token;await vm.runInContext("finishAttachmentCapture(token,'accepted')",h.context);
  assert.ok(h.tabs.has(entry.infoTabId));assert.ok(!h.calls.some(c=>c.update));
});
test('closing popup during approval cancels without a download or source navigation',async()=>{
  const h=setup(),entry=await h.redirect();await h.message(entry);
  await h.listeners.windowRemoved(7);
  assert.equal(h.local['early:'+entry.token].phase,'closed');assert.ok(h.tabs.has(4));
  assert.ok(h.calls.some(c=>c.window?.id===2&&c.window.focused===true));
});
test('closing popup in uncertain state leaves information available, expiry does not start fallback',async()=>{
  const h=setup(),entry=await h.redirect();await h.message(entry);h.local['early:'+entry.token].phase='uncertain';
  await h.listeners.windowRemoved(7);assert.ok(h.tabs.has(entry.infoTabId));
  h.context.token=entry.token;await vm.runInContext("finishAttachmentCapture(token,'expired')",h.context);
  assert.ok(h.tabs.has(entry.infoTabId));await assert.rejects(h.message(entry));
});
test('native acknowledgment is the cleanup boundary and repeated accept never sends twice',async()=>{
  const h=setup(),entry=await h.redirect();let acknowledge, sends=0;
  h.context.add=async()=>{sends++;await new Promise(resolve=>{acknowledge=resolve;});};
  vm.runInContext(fs.readFileSync(__dirname+'/early-capture.js','utf8'),h.context);
  h.context.token=entry.token;h.context.sender={url:'chrome-extension://rdlm/confirm.html#token='+entry.token+'&attachment=1'};
  const pending=vm.runInContext("earlyCaptureMessage({action:'early:accept',token},sender)",h.context);
  while(!acknowledge) await new Promise(resolve=>setImmediate(resolve));
  assert.equal(h.local['early:'+entry.token].phase,'sending');assert.ok(h.tabs.has(entry.infoTabId));
  acknowledge();await pending;
  assert.equal(h.local['early:'+entry.token].phase,'accepted');assert.ok(!h.tabs.has(entry.infoTabId));
  await assert.rejects(vm.runInContext("earlyCaptureMessage({action:'early:accept',token},sender)",h.context));
  assert.equal(sends,1);
});
test('pre-send errors keep source and information open; uncertain failure blocks resend',async()=>{
  for(const preSend of [true,false]){
    const h=setup(),entry=await h.redirect();let sends=0;
    h.context.add=async()=>{sends++;throw Object.assign(Error('synthetic failure'),{preSend});};
    vm.runInContext(fs.readFileSync(__dirname+'/early-capture.js','utf8'),h.context);
    h.context.token=entry.token;h.context.sender={url:'chrome-extension://rdlm/confirm.html#token='+entry.token+'&attachment=1'};
    await assert.rejects(vm.runInContext("earlyCaptureMessage({action:'early:accept',token},sender)",h.context));
    assert.equal(h.local['early:'+entry.token].phase,preSend?'approval':'uncertain');
    assert.ok(h.tabs.has(4)&&h.tabs.has(entry.infoTabId));
    if(!preSend){await assert.rejects(vm.runInContext("earlyCaptureMessage({action:'early:accept',token},sender)",h.context));assert.equal(sends,1);}
  }
});
