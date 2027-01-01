// Links collected from one page, chosen in links.html and sent one by one.
const linkBatchKey = token => `links:${token}`;

function linkBatchItem(raw) {
  let url;
  try { url = new URL(raw?.url); } catch { return null; }
  url.hash = '';
  const magnet = url.protocol === 'magnet:';
  if (url.href.length > 8192 || url.username || url.password) return null;
  if (magnet ? !/[?&]xt=urn:btih:(?:[a-f0-9]{40}|[a-z2-7]{32})(?:&|$)/i.test(url.href) : !['http:', 'https:'].includes(url.protocol)) return null;
  // The app reviews torrents only from magnets and HTTPS.
  const torrent = magnet || (url.protocol === 'https:' && /\.torrent$/i.test(url.pathname));
  return { url: url.href, name: String(raw.name || '').trim().slice(0, 240), torrent };
}

async function linkBatchMessage(message, sender) {
  if (message.action === 'links:open') {
    const source = await captureSource(sender);
    const items = (Array.isArray(message.items) ? message.items.slice(0, 500) : []).map(linkBatchItem).filter(Boolean);
    if (!items.length) throw new Error(tr('Tidak ada tautan yang bisa dipilih.', 'No links available to select.'));
    const stored = await chrome.storage.session.get(null);
    const stale = Object.keys(stored).filter(key => key.startsWith('links:') && stored[key].expires <= Date.now());
    if (stale.length) await chrome.storage.session.remove(stale);
    const token = crypto.randomUUID();
    await chrome.storage.session.set({ [linkBatchKey(token)]: { source: source.href, items, expires: Date.now() + 60 * 60 * 1000 } });
    await chrome.windows.create({ url: chrome.runtime.getURL(`links.html#${token}`), type: 'popup', width: 640, height: 720 });
    return { ok: true };
  }
  if (sender.url?.split(/[?#]/)[0] !== chrome.runtime.getURL('links.html')) throw new Error('Halaman daftar tautan diperlukan.');
  if (typeof message.token !== 'string' || !/^[a-f0-9-]{36}$/.test(message.token)) throw new Error('ID daftar tidak valid.');
  const key = linkBatchKey(message.token);
  return updateCapture(key, async () => {
    const entry = (await chrome.storage.session.get(key))[key];
    if (!entry || entry.expires <= Date.now()) throw new Error(tr('Daftar sudah berakhir. Buka lagi dari halaman sumber.', 'This list has expired. Reopen it from the original page.'));
    if (message.action === 'links:get') return { ok: true, source: new URL(entry.source).hostname, items: entry.items };
    if (message.action !== 'links:add') throw new Error('Aksi tidak dikenal.');
    const item = Number.isInteger(message.index) ? entry.items[message.index] : undefined;
    if (!item) throw new Error(tr('Tautan tidak ada di daftar.', 'This link is missing from the list.'));
    if (item.state) throw new Error(tr('Tautan ini pernah dikirim. Periksa RDM.', 'This link was already sent. Check RDM.'));
    const save = state => { item.state = state; return chrome.storage.session.set({ [key]: entry }); };
    // Saved before sending: a stopped worker must not lead to a second copy.
    await save('uncertain');
    try {
      if (item.torrent) await send('add', { items: [{ type: 'torrentReview', link: item.url, headers: {} }], options: { silentStart: true } });
      else await add(item.url, message.useSession === true, item.name || undefined, 'numbered', entry.source, message.folder);
    } catch (error) {
      // A torrent review starts nothing by itself, so asking again is safe.
      if (error?.preSend || item.torrent) await save(undefined);
      throw error;
    }
    await save('sent');
    return { ok: true };
  });
}
