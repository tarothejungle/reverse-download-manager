const HOST = 'com.rdm.native_host';

// The video a YouTube tab shows, on a watch page or in Shorts.
function youtubeVideo(url) {
  return url.pathname === '/watch' ? url.searchParams.get('v') : /^\/shorts\/([\w-]{11})\/?$/.exec(url.pathname)?.[1];
}

async function send(action, payload) {
  const reply = await chrome.runtime.sendNativeMessage(HOST, {
    id: `B_${crypto.randomUUID()}`,
    content: { action, isError: false, payload: JSON.stringify(payload) }
  });
  if (!reply?.content || reply.content.isError) {
    let message = 'RDM tidak merespons.';
    try { message = JSON.parse(reply.content.payload).message || message; } catch {}
    throw new Error(message);
  }
  return reply.content.payload === undefined ? true : JSON.parse(reply.content.payload);
}

function preSendError(message) {
  const error = new Error(message);
  error.preSend = true;
  return error;
}

function destinationFolder(value) {
  if (value === undefined || value === null || value === '') return undefined;
  if (typeof value !== 'string') throw preSendError('Folder tujuan tidak valid.');
  const folder = value.trim();
  if (!folder) return undefined;
  if (folder.length > 32767 || /[\x00-\x1f]/.test(folder) || !/^(?:[a-z]:[\\/]|\\\\[^\\/]+[\\/][^\\/]+|\/)/i.test(folder)) throw preSendError('Masukkan path folder absolut, misalnya D:\\Unduhan.');
  return folder;
}
async function add(link, useSession = false, suggestedName, conflictPolicy = 'reject', referrer, selectedFolder, media = false) {
  const folder = destinationFolder(selectedFolder);
  const url = new URL(link);
  if (!['http:', 'https:'].includes(url.protocol) || url.username || url.password) throw preSendError('Hanya URL HTTP/HTTPS tanpa kredensial di URL yang didukung.');
  const headers = {};
  if (useSession) {
    if (!browserSessionAllowed(url.href)) throw preSendError('Sesi browser memerlukan HTTPS atau HTTP loopback lokal (localhost, 127.0.0.0/8, [::1]).');
    if (!await chrome.permissions.contains({ permissions: ['cookies'], origins: [hostPattern(url)] })) throw preSendError('Izin sesi untuk host unduhan belum diberikan.');
    const cookies = await chrome.cookies.getAll({ url: url.href });
    const usable = cookies.filter(cookie => !cookie.partitionKey);
    if (usable.length) headers.Cookie = usable.map(cookie => `${cookie.name}=${cookie.value}`).join('; ');
    if (referrer) {
      try {
        const source = new URL(referrer);
        if (media && url.protocol === 'https:' && source.protocol === 'https:' && !source.username && !source.password) {
          if (await captureAllowed(source.href)) {
            headers.Referer = source.origin + '/';
            headers['User-Agent'] = navigator.userAgent;
          }
        } else if (!media && source.origin === url.origin && !source.username && !source.password) {
          source.hash = '';
          headers.Referer = source.href;
        }
      } catch {}
    }
  }
  return send(folder ? 'addWithFolder' : 'add', {
    items: [{ type: url.pathname.toLowerCase().endsWith('.m3u8') ? 'hls' : 'http', link: url.href, headers, conflictPolicy, ...(suggestedName ? { suggestedName } : {}) }],
    options: { silentAdd: true, silentStart: false, ...(folder ? { folder } : {}) }
  });
}

chrome.runtime.onInstalled.addListener(details => {
  initializeCaptureSettings(details).catch(() => {});
  chrome.contextMenus.removeAll(() => {
    chrome.contextMenus.create({ id: 'rdm-video', title: 'Pilih kualitas video di RDM', contexts: ['page', 'video', 'link'], documentUrlPatterns: ['https://*/*', 'http://*/*'] });
    chrome.contextMenus.create({
    id: 'rdm-add', title: 'Unduh tautan dengan RDM', contexts: ['link'], targetUrlPatterns: ['http://*/*', 'https://*/*']
    });
  });
});
async function approveContextLink(info, tab) {
  if (!['rdm-add', 'rdm-video'].includes(info.menuItemId)) return;
  try {
    if (tab?.incognito) throw new Error('Unduhan dari mode incognito tidak didukung.');
    if (info.menuItemId === 'rdm-video') {
      const url = new URL(info.linkUrl || info.pageUrl);
      if (!['http:', 'https:'].includes(url.protocol) || url.username || url.password) throw new Error('URL video tidak valid.');
      url.hash = '';
      await send('add', { items: [{ type: 'videoReview', link: url.href, headers: {} }], options: { silentStart: true } });
      await chrome.action.setBadgeText({ text: '' });
      await chrome.action.setTitle({ title: 'Periksa video dan pilih kualitas di RDM.' });
      return;
    }
    await openLinkApproval(info.linkUrl, undefined, info.frameUrl || info.pageUrl || tab?.url);
    await chrome.action.setBadgeText({ text: '' });
    await chrome.action.setTitle({ title: 'Persetujuan unduhan dibuka. Belum ada tautan dikirim ke RDM.' });
  } catch (error) {
    await chrome.action.setBadgeText({ text: '!' });
    await chrome.action.setTitle({ title: String(error.message) });
  }
}
chrome.contextMenus.onClicked.addListener(approveContextLink);
chrome.runtime.onMessage.addListener((message, sender, respond) => {
  if (sender.id !== chrome.runtime.id) return;
  if (['videoChoices', 'queueVideo'].includes(message.action)) {
    if (!sender.tab || sender.tab.incognito || sender.frameId !== 0 || !sender.url?.startsWith('https://www.youtube.com/')) return;
    const url = new URL(sender.tab.url || sender.url);
    if (url.origin !== 'https://www.youtube.com' || !youtubeVideo(url) || youtubeVideo(url) !== message.payload?.video) {
      respond({error:'navigation'});
      return;
    }
    send(message.action, message.payload).then(respond, () => respond({error:'native'}));
    return true;
  }
  const page = sender.url?.split(/[?#]/)[0];
  const extensionPage = ['popup.html', 'confirm.html', 'links.html'].some(name => chrome.runtime.getURL(name) === page);
  if (message.action?.startsWith('attachment:')) {
    attachmentCaptureMessage(message, sender).then(respond).catch(error => respond({ ok: false, error: error.message }));
    return true;
  }
  if (message.action?.startsWith('settings:')) {
    captureSettingsMessage(message, sender).then(respond).catch(error => respond({ ok: false, error: error.message }));
    return true;
  }
  if (['status', 'chooseFolder'].includes(message.action)) {
    if (!extensionPage || (message.action === 'chooseFolder' && page === chrome.runtime.getURL('popup.html'))) {
      respond({ ok: false, error: 'Halaman ekstensi diperlukan.' });
      return;
    }
    const wake = message.action === 'status' && message.wake === true && page !== chrome.runtime.getURL('confirm.html');
    send(wake ? 'connect' : message.action, null).then(data => {
      if (message.action === 'status' && (data?.connected !== true || typeof data.defaultFolder !== 'string')) throw new Error('Perbarui aplikasi RDM untuk memeriksa koneksi.');
      respond({ ok: true, ...data });
    }).catch(error => respond({ ok: false, error: error.message }));
    return true;
  }
  if (message.action?.startsWith('links:')) {
    linkBatchMessage(message, sender).then(respond).catch(error => respond({ ok: false, error: error.message }));
    return true;
  }
  if (message.action?.startsWith('early:')) {
    earlyCaptureMessage(message, sender).then(respond).catch(error => respond({ ok: false, error: error.message }));
    return true;
  }
  if (message.action?.startsWith('capture:')) {
    if (page !== chrome.runtime.getURL('confirm.html')) { respond({ ok: false, error: 'Halaman persetujuan diperlukan.' }); return; }
    handleCaptureMessage(message).then(respond).catch(error => respond({ ok: false, error: error.message }));
    return true;
  }
  if (message.action === 'approval:open' || message.action === 'add') {
    if (page !== chrome.runtime.getURL('popup.html')) { respond({ ok: false, error: 'Popup ekstensi diperlukan.' }); return; }
    (async () => {
      try { respond(await openLinkApproval(message.url, undefined, message.referrer)); }
      catch (error) { respond({ ok: false, error: error.message }); }
    })();
    return true;
  }
  if (message.action !== 'ping') return;
  if (!extensionPage) { respond({ ok: false, error: 'Halaman ekstensi diperlukan.' }); return; }
  const work = send('ping', null);
  work.then(() => respond({ ok: true })).catch(error => respond({ ok: false, error: error.message }));
  return true;
});

importScripts('session-policy.js');
importScripts('attachment-capture.js');
importScripts('capture-settings.js');
importScripts('capture.js');
importScripts('early-capture.js');
importScripts('link-batch.js');
