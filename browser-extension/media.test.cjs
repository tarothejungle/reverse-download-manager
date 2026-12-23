const {test} = require('node:test');
const assert = require('node:assert/strict');
const vm = require('node:vm');
const fs = require('node:fs');

test('media panel deduplicates, updates and opens approval only on trusted selection', async () => {
  let root, update, receive, resources;
  const sent = [];
  const items = ['https://example.test/movie.mp4#t=1','https://example.test/movie.mp4','blob:https://example.test/id','https://u:p@example.test/private','https://example.test/a.mpd'].map(src=>({src}));
  items.push({src:'https://example.test/protected',mediaKeys:{}});
  function element() {
    return {children:[],append(...nodes){this.children.push(...nodes); for(const n of nodes)n.isConnected=true},
      attachShadow(){root=element();root.host=this;return root},remove(){this.isConnected=false},
      replaceChildren(){this.children=[]},addEventListener(){},setAttribute(){}};
  }
  const context = vm.createContext({URL,location:{hostname:'example.test'},setTimeout:setImmediate,clearTimeout:clearImmediate,
    PerformanceObserver:class {constructor(fn){resources=names=>fn({getEntries:()=>names.map(name=>typeof name === 'string' ? {name,initiatorType:'fetch'} : name)})} observe(){} disconnect(){}},
    MutationObserver:class {constructor(fn){update=()=>fn([{target:{matches:()=>true}}])} observe(){} disconnect(){}},
    document:{documentElement:element(),createElement:element,querySelectorAll:()=>items,addEventListener(){},removeEventListener(){}},
    chrome:{extension:{},runtime:{id:'test',onMessage:{addListener(fn){receive=fn}},async sendMessage(m){sent.push(m);return {ok:true}}}}});
  vm.runInContext(fs.readFileSync(__dirname+'/media.js','utf8'),context);
  const flush=()=>new Promise(setImmediate);
  context.rdmMedia(true);
  await flush();
  const [,bar,panel]=root.children;
  assert.equal(panel.children.length,1);
  items.push({src:'https://example.test/live.m3u8'},{localName:'audio',src:'https://example.test/song.mp3'});
  update(); await flush();
  assert.match(bar.children[0].textContent,/\(3\)/);
  assert.match(panel.children[1].textContent,/HLS/);
  panel.children[0].onclick({isTrusted:false});
  assert.equal(sent.length,0);
  panel.children[2].onclick({isTrusted:true});
  assert.equal(sent[0].action,'early:open');
  assert.equal(sent[0].url,items.at(-1).src);
  items.push({src:'https://cdn.test/opaque',paused:false});
  const entry={name:items.at(-1).src,initiatorType:'video',encodedBodySize:18087936};
  resources([{...entry,responseStatus:206}]); await flush();
  assert.match(panel.children[0].textContent,/^Diputar/);
  assert.doesNotMatch(panel.children[0].textContent,/MiB/);
  resources([{...entry,responseStatus:200}]); await flush();
  assert.match(panel.children[0].textContent,/17\.25 MiB/);
  items.splice(0,items.length,{src:'blob:https://example.test/id'});
  resources(['master.m3u8','segment-3.ts','frag-2.mp4','ads/ad.mp4','part.m4s','stream.mpd'].map(path=>'https://cdn.test/'+path));
  await flush();
  assert.equal(panel.children.length,1);
  assert.match(panel.children[0].textContent,/master.m3u8/);
  const frame={action:'media:frame',frame:1,player:'https://player.test',items:[['https://cdn.test/master.m3u8','duplicate'],['https://other.test/file.mp4','video'],['file:///bad','bad']]};
  receive(frame,{id:'other'}); await flush();
  assert.equal(panel.children.length,1);
  receive(frame,{id:'test'}); await flush();
  assert.equal(panel.children.length,2);
  panel.children[1].onclick({isTrusted:true});
  assert.equal(sent.at(-1).player,'https://player.test');
  assert.equal(sent.at(-1).media,true);
  receive({...frame,items:[]},{id:'test'}); await flush();
  assert.equal(panel.children.length,1);
  items[0].mediaKeys={}; update(); await flush();
  assert.equal(root.host.isConnected,false);
  context.rdmPageLinks=()=>[{url:'https://example.test/a.zip'},{url:'https://example.test/b.zip'}];
  for (const again of [false,true]) {
    if (again) context.rdmMedia(false);
    bar.children[0].textContent='';
    context.rdmMedia(true); update(); await flush();
    assert.equal(bar.children[0].textContent,'↓ 2 file di halaman');
  }
  bar.children[0].onclick({isTrusted:true}); await flush();
  assert.equal(sent.at(-1).action,'links:open');
  assert.equal(sent.at(-1).items.length,2);
  items[0]={src:'https://example.test/new.mp4'}; update(); await flush();
  assert.equal(panel.children.length,2);
  assert.match(panel.children[1].textContent,/^Pilih dari 2 file/);
  context.rdmPageLinks=undefined;
  context.rdmMedia(false);
  assert.equal(root.host.isConnected,false);
  context.rdmMedia(true); await flush();
  bar.children[1].onclick({isTrusted:true});
  context.rdmMedia(true); await flush();
  assert.equal(root.host.isConnected,false);
});
