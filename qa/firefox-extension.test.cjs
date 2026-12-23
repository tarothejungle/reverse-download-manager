const test = require('node:test');
const assert = require('node:assert/strict');
const vm = require('node:vm');
const fs = require('node:fs');

test('Firefox sends only explicit public web links, paused or for review', async () => {
  let click;
  const messages = [];
  const browser = {
    runtime: {
      onInstalled: { addListener() {} },
      onStartup: { addListener() {} },
      onMessage: { addListener() {} },
      async sendNativeMessage(host, request) {
        assert.equal(host, 'com.rdlm.native_host');
        messages.push(JSON.parse(request.content.payload));
        return { content: { payload: 'true' } };
      }
    },
    menus: {
      removeAll: async () => {},
      create() {},
      onClicked: { addListener(fn) { click = fn; } }
    },
    action: { onClicked: { addListener() {} }, setBadgeText() {}, setTitle() {} }
  };
  vm.runInNewContext(fs.readFileSync(`${__dirname}/../firefox-extension/background.js`, 'utf8'), { browser, URL, crypto: require('node:crypto').webcrypto });
  const page = { menuItemId: 'video', pageUrl: 'https://example.org/watch?v=1#private' };
  await click(page, { incognito: true });
  for (const linkUrl of ['file:///secret', 'https://user:pass@example.org/', 'javascript:void(0)']) await click({ ...page, linkUrl }, {});
  assert.equal(messages.length, 0);
  await click(page, {});
  await click({ menuItemId: 'tab-video' }, { url: 'https://example.org/watch?v=2#frag' });
  await click({ menuItemId: 'link', linkUrl: 'https://example.org/list.m3u8' }, {});
  await click({ menuItemId: 'link', linkUrl: 'https://example.org/a.zip' }, {});
  assert.deepEqual(messages.map(m => m.items[0].type), ['videoReview', 'videoReview', 'hls', 'http']);
  assert.equal(messages[0].items[0].link, 'https://example.org/watch?v=1');
  assert.equal(messages[1].items[0].link, 'https://example.org/watch?v=2');
  for (const m of messages) {
    assert.equal(m.options.silentStart, true);
    assert.deepEqual(m.items[0].headers, {});
  }
});
