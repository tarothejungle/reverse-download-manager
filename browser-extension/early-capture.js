async function openLinkApproval(link, suggestedName, referrer, media = false) {
  const url = new URL(link);
  if (!['http:', 'https:'].includes(url.protocol) || url.username || url.password) throw new Error(tr('URL unduhan tidak didukung. Gunakan HTTP/HTTPS tanpa kredensial.', 'Enter an HTTP or HTTPS URL without login details.'));
  let source = '';
  try {
    const value = new URL(referrer);
    if (['http:', 'https:'].includes(value.protocol) && !value.username && !value.password) source = value.href;
  } catch {}
  const query = new URLSearchParams({ link: url.href, name: String(suggestedName || '').slice(0, 240),
    token: crypto.randomUUID(), referrer: source });
  if (media) query.set('media','1');
  await chrome.windows.create({ url: chrome.runtime.getURL(`confirm.html#${query}`), type: 'popup', width: 520, height: 640 });
  return { ok: true, opened: true };
}

// The page a content script speaks for, only while capture is allowed there.
async function captureSource(sender) {
  const source = new URL(sender.url);
  if (!sender.tab || sender.tab.incognito || sender.frameId !== 0 || !['http:', 'https:'].includes(source.protocol) ||
      source.username || source.password ||
      !await chrome.permissions.contains({ permissions: ['scripting'], origins: [hostPattern(source)] })) {
    throw new Error('Sumber penangkapan tidak diizinkan.');
  }
  if (!await captureAllowed(source.href)) throw new Error('Penangkap sumber nonaktif atau izin belum diberikan.');
  return source;
}

async function earlyCaptureMessage(message, sender) {
  if (message.action === 'early:open') {
    const url = new URL(message.url);
    if (!['http:', 'https:'].includes(url.protocol) || url.username || url.password) throw new Error('Sumber penangkapan tidak diizinkan.');
    const source = await captureSource(sender);
    if (message.media === true) {
      const player = message.player ? new URL(message.player) : source;
      if (!['https:', 'http:'].includes(player.protocol) || player.username || player.password ||
          !await captureAllowed(player.href)) throw Error('Pemutar tidak diizinkan.');
      return openLinkApproval(url.href, message.name, player.origin, true);
    }
    return openLinkApproval(url.href, message.name, source.href);
  }
  const page = sender.url?.split(/[?#]/)[0];
  if (['early:enable', 'early:disable', 'early:status'].includes(message.action)) {
    if (page !== chrome.runtime.getURL('popup.html')) throw new Error('Popup ekstensi diperlukan.');
    if (message.action === 'early:status') {
      return {ok:true, enabled:await captureAllowed(message.origin)};
    }
    if (message.action === 'early:enable' && Number.isInteger(message.tabId)) {
      const tab = await chrome.tabs.get(message.tabId);
      const requested = new URL(message.origin);
      const current = new URL(tab.url);
      if (current.protocol !== requested.protocol || current.hostname !== requested.hostname) throw new Error(tr('Situs tab berubah. Buka ulang popup.', 'The site changed. Reopen the popup.'));
    }
    const result = await captureSettingsMessage({action:'settings:setSite',origin:message.origin,enabled:message.action === 'early:enable'}, sender);
    if (message.action === 'early:enable' && Number.isInteger(message.tabId) && await captureAllowed(message.origin)) {
      await chrome.scripting.executeScript({target:{tabId:message.tabId}, files:['media.js','direct-links.js'], world:'ISOLATED', injectImmediately:true});
      await chrome.scripting.executeScript({target:{tabId:message.tabId}, files:['cpanel-download.js','download-frames.js','drive-download.js'], world:'MAIN', injectImmediately:true});
    }
    return result;
  }
  if (page !== chrome.runtime.getURL('confirm.html')) throw new Error('Halaman persetujuan diperlukan.');
  const token = message.token;
  if (typeof token !== 'string' || !/^[a-f0-9-]{36}$/.test(token)) throw new Error('ID persetujuan tidak valid.');
  return updateCapture(token, async () => {
    const key = `early:${token}`;
    let entry = (await chrome.storage.local.get(key))[key];
    const attachment = (await chrome.storage.session.get(attachmentKey(token)))[attachmentKey(token)];
    if (attachment && (sender.url !== attachmentPopupUrl(token) || sender.tab?.incognito || (sender.frameId !== undefined && sender.frameId !== 0))) {
      throw new Error('Popup persetujuan penangkapan diperlukan.');
    }
    if (entry && entry.expires <= Date.now()) throw new Error(tr('Persetujuan berakhir. Kembali ke situs sumber.', 'Approval expired. Return to the original site.'));
    if (message.action === 'early:create') {
      if (entry) return { ok: true, phase: entry.phase, item: entry.item };
      const url = new URL(message.url);
      if (!['http:', 'https:'].includes(url.protocol) || url.username || url.password) throw new Error(tr('URL unduhan tidak didukung.', 'Unsupported download URL.'));
      let name = String(message.name || '').slice(0, 240);
      if (!name && message.serverName !== true) {
        try {
          const panelFile = /^\/cpsess\d+\/download$/.test(url.pathname) ? url.searchParams.get('file') : null;
          const pathName = decodeURIComponent(url.pathname.split('/').pop() || '');
          name = (panelFile ? panelFile.split('/').pop() : /^(?:download|uc)$/i.test(pathName) ? '' : pathName).slice(0, 240);
        } catch {}
      }
      entry = { phase: 'approval', item: { url: url.href, filename: name, size: -1, referrer: String(message.referrer || ''), media: message.media === true }, expires: Date.now() + 5 * 60 * 1000 };
      await chrome.storage.local.set({ [key]: entry });
      await chrome.alarms.create(key, { when: entry.expires });
    }
    if (!entry) throw new Error(tr('Persetujuan berakhir. Kembali ke situs sumber.', 'Approval expired. Return to the original site.'));
    if (message.action === 'early:get' || message.action === 'early:create') return { ok: true, phase: entry.phase, item: entry.item };
    if (!['early:accept', 'early:chrome', 'early:cancel'].includes(message.action)) throw new Error('Aksi tidak dikenal.');
    if (message.action === 'early:accept') {
      if (entry.phase !== 'approval') throw new Error(tr('Kiriman pernah diproses. Periksa RDM; jangan kirim ulang.', 'Already processed. Check RDM and do not resend the download.'));
      const policy = ['numbered', 'reject', 'replace'].includes(message.conflictPolicy) ? message.conflictPolicy : 'numbered';
      if (policy === 'replace' && message.replaceConfirmed !== true) throw new Error(tr('Konfirmasi penghapusan file lama diperlukan.', 'Confirm deletion of the existing file.'));
      entry.phase = 'sending';
      await chrome.storage.local.set({ [key]: entry });
      try {
        await add(entry.item.url, message.useSession === true, String(message.name || '').trim().slice(0, 240) || undefined, policy, entry.item.referrer || undefined, message.folder, entry.item.media);
      } catch (error) {
        if (error?.preSend) {
          entry.phase = 'approval';
          await chrome.storage.local.set({ [key]: entry });
          throw error;
        }
        entry.phase = 'uncertain';
        await chrome.storage.local.set({ [key]: entry });
        throw new Error(tr('Status kiriman belum pasti. Periksa RDM sebelum melanjutkan di Chrome.', 'Delivery status unknown. Check RDM before continuing in Chrome.'));
      }
      entry.phase = 'accepted';
      await chrome.storage.local.set({ [key]: entry });
      await finishAttachmentCapture(token, 'accepted');
    } else if (entry.phase === 'accepted') {
      throw new Error(tr('RDM sudah menerima kiriman. Jangan mulai salinan Chrome.', 'RDM accepted the download. Do not start another copy in Chrome.'));
    } else {
      if (entry.phase === 'closed') throw new Error(tr('Persetujuan sudah ditutup.', 'The approval window has closed.'));
      if (message.action === 'early:chrome') {
        if (!await chrome.permissions.contains({ permissions: ['downloads'] })) throw new Error(tr('Izin unduhan Chrome diperlukan.', 'Chrome download permission is required.'));
        // Extension-created downloads are excluded by the normal capture listener.
        await chrome.downloads.download({ url: entry.item.url });
      }
      entry.phase = 'closed';
      await chrome.storage.local.set({ [key]: entry });
      await finishAttachmentCapture(token, 'closed');
    }
    return { ok: true };
  });
}
chrome.alarms.onAlarm.addListener(async alarm => {
  if (!alarm.name.startsWith('early:')) return;
  await updateCapture(alarm.name.slice(6), async () => {
    const entry = (await chrome.storage.local.get(alarm.name))[alarm.name];
    if (entry) await chrome.storage.local.set({ [alarm.name]: { phase: 'expired', expires: entry.expires } });
    await finishAttachmentCapture(alarm.name.slice(6), 'expired');
  });
});
