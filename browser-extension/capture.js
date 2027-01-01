// Persist pending approvals across MV3 worker suspension, never cookies.
const captureLocks = new Set();
const captureUpdates = new Map();
const captureNames = new Map();
// The downloads API hides the request method. A file that answers a submitted form stays
// in the browser unless the user lets RDM send the same form again. Form fields can be
// secret, so they live only in this worker's memory.
const requestForms = new Map();
const formDownloads = new Map();
const formBodies = new Map();
const withoutHash = link => link.split('#')[0];
const pageRequests = { urls: ['http://*/*', 'https://*/*'], types: ['main_frame', 'sub_frame'] };
const responseHeader = (headers, name) => headers?.find(header => header.name.toLowerCase() === name)?.value || '';
chrome.webRequest?.onBeforeRequest?.addListener(({ requestId, method, requestBody }) => {
  if (method !== 'POST') { requestForms.delete(requestId); return; }
  if (!requestBody?.formData) return;
  // Chrome groups repeated fields, so only the order between different names can change.
  const body = new URLSearchParams(Object.entries(requestBody.formData).flatMap(([name, values]) => values.map(value => [name, value]))).toString();
  if (body.length <= 512 * 1024) requestForms.set(requestId, body);
}, pageRequests, ['requestBody']);
chrome.webRequest?.onBeforeSendHeaders?.addListener(({ requestId, requestHeaders }) => {
  // Uploads (multipart) cannot be rebuilt: Chrome hides the file contents.
  if (!responseHeader(requestHeaders, 'content-type').toLowerCase().startsWith('application/x-www-form-urlencoded')) requestForms.delete(requestId);
}, pageRequests, ['requestHeaders']);
chrome.webRequest?.onHeadersReceived?.addListener(({ requestId, url, method, statusCode, responseHeaders }) => {
  const link = withoutHash(url);
  formDownloads.delete(link);
  if (method === 'GET') return;
  const page = responseHeader(responseHeaders, 'content-type').toLowerCase().startsWith('text/html')
    && !responseHeader(responseHeaders, 'content-disposition').toLowerCase().startsWith('attachment');
  const form = { body: page ? undefined : requestForms.get(requestId) };
  if (statusCode < 300 || statusCode >= 400) requestForms.delete(requestId);
  formDownloads.set(link, form);
  if (formDownloads.size > 128) formDownloads.delete(formDownloads.keys().next().value);
  setTimeout(() => { form.body = undefined; }, 60 * 1000);
}, pageRequests, ['responseHeaders']);
chrome.webRequest?.onErrorOccurred?.addListener(({ requestId }) => { requestForms.delete(requestId); }, pageRequests);
function updateCapture(id, operation) {
  const previous = captureUpdates.get(id) || Promise.resolve();
  const next = previous.catch(() => {}).then(operation);
  captureUpdates.set(id, next);
  const cleanup = () => { if (captureUpdates.get(id) === next) captureUpdates.delete(id); };
  next.then(cleanup, cleanup);
  return next;
}
const captureKey = id => `capture:${id}`;
function captureFilename(item, fallback = '') {
  const name = (item.filename || '').split(/[\\/]/).pop();
  return name && !['download', 'downloadfile'].includes(name.toLowerCase()) ? name : fallback;
}
function chromeUserCancelled(item) {
  return item?.state === 'interrupted' && item.error === 'USER_CANCELED';
}
async function pendingCapture(id) {
  return (await chrome.storage.local.get(captureKey(id)))[captureKey(id)];
}
async function saveCapture(entry) {
  await chrome.storage.local.set({ [captureKey(entry.id)]: entry });
}
async function releaseCapture(entry) {
  captureNames.delete(entry.id);
  formBodies.delete(entry.id);
  await chrome.storage.local.remove(captureKey(entry.id));
  await chrome.alarms.clear(captureKey(entry.id));
}
function eligibleCapture(item) {
  if (item.incognito || item.byExtensionId || item.state !== 'in_progress' || item.paused) return false;
  if (item.danger && item.danger !== 'safe') return false;
  const form = formDownloads.get(withoutHash(item.finalUrl || item.url || ''));
  if (form && form.body === undefined) return false;
  try { return ['http:', 'https:'].includes(new URL(item.finalUrl || item.url).protocol); }
  catch { return false; }
}
// A form download is only paused, and Chrome still finishes a file it already received.
function browserHolds(entry, item) {
  return chromeUserCancelled(item) || (item?.state === 'in_progress' && item.paused) || (entry.form === true && item?.state === 'complete');
}
async function dropBrowserCopy(entry) {
  const [item] = await chrome.downloads.search({ id: entry.id });
  if (entry.form && item?.state === 'complete') await chrome.downloads.removeFile(entry.id);
  else if (!chromeUserCancelled(item)) await chrome.downloads.cancel(entry.id);
}
async function resumeCapture(entry) {
  const [item] = await chrome.downloads.search({ id: entry.id });
  if (item?.state === 'in_progress' && item.paused) await chrome.downloads.resume(entry.id);
  await releaseCapture(entry);
}
function captureCreated(item) {
  return updateCapture(item.id, () => createCapture(item));
}
async function createCapture(item) {
  // Filename events may omit extension attribution. Read current download state
  // before deciding whether to cancel, including explicit browser fallback copies.
  const [current] = await chrome.downloads.search({ id: item.id });
  if (!current) return;
  item = { ...item, ...current };
  const { autoCapture = true } = await chrome.storage.local.get('autoCapture');
  if (!autoCapture || !eligibleCapture(item) || await pendingCapture(item.id)) return;
  if (!await captureAllowed(item.referrer || item.finalUrl || item.url)) return;
  const form = formDownloads.get(withoutHash(item.finalUrl || item.url))?.body;
  if (form !== undefined) formBodies.set(item.id, form);
  const entry = { id: item.id, filename: captureNames.get(item.id) || captureFilename(item), form: form !== undefined, browserCancelled: form === undefined, windowId: null, phase: 'approval', expires: Date.now() + 5 * 60 * 1000 };
  captureNames.delete(item.id);
  // Persist before cancellation. Never recreate a canceled request without consent.
  await saveCapture(entry);
  try {
    await chrome.alarms.create(captureKey(item.id), { when: entry.expires });
    // The browser cannot repeat a form download either, so it keeps its copy on hold.
    await (entry.form ? chrome.downloads.pause(item.id) : chrome.downloads.cancel(item.id));
    const [current] = await chrome.downloads.search({ id: item.id });
    if (entry.form ? !current?.paused : !chromeUserCancelled(current)) { await releaseCapture(entry); return; }
    const win = await chrome.windows.create({ url: chrome.runtime.getURL(`confirm.html?id=${item.id}`), type: 'popup', width: 520, height: 640 });
    entry.windowId = win.id;
    await saveCapture(entry);
  } catch {
    const [current] = await chrome.downloads.search({ id: item.id }).catch(() => []);
    if (chromeUserCancelled(current)) {
      // Keep recovery metadata until expiry if the approval window could not open.
      // Never silently replay a one-use URL after cancellation.
      await saveCapture(entry).catch(() => {});
    } else await resumeCapture(entry).catch(() => {});
  }
}
function handleCaptureMessage(message) {
  return updateCapture(message.id, () => processCaptureMessage(message));
}
async function processCaptureMessage(message) {
  const id = message.id;
  if (!Number.isSafeInteger(id) || id < 0) throw new Error('ID unduhan tidak valid.');
  if (!['capture:get', 'capture:accept', 'capture:chrome', 'capture:cancel'].includes(message.action)) throw new Error('Aksi tidak dikenal.');
  const entry = await pendingCapture(id);
  if (!entry) throw new Error(tr('Persetujuan berakhir. Periksa unduhan di Chrome.', 'Approval expired. Check your downloads in Chrome.'));
  if (message.action === 'capture:get') {
    const [item] = await chrome.downloads.search({ id });
    if (!item) throw new Error(tr('Unduhan tidak ditemukan.', 'Download not found.'));
    if (entry.phase === 'approval' && !browserHolds(entry, item)) {
      await releaseCapture(entry);
      throw new Error(tr('Unduhan tidak lagi dijeda. Gunakan Chrome untuk memeriksa status.', 'The download is no longer paused. Check its status in Chrome.'));
    }
    return { ok: true, item: { url: item.finalUrl || item.url, filename: entry.filename || captureFilename(item), size: item.totalBytes, mime: item.mime }, phase: entry.phase, form: entry.form === true, saved: item.state === 'complete', chromeCancelled: chromeUserCancelled(item) };
  }
  if (captureLocks.has(id)) throw new Error(tr('Permintaan sedang diproses.', 'This request is already in progress.'));
  captureLocks.add(id);
  try {
    if (entry.phase === 'accepted') {
      // Native delivery already acknowledged. Never send this download twice.
      await dropBrowserCopy(entry);
      await releaseCapture(entry);
      return { ok: true };
    }
    if (message.action === 'capture:chrome') {
      const [item] = await chrome.downloads.search({ id });
      if (chromeUserCancelled(item)) {
        // Explicit fallback only; extension-created copies bypass auto-capture.
        await chrome.downloads.download({ url: item.finalUrl || item.url });
        await releaseCapture(entry);
      } else await resumeCapture(entry);
      return { ok: true };
    }
    if (message.action === 'capture:cancel') {
      await dropBrowserCopy(entry);
      await releaseCapture(entry); return { ok: true };
    }
    if (entry.phase !== 'approval') throw new Error(tr('Status kiriman belum pasti. Periksa RDM sebelum mencoba lagi.', 'Delivery status unknown. Check RDM before retrying.'));
    if (message.action !== 'capture:accept') throw new Error('Aksi tidak dikenal.');
    const policy = ['reject', 'numbered', 'replace'].includes(message.conflictPolicy) ? message.conflictPolicy : 'numbered';
    if (policy === 'replace' && message.replaceConfirmed !== true) throw new Error(tr('Konfirmasi penghapusan file lama diperlukan.', 'Confirm deletion of the existing file.'));
    const [item] = await chrome.downloads.search({ id });
    if (!item || !browserHolds(entry, item)) throw new Error(tr('Unduhan tidak lagi dijeda. Gunakan Chrome untuk memeriksa status.', 'The download is no longer paused. Check its status in Chrome.'));
    const form = formBodies.get(id);
    if (entry.form && form === undefined) throw new Error(tr('Isi formulir sudah tidak tersimpan. Lanjutkan di Chrome.', 'The form data is no longer available. Continue in Chrome.'));
    entry.phase = 'sending';
    await saveCapture(entry);
    try {
      await add(item.finalUrl || item.url, message.useSession === true, String(message.name || '').trim().slice(0, 240) || entry.filename || captureFilename(item) || undefined, policy, item.referrer, message.folder, false, form);
    } catch (error) {
      if (error?.preSend) {
        // Nothing reached RDM: keep the approval usable so the user can fix
        // consent or login and press the button again.
        entry.phase = 'approval';
        await saveCapture(entry);
        throw error;
      }
      if (entry.form) {
        // Chrome still holds the answer to the first request: continuing sends nothing twice.
        await resumeCapture(entry);
        throw new Error(`${error.message} ` + tr('Filenya tetap ada di unduhan Chrome.', 'Your file is still available in Chrome downloads.'));
      }
      // A lost native reply may still mean RDM accepted the request.
      entry.phase = 'uncertain';
      await saveCapture(entry);
      throw new Error(`${error.message} ` + tr('Status kiriman belum pasti. Periksa RDM sebelum memilih unduhan baru di Chrome.', 'Delivery status unknown. Check RDM before starting a new download in Chrome.'));
    }
    entry.phase = 'accepted';
    await saveCapture(entry);
    try { await dropBrowserCopy(entry); }
    catch { throw new Error(tr('RDM menerima kiriman, tetapi Chrome gagal dibatalkan. Klik lagi untuk membatalkan Chrome saja; jangan kirim ulang.', 'RDM accepted the download. Click again to cancel only the Chrome copy. Do not resend it.')); }
    await releaseCapture(entry);
    return { ok: true };
  } finally { captureLocks.delete(id); }
}
let captureListenerBound = false;
function bindCaptureListener() {
  if (captureListenerBound || !chrome.downloads?.onCreated) return;
  chrome.downloads.onCreated.addListener(item => { captureCreated(item).catch(() => {}); });
  chrome.downloads.onDeterminingFilename?.addListener((item, suggest) => {
    // Hold filename selection only through permission checks and cancellation,
    // never through user approval. Otherwise Chrome opens Save As first.
    const name = captureFilename(item);
    if (name) {
      captureNames.set(item.id, name);
      if (captureNames.size > 128) captureNames.delete(captureNames.keys().next().value);
    }
    updateCapture(item.id, async () => {
      await createCapture(item);
      const entry = await pendingCapture(item.id);
      if (entry && entry.phase === 'approval') {
        entry.filename = captureFilename(item, entry.filename);
        await saveCapture(entry);
        captureNames.delete(item.id);
      }
    }).catch(() => {}).finally(() => suggest());
    return true;
  });
  captureListenerBound = true;
}
bindCaptureListener();
chrome.permissions.onAdded.addListener(bindCaptureListener);
chrome.windows.onRemoved.addListener(async windowId => {
  const entries = Object.values(await chrome.storage.local.get(null));
  for (const entry of entries) {
    if (entry?.windowId !== windowId) continue;
    await updateCapture(entry.id, async () => {
      const current = await pendingCapture(entry.id);
      if (!current) return;
      if (current.phase === 'accepted') {
        await dropBrowserCopy(current).then(() => releaseCapture(current)).catch(() => {});
      } else { await resumeCapture(current).catch(() => {}); }
    });
  }
});
chrome.alarms.onAlarm.addListener(async alarm => {
  if (!alarm.name.startsWith('capture:')) return;
  await updateCapture(Number(alarm.name.slice(8)), async () => {
    const entry = await pendingCapture(Number(alarm.name.slice(8)));
    if (!entry) return;
    if (entry.phase === 'accepted') {
      await dropBrowserCopy(entry).then(() => releaseCapture(entry)).catch(() => {});
    } else { await resumeCapture(entry).catch(() => {}); }
  });
});
chrome.storage.onChanged.addListener(async (changes, area) => {
  if (area !== 'local' || changes.autoCapture?.newValue !== false) return;
  for (const entry of Object.values(await chrome.storage.local.get(null))) {
    if (entry?.phase !== 'approval') continue;
    await updateCapture(entry.id, async () => {
      const current = await pendingCapture(entry.id);
      if (current?.phase === 'approval') await resumeCapture(current).catch(() => {});
    });
  }
});
chrome.runtime.onStartup.addListener(async () => {
  for (const [key, entry] of Object.entries(await chrome.storage.local.get(null))) {
    if (!key.startsWith('capture:')) continue;
    await updateCapture(entry.id, async () => {
      const current = await pendingCapture(entry.id);
      if (!current) return;
      if (current.phase === 'accepted') {
        await dropBrowserCopy(current).then(() => releaseCapture(current)).catch(() => {});
      } else { await resumeCapture(current).catch(() => {}); }
    });
  }
});
