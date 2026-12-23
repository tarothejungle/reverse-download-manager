const { test } = require('node:test');
const assert = require('node:assert/strict');
const vm = require('node:vm');
const fs = require('node:fs');

function click(options = {}) {
  const messages = [];
  class Anchor {}
  class Node { appendChild(node) { return node; } }
  class Frame extends Node {
    constructor() {
      super();
      this.contentWindow = { HTMLAnchorElement: Anchor };
      this.contentDocument = { URL: options.documentUrl || 'about:blank', baseURI: 'https://source.test/files',
        addEventListener(_type, handler) { this.click = handler; } };
    }
    addEventListener() {}
  }
  const frame = new Frame();
  const context = { URL, WeakSet, Node, HTMLIFrameElement: Frame, document: { documentElement: { hasAttribute: () => options.allowed !== false } },
    location: { origin: 'https://source.test' },
    window: { addEventListener() {}, postMessage(message) { messages.push(message); } } };
  vm.runInNewContext(fs.readFileSync(__dirname + '/download-frames.js', 'utf8'), context);
  new Node().appendChild(frame);
  const anchor = Object.assign(new Anchor(), { href: 'https://cdn.test/download?id=fixture', download: '',
    hasAttribute: () => options.download !== false });
  const event = { button: 0, defaultPrevented: false, composedPath: () => [anchor],
    preventDefault() { this.defaultPrevented = true; }, stopImmediatePropagation() {}, ...options.event };
  if (options.url) anchor.href = options.url;
  frame.contentDocument.click?.(event);
  return { messages, event };
}
test('blank frame programmatic download requests approval without native delivery', () => {
  const h = click();
  assert.equal(h.event.defaultPrevented, true);
  assert.equal(h.messages[0].type, 'rdlm:frame-download');
});
test('ordinary frames, anchors, modified clicks and unsafe URLs remain untouched', () => {
  for (const options of [{ documentUrl: 'https://source.test/embed' }, { download: false },
    { url: 'blob:https://source.test/id' }, { url: 'https://user:pass@cdn.test/file' },
    { event: { ctrlKey: true } }, { event: { defaultPrevented: true } }]) {
    assert.equal(click(options).messages.length, 0);
  }
});
