const HOST = 'com.rdm.native_host';
let english = false;
const tr = (id, en) => english ? en : id;
const languageReady = chrome.storage.local.get('language').then(({language}) => {
  english = language === 'en';
}).catch(() => {});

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
    let message = tr('RDM tidak merespons.', 'RDM did not respond.');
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
  if (typeof value !== 'string') throw preSendError(tr('Folder tujuan tidak valid.', 'Invalid destination folder.'));
  const folder = value.trim();
  if (!folder) return undefined;
  if (folder.length > 32767 || /[\x00-\x1f]/.test(folder) || !/^(?:[a-z]:[\\/]|\\\\[^\\/]+[\\/][^\\/]+|\/)/i.test(folder)) throw preSendError(tr('Masukkan path folder absolut, misalnya D:\\Unduhan.', 'Enter a full folder path, such as D:\\Downloads.'));
  return folder;
}
async function add(link, useSession = false, suggestedName, conflictPolicy = 'reject', referrer, selectedFolder, media = false, form) {
  const folder = destinationFolder(selectedFolder);
  const url = new URL(link);
  if (!['http:', 'https:'].includes(url.protocol) || url.username || url.password) throw preSendError(tr('Hanya URL HTTP/HTTPS tanpa kredensial di URL yang didukung.', 'Enter an HTTP or HTTPS URL without login details.'));
  const headers = {};
  if (useSession) {
    if (!browserSessionAllowed(url.href)) throw preSendError(tr('Sesi browser memerlukan HTTPS atau HTTP loopback lokal (localhost, 127.0.0.0/8, [::1]).', 'Browser sessions require HTTPS or local HTTP loopback (localhost, 127.0.0.0/8, [::1]).'));
    if (!await chrome.permissions.contains({ permissions: ['cookies'], origins: [hostPattern(url)] })) throw preSendError(tr('Izin sesi untuk host unduhan belum diberikan.', 'Allow access to your session on the download site first.'));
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
          if (form !== undefined) headers.Origin = source.origin;
        }
      } catch {}
    }
  }
  if (form !== undefined) headers['User-Agent'] = navigator.userAgent;
  return send(form !== undefined ? 'addForm' : folder ? 'addWithFolder' : 'add', {
    items: [{ type: form === undefined && url.pathname.toLowerCase().endsWith('.m3u8') ? 'hls' : 'http', link: url.href, headers, conflictPolicy, ...(form !== undefined ? { form } : {}), ...(suggestedName ? { suggestedName } : {}) }],
    options: { silentAdd: true, silentStart: false, ...(folder ? { folder } : {}) }
  });
}

function registerMenus() {
  chrome.contextMenus.removeAll(() => {
    chrome.contextMenus.create({ id: 'rdm-video', title: tr('Pilih kualitas video di RDM', 'Choose video quality in RDM'), contexts: ['page', 'video', 'link'], documentUrlPatterns: ['https://*/*', 'http://*/*'] });
    chrome.contextMenus.create({
      id: 'rdm-add', title: tr('Unduh tautan dengan RDM', 'Download link with RDM'), contexts: ['link'], targetUrlPatterns: ['http://*/*', 'https://*/*']
    });
  });
}
chrome.runtime.onInstalled.addListener(details => {
  initializeCaptureSettings(details).catch(() => {});
  languageReady.then(registerMenus);
});
chrome.storage.onChanged.addListener((changes, area) => {
  if (area === 'local' && changes.language) {
    english = changes.language.newValue === 'en';
    registerMenus();
  }
});
async function approveContextLink(info, tab) {
  if (!['rdm-add', 'rdm-video'].includes(info.menuItemId)) return;
  try {
    await languageReady;
    if (tab?.incognito) throw new Error(tr('Unduhan dari mode incognito tidak didukung.', 'Downloads from incognito windows are unsupported.'));
    if (info.menuItemId === 'rdm-video') {
      const url = new URL(info.linkUrl || info.pageUrl);
      if (!['http:', 'https:'].includes(url.protocol) || url.username || url.password) throw new Error(tr('URL video tidak valid.', 'Invalid video URL.'));
      url.hash = '';
      await send('add', { items: [{ type: 'videoReview', link: url.href, headers: {} }], options: { silentStart: true } });
      await chrome.action.setBadgeText({ text: '' });
      await chrome.action.setTitle({ title: tr('Periksa video dan pilih kualitas di RDM.', 'Check the video and choose a quality in RDM.') });
      return;
    }
    await openLinkApproval(info.linkUrl, undefined, info.frameUrl || info.pageUrl || tab?.url);
    await chrome.action.setBadgeText({ text: '' });
    await chrome.action.setTitle({ title: tr('Persetujuan unduhan dibuka. Belum ada tautan dikirim ke RDM.', 'Review the download before sending it to RDM.') });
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
      if (message.action === 'status' && (data?.connected !== true || typeof data.defaultFolder !== 'string')) throw new Error(tr('Perbarui aplikasi RDM untuk memeriksa koneksi.', 'Update RDM to check the connection.'));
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
