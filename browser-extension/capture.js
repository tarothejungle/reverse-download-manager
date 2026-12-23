// Persist pending approvals across MV3 worker suspension, never cookies.
const captureLocks = new Set();
const captureUpdates = new Map();
const captureNames = new Map();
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
  await chrome.storage.local.remove(captureKey(entry.id));
  await chrome.alarms.clear(captureKey(entry.id));
}
function eligibleCapture(item) {
  if (item.incognito || item.byExtensionId || item.state !== 'in_progress' || item.paused) return false;
  if (item.danger && item.danger !== 'safe') return false;
  try { return ['http:', 'https:'].includes(new URL(item.finalUrl || item.url).protocol); }
  catch { return false; }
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
  const entry = { id: item.id, filename: captureNames.get(item.id) || captureFilename(item), browserCancelled: true, windowId: null, phase: 'approval', expires: Date.now() + 5 * 60 * 1000 };
  captureNames.delete(item.id);
  // Persist before cancellation. Never recreate a canceled request without consent.
  await saveCapture(entry);
  try {
    await chrome.alarms.create(captureKey(item.id), { when: entry.expires });
    await chrome.downloads.cancel(item.id);
    const [current] = await chrome.downloads.search({ id: item.id });
    if (!chromeUserCancelled(current)) { await releaseCapture(entry); return; }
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
  if (!entry) throw new Error('Persetujuan berakhir. Periksa unduhan di Chrome.');
  if (message.action === 'capture:get') {
    const [item] = await chrome.downloads.search({ id });
    if (!item) throw new Error('Unduhan tidak ditemukan.');
    if (entry.phase === 'approval' && !chromeUserCancelled(item) && (item.state !== 'in_progress' || !item.paused)) {
      await releaseCapture(entry);
      throw new Error('Unduhan tidak lagi dijeda. Gunakan Chrome untuk memeriksa status.');
    }
    return { ok: true, item: { url: item.finalUrl || item.url, filename: entry.filename || captureFilename(item), size: item.totalBytes, mime: item.mime }, phase: entry.phase, chromeCancelled: chromeUserCancelled(item) };
  }
  if (captureLocks.has(id)) throw new Error('Permintaan sedang diproses.');
  captureLocks.add(id);
  try {
    if (entry.phase === 'accepted') {
      // Native delivery already acknowledged. Never send this download twice.
      const [current] = await chrome.downloads.search({ id });
      if (!chromeUserCancelled(current)) await chrome.downloads.cancel(id);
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
      const [current] = await chrome.downloads.search({ id });
      if (!chromeUserCancelled(current)) await chrome.downloads.cancel(id);
      await releaseCapture(entry); return { ok: true };
    }
    if (entry.phase !== 'approval') throw new Error('Status kiriman belum pasti. Periksa RDM sebelum mencoba lagi.');
    if (message.action !== 'capture:accept') throw new Error('Aksi tidak dikenal.');
    const policy = ['reject', 'numbered', 'replace'].includes(message.conflictPolicy) ? message.conflictPolicy : 'numbered';
    if (policy === 'replace' && message.replaceConfirmed !== true) throw new Error('Konfirmasi penghapusan file lama diperlukan.');
    const [item] = await chrome.downloads.search({ id });
    if (!item || (!chromeUserCancelled(item) && (item.state !== 'in_progress' || !item.paused))) throw new Error('Unduhan tidak lagi dijeda. Gunakan Chrome untuk memeriksa status.');
    entry.phase = 'sending';
    await saveCapture(entry);
    try {
      await add(item.finalUrl || item.url, message.useSession === true, String(message.name || '').trim().slice(0, 240) || entry.filename || captureFilename(item) || undefined, policy, item.referrer, message.folder);
    } catch (error) {
      if (error?.preSend) {
        // Nothing reached RDLM: keep the approval usable so the user can fix
        // consent or login and press the button again.
        entry.phase = 'approval';
        await saveCapture(entry);
        throw error;
      }
      // A lost native reply may still mean RDLM accepted the request.
      entry.phase = 'uncertain';
      await saveCapture(entry);
      throw new Error(`${error.message} Status kiriman belum pasti. Periksa RDM sebelum memilih unduhan baru di Chrome.`);
    }
    entry.phase = 'accepted';
    await saveCapture(entry);
    try { if (!chromeUserCancelled(item)) await chrome.downloads.cancel(id); }
    catch { throw new Error('RDM menerima kiriman, tetapi Chrome gagal dibatalkan. Klik lagi untuk membatalkan Chrome saja; jangan kirim ulang.'); }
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
        await chrome.downloads.cancel(current.id).then(() => releaseCapture(current)).catch(() => {});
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
      await chrome.downloads.cancel(entry.id).then(() => releaseCapture(entry)).catch(() => {});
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
        await chrome.downloads.cancel(current.id).then(() => releaseCapture(current)).catch(() => {});
      } else { await resumeCapture(current).catch(() => {}); }
    });
  }
});
