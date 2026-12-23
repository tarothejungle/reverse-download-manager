const { test } = require('node:test');
const assert = require('node:assert/strict');
const vm = require('node:vm');
const fs = require('node:fs');

async function collect(anchors, allowed = true) {
  const links = anchors.map(value => typeof value === 'string' ? { href: value } : value)
    .map(link => ({ download: '', ...link, hasAttribute: () => link.download !== undefined }));
  const window = { addEventListener() {} };
  const context = vm.createContext({ URL, window, HTMLAnchorElement: class {}, location: { href: 'https://example.test/files' },
    document: { links, documentElement: { removeAttribute() {}, toggleAttribute() {} }, addEventListener() {} },
    chrome: { storage: { onChanged: { addListener() {} } }, runtime: { async sendMessage() { return { ok: true, enabled: allowed }; } } } });
  vm.runInContext(fs.readFileSync(__dirname + '/direct-links.js', 'utf8'), context);
  await new Promise(setImmediate);
  return JSON.parse(JSON.stringify(context.rdmPageLinks())).map(link => link.url);
}
const magnet = 'magnet:?xt=urn:btih:0123456789012345678901234567890123456789&dn=Contoh';

test('page links keep files once and skip pages, viewers and unsafe URLs', async () => {
  assert.deepEqual(await collect(['https://example.test/a.zip#top', 'https://example.test/a.zip', 'https://cdn.test/b.PDF?sig=1', magnet,
    { href: 'https://example.test/export?id=7', download: 'laporan.csv' }, 'https://example.test/foto.jpg',
    'https://example.test/about', 'https://git.test/u/r/blob/main/a.zip', 'https://wiki.test/wiki/File:a.zip',
    'https://u:p@example.test/c.zip', 'blob:https://example.test/id', 'javascript:void(0)', '']),
  ['https://example.test/a.zip', 'https://cdn.test/b.PDF?sig=1', magnet, 'https://example.test/export?id=7', 'https://example.test/foto.jpg']);
});
test('page links stay quiet for one file, a few images or a disabled site', async () => {
  const image = i => `https://example.test/${i}.jpg`;
  assert.equal((await collect(['https://example.test/a.zip', image(1), image(2)])).length, 0);
  assert.equal((await collect(Array.from({ length: 10 }, (_, i) => image(i)))).length, 10);
  assert.equal((await collect(['https://example.test/a.zip', 'https://example.test/b.zip'], false)).length, 0);
  assert.equal((await collect(Array.from({ length: 700 }, (_, i) => `https://example.test/${i}.zip`))).length, 500);
});

function worker(options = {}) {
  const session = {}, sent = [], windows = [];
  const context = vm.createContext({ URL, Date, crypto: require('node:crypto').webcrypto,
    captureSource: async sender => { if (options.denied) throw Error('ditolak'); return new URL(sender.url); },
    updateCapture: (_id, fn) => fn(),
    async add(...args) { sent.push(args); if (options.fail) throw Object.assign(Error('gagal'), { preSend: options.preSend }); },
    async send(action, payload) { sent.push([action, payload]); if (options.fail) throw Error('penuh'); },
    chrome: { runtime: { getURL: path => `chrome-extension://rdm/${path}` },
      storage: { session: { async get(key) { return structuredClone(key === null ? session : { [key]: session[key] }); },
        async set(value) { Object.assign(session, structuredClone(value)); }, async remove(keys) { for (const key of keys) delete session[key]; } } },
      windows: { async create(value) { windows.push(value); } } } });
  vm.runInContext(fs.readFileSync(__dirname + '/link-batch.js', 'utf8'), context);
  const page = { url: 'https://example.test/files' };
  return { session, sent, windows, options,
    open: items => context.linkBatchMessage({ action: 'links:open', items }, page),
    call: (action, values = {}, sender = { url: windows.at(-1).url }) =>
      context.linkBatchMessage({ action: `links:${action}`, token: windows.at(-1).url.split('#')[1], ...values }, sender) };
}

test('link list reaches the app only from its own page and each link only once', async () => {
  const h = worker();
  h.session['links:old'] = { expires: 1 };
  await h.open([{ url: 'https://example.test/a.zip', name: 'a.zip' }, { url: 'file:///c:/x' }, { url: 'magnet:?xt=bad' }, { url: magnet }, null]);
  assert.equal(h.session['links:old'], undefined);
  assert.equal(h.sent.length, 0);
  await assert.rejects(h.call('add', { index: 0 }, { url: 'https://example.test/files' }), /daftar tautan/);
  await assert.rejects(h.call('add', { index: 2 }), /tidak ada/);
  assert.equal((await h.call('get')).items.length, 2);
  await h.call('add', { index: 0, folder: 'D:\\Arsip', useSession: true });
  assert.deepEqual(h.sent[0], ['https://example.test/a.zip', true, 'a.zip', 'numbered', 'https://example.test/files', 'D:\\Arsip']);
  await assert.rejects(h.call('add', { index: 0 }), /pernah dikirim/);
  await h.call('add', { index: 1 });
  assert.equal(h.sent[1][1].items[0].type, 'torrentReview');
  assert.equal(h.sent.length, 2);
});
test('uncertain delivery blocks a resend; refused input and torrents stay retryable', async () => {
  const h = worker({ fail: true });
  await h.open([{ url: 'https://example.test/a.zip' }, { url: 'https://example.test/b.zip' }, { url: 'https://example.test/c.torrent' }]);
  await assert.rejects(h.call('add', { index: 0 }), /gagal/);
  await assert.rejects(h.call('add', { index: 0 }), /pernah dikirim/);
  h.options.preSend = true;
  await assert.rejects(h.call('add', { index: 1 }), /gagal/);
  await assert.rejects(h.call('add', { index: 2 }), /penuh/);
  h.options.fail = false;
  await h.call('add', { index: 1 });
  await h.call('add', { index: 2 });
});
test('link list needs an allowed page and at least one usable link', async () => {
  await assert.rejects(worker({ denied: true }).open([{ url: 'https://example.test/a.zip' }]), /ditolak/);
  await assert.rejects(worker().open([{ url: 'data:text/plain,x' }]), /Tidak ada/);
});
