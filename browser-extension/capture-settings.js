const CAPTURE_ORIGINS = ['http://*/*', 'https://*/*'];
const CAPTURE_SCRIPT_IDS = ['rdm-direct-links', 'rdm-cpanel-download'];
// Script names from releases before 0.2.57, removed after an upgrade.
const OLD_CAPTURE_SCRIPT_IDS = ['rdlm-direct-links', 'rdlm-cpanel-download'];
let captureSettingsQueue = Promise.resolve();

async function captureAllowed(link) {
  let url;
  try { url = new URL(link); } catch { return false; }
  if (!['http:', 'https:'].includes(url.protocol)) return false;
  const state = await chrome.storage.local.get(['autoCapture', 'captureExcludedSites', 'captureScope', 'captureSitePatterns']);
  if (state.captureScope === 'sites' && !(state.captureSitePatterns || []).includes(hostPattern(url))) return false;
  return state.autoCapture !== false && !(state.captureExcludedSites || []).includes(hostPattern(url)) &&
    await chrome.permissions.contains({ origins: [hostPattern(url)] });
}

async function syncCaptureScripts() {
  const old = await chrome.scripting.getRegisteredContentScripts({ ids: OLD_CAPTURE_SCRIPT_IDS });
  if (old.length) await chrome.scripting.unregisterContentScripts({ ids: old.map(script => script.id) });
  const state = await chrome.storage.local.get(['autoCapture', 'captureExcludedSites', 'captureScope', 'captureSitePatterns']);
  const granted = await chrome.permissions.getAll();
  await syncAttachmentCapture(state);
  const permitted = (granted.origins || []).flatMap(pattern => pattern === '<all_urls>' ? CAPTURE_ORIGINS : /^(?:https?|\*):\/\//.test(pattern) ? [pattern] : []);
  const matches = state.captureScope === 'sites'
    ? (await Promise.all((state.captureSitePatterns || []).map(async pattern => await chrome.permissions.contains({origins:[pattern]}) ? pattern : null))).filter(Boolean)
    : permitted;
  const registered = await chrome.scripting.getRegisteredContentScripts({ ids: CAPTURE_SCRIPT_IDS });
  if (state.autoCapture === false || !matches.length) {
    if (registered.length) await chrome.scripting.unregisterContentScripts({ ids: registered.map(script => script.id) });
    await chrome.storage.local.set({ capturePermissionRevision: Date.now() });
    return;
  }
  const common = { matches, excludeMatches: state.captureExcludedSites || [], runAt: 'document_start', persistAcrossSessions: true };
  for (const script of [
    { ...common, id: CAPTURE_SCRIPT_IDS[0], allFrames:true, js: ['media.js', 'direct-links.js'] },
    { ...common, id: CAPTURE_SCRIPT_IDS[1], js: ['cpanel-download.js', 'download-frames.js', 'drive-download.js'], world: 'MAIN' }
  ]) {
    if (registered.some(current => current.id === script.id)) await chrome.scripting.updateContentScripts([script]);
    else await chrome.scripting.registerContentScripts([script]);
  }
  await chrome.storage.local.set({ capturePermissionRevision: Date.now() });
}

function refreshCaptureScripts() {
  return queueCaptureSettings(syncCaptureScripts);
}

function queueCaptureSettings(work) {
  captureSettingsQueue = captureSettingsQueue.catch(() => {}).then(work);
  return captureSettingsQueue;
}

function initializeCaptureSettings(details) {
  return queueCaptureSettings(async () => {
    const state = await chrome.storage.local.get(['autoCapture', 'captureSettingsVersion', 'captureScope']);
    if (state.captureSettingsVersion !== 1 || !['global', 'sites'].includes(state.captureScope)) {
      const fresh = details?.reason === 'install';
      const scripts = await chrome.scripting.getRegisteredContentScripts({ ids: [CAPTURE_SCRIPT_IDS[0], OLD_CAPTURE_SCRIPT_IDS[0]] });
      const previousSites = (scripts[0]?.matches || []).filter(pattern => /^https?:\/\/[^*]+\/\*$/.test(pattern));
      await chrome.storage.local.set({
        captureSettingsVersion: 1,
        ...(state.autoCapture === undefined ? { autoCapture: true } : {}),
        captureScope: fresh ? 'global' : 'sites',
        captureSitePatterns: fresh ? [] : previousSites,
        captureGlobalOffer: !fresh
      });
    }
    await syncCaptureScripts();
  });
}

function captureSettingsMessage(message, sender) {
  return queueCaptureSettings(() => applyCaptureSettingsMessage(message, sender));
}

async function applyCaptureSettingsMessage(message, sender) {
  const page = sender.url?.split(/[?#]/)[0];
  if (message.action === 'settings:mediaFrame') {
    if (!sender.tab || sender.tab.incognito || !(sender.frameId > 0) || !sender.tab.url ||
        !await captureAllowed(sender.tab.url) || !await captureAllowed(sender.url)) return {ok:false};
    if (Array.isArray(message.items)) await chrome.tabs.sendMessage(sender.tab.id, {
      action:'media:frame', frame:sender.frameId, page:sender.tab.url, player:new URL(sender.url).origin, items:message.items.slice(0,32)
    }, {frameId:0});
    return {ok:true,enabled:true};
  }
  if (message.action === 'settings:allowed') {
    if (!sender.tab || sender.tab.incognito || sender.frameId !== 0) throw Error('Tab sumber diperlukan.');
    return { ok: true, enabled: await captureAllowed(sender.url) };
  }
  if (page !== chrome.runtime.getURL('popup.html')) throw Error('Popup ekstensi diperlukan.');
  if (message.action === 'settings:setGlobal') {
    if (typeof message.enabled !== 'boolean') throw Error('Pilihan penangkap tidak valid.');
    if (message.enabled && !await chrome.permissions.contains({ origins: CAPTURE_ORIGINS })) throw Error(tr('Izin semua situs belum diberikan.', 'Allow access to all sites first.'));
    await chrome.storage.local.set({ autoCapture: message.enabled, ...(message.enabled ? {captureScope:'global'} : {}), captureGlobalOffer: false });
    await syncCaptureScripts();
  } else if (message.action === 'settings:setSite') {
    const url = new URL(message.origin);
    if (!['http:', 'https:'].includes(url.protocol) || typeof message.enabled !== 'boolean') throw Error(tr('Situs tidak didukung.', 'Unsupported site.'));
    const pattern = hostPattern(url);
    if (message.enabled && !await chrome.permissions.contains({origins:[pattern]})) throw Error(tr('Izin situs belum diberikan.', 'Allow access to this site first.'));
    const { captureExcludedSites = [], captureSitePatterns = [] } = await chrome.storage.local.get(['captureExcludedSites', 'captureSitePatterns']);
    await chrome.storage.local.set({ captureExcludedSites: message.enabled ? captureExcludedSites.filter(site => site !== pattern) : [...new Set([...captureExcludedSites, pattern])],
      captureSitePatterns: message.enabled ? [...new Set([...captureSitePatterns, pattern])] : captureSitePatterns.filter(site => site !== pattern) });
    await syncCaptureScripts();
  } else if (message.action !== 'settings:get') throw Error('Aksi tidak dikenal.');
  const state = await chrome.storage.local.get(['autoCapture', 'captureExcludedSites', 'captureGlobalOffer', 'captureScope', 'captureSitePatterns']);
  return { ok: true, enabled: state.autoCapture !== false, excludedSites: state.captureExcludedSites || [],
    scope: state.captureScope || 'global', sitePatterns: state.captureSitePatterns || [],
    globalPermission: await chrome.permissions.contains({ origins: CAPTURE_ORIGINS }), offer: state.captureGlobalOffer === true };
}

chrome.permissions.onAdded.addListener(() => { refreshCaptureScripts().catch(() => {}); });
chrome.permissions.onRemoved.addListener(() => { refreshCaptureScripts().catch(() => {}); });
chrome.runtime.onStartup.addListener(() => { initializeCaptureSettings().catch(() => {}); });
