const {test} = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const vm = require('node:vm');
const endpoint = 'https://drive.usercontent.google.com/download?id=fixture&export=download&authuser=0';
function setup() {
  const messages = [], navigations = [];
  class Element {
    setAttribute(name, value) { this[name] = value; }
  }
  class Frame extends Element {
    get src() { return this.value || ''; }
    set src(value) { this.value = value; navigations.push(value); }
  }
  const window = {open(value) { navigations.push(value); return 'original'; }, postMessage(message) { messages.push(message); }};
  vm.runInNewContext(fs.readFileSync(__dirname + '/drive-download.js','utf8'), {
    URL, location:{href:'https://drive.google.com/drive/my-drive',origin:'https://drive.google.com'},
    window, HTMLIFrameElement:Frame, Element, document: {documentElement: {hasAttribute: () => true}},
  });
  return {messages,navigations,window,Frame};
}
test('Drive iframe endpoint stops before Chrome creates download or Save As', () => {
  const h = setup(), frame = new h.Frame();
  frame.src = endpoint;
  assert.equal(frame.src,'');
  assert.equal(h.navigations.length,0);
  assert.equal(h.messages.length,1);
  assert.equal(h.messages[0].url,endpoint);
});
test('Drive setAttribute and window.open use approval instead of Chrome download', () => {
  for (const method of ['attribute','open']) {
    const h = setup();
    if (method === 'attribute') new h.Frame().setAttribute('src',endpoint);
    else assert.equal(h.window.open(endpoint),null);
    assert.equal(h.navigations.length,0);
    assert.equal(h.messages.length,1);
  }
});
test('Drive hooks leave previews and unrelated or credential-bearing URLs unchanged', () => {
  for (const url of ['https://drive.google.com/file/d/fixture/preview','https://other.test/download?id=fixture',
    'https://drive.usercontent.google.com/other?id=fixture','https://user@drive.usercontent.google.com/download?id=fixture']) {
    const h = setup();
    new h.Frame().src = url;
    assert.equal(h.navigations.length,1);
    assert.equal(h.messages.length,0);
  }
});
