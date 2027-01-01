const ATTACHMENT_RULE_ID = 41001;

async function syncAttachmentCapture(state) {
  if (!chrome.declarativeNetRequest) return;
  const removeRuleIds = [ATTACHMENT_RULE_ID];
  // Cross-host redirects need global consent. Site-only capture keeps existing hooks.
  const enabled = state.autoCapture !== false && state.captureScope === 'global' &&
    await chrome.permissions.contains({ origins: CAPTURE_ORIGINS });
  const excluded = [...new Set((state.captureExcludedSites || []).map(pattern => {
    try { return new URL(pattern.replace('*://', 'https://')).hostname.replace(/^\*\./, ''); }
    catch { return null; }
  }).filter(Boolean))];
  const addRules = enabled ? [{
    id: ATTACHMENT_RULE_ID, priority: 1,
    action: { type: 'redirect', redirect: {
      regexSubstitution: chrome.runtime.getURL('attachment-bridge.html') + '#\\0'
    } },
    condition: {
      regexFilter: '^https?://[^/@]+/.*', resourceTypes: ['main_frame'], requestMethods: ['get'],
      responseHeaders: [{ header: 'content-disposition', values: ['attachment', 'attachment;*'] }],
      ...(excluded.length ? { excludedInitiatorDomains: excluded, excludedRequestDomains: excluded } : {})
    }
  }] : [];
  await chrome.declarativeNetRequest.updateDynamicRules({ removeRuleIds, addRules });
}

const attachmentKey = token => `attachment:${token}`;
const attachmentInfoUrl = token => chrome.runtime.getURL('attachment.html') + '#' + token;
const attachmentPopupUrl = token => chrome.runtime.getURL('confirm.html') + '#' + new URLSearchParams({token, attachment:'1'});

function attachmentHttpUrl(value) {
  try {
    const url = new URL(value);
    return ['http:', 'https:'].includes(url.protocol) && !url.username && !url.password ? url.href : '';
  } catch { return ''; }
}

// 204 prevents navigation commit. MIME is mandatory: without it Chromium creates
// a canceled bridge.html download even though the source document survives.
function holdAttachmentNavigation(event) {
  const url = new URL(event.request.url);
  if (url.href.split(/[?#]/)[0] !== chrome.runtime.getURL('attachment-bridge.html') ||
      event.request.method !== 'GET' || event.request.mode !== 'navigate') return;
  event.respondWith(Promise.resolve(new Response(null, {
    status: 204, headers: {'Content-Type':'text/html; charset=utf-8'}
  })));
}

async function captureAttachmentRedirect(details) {
  if (details.tabId < 0 || details.frameId !== 0 || details.type !== 'main_frame' || details.method !== 'GET' ||
      details.redirectUrl !== chrome.runtime.getURL('attachment-bridge.html') + '#' + details.url ||
      !attachmentHttpUrl(details.url)) return;
  const state = await chrome.storage.local.get(['autoCapture', 'captureScope']);
  if (state.autoCapture === false || state.captureScope !== 'global' ||
      !await chrome.permissions.contains({origins:CAPTURE_ORIGINS}) || !await captureAllowed(details.url)) return;
  const tab = await chrome.tabs.get(details.tabId);
  if (tab.incognito) return;
  let source = tab;
  if (!attachmentHttpUrl(tab.url) && Number.isInteger(tab.openerTabId)) {
    try { source = await chrome.tabs.get(tab.openerTabId); } catch {}
  }
  const referrer = attachmentHttpUrl(source.url);
  if (referrer && !await captureAllowed(referrer)) return;
  const requestKey = `attachment-request:${details.requestId}`;
  return updateCapture(requestKey, async () => {
    if ((await chrome.storage.session.get(requestKey))[requestKey]) return;
    const token = crypto.randomUUID(), expires = Date.now() + 5 * 60 * 1000;
    await chrome.storage.session.set({[requestKey]:{token,expires}});
    return updateCapture(token, async () => {
      const entry = {token,requestKey,tabId:tab.id,returnTabId:source.id,windowId:tab.windowId,
        infoTabId:null,popupWindowId:null,phase:'approval',expires};
      await chrome.storage.local.set({[`early:${token}`]:{phase:'approval',expires,
        item:{url:details.url,filename:'',size:-1,referrer}}});
      await chrome.storage.session.set({[attachmentKey(token)]:entry});
      await chrome.alarms.create(`early:${token}`,{when:expires});
      const info = await chrome.tabs.create({url:attachmentInfoUrl(token),windowId:tab.windowId,
        openerTabId:source.windowId === tab.windowId ? source.id : tab.id,active:true});
      entry.infoTabId = info.id;
      await chrome.storage.session.set({[attachmentKey(token)]:entry});
    });
  });
}

async function attachmentCaptureMessage(message, sender) {
  const token = message.token;
  if (typeof token !== 'string' || !/^[a-f0-9-]{36}$/.test(token) ||
      sender.url !== attachmentInfoUrl(token) || !sender.tab || sender.tab.incognito || sender.frameId !== 0) {
    throw Error('Tab informasi penangkapan diperlukan.');
  }
  return updateCapture(token, async () => {
    const entry = (await chrome.storage.session.get(attachmentKey(token)))[attachmentKey(token)];
    if (!entry || entry.infoTabId !== sender.tab.id || entry.expires <= Date.now() || entry.phase !== 'approval') {
      throw Error(tr('Persetujuan berakhir. Kembali ke situs sumber.', 'Approval expired. Return to the original site.'));
    }
    const early = (await chrome.storage.local.get(`early:${token}`))[`early:${token}`];
    if (!early?.item) throw Error(tr('Persetujuan berakhir. Kembali ke situs sumber.', 'Approval expired. Return to the original site.'));
    if (message.action === 'attachment:get') return {ok:true,phase:early.phase};
    if (message.action !== 'attachment:prepare') throw Error('Aksi tidak dikenal.');
    if (!await captureAllowed(early.item.url)) throw Error(tr('Penangkap nonaktif atau izin sumber berubah. Kembali ke situs sumber.', 'Capture is off or permissions changed. Return to the original site.'));
    if (entry.popupWindowId !== null) {
      try { await chrome.windows.update(entry.popupWindowId,{focused:true}); return {ok:true,opened:true}; } catch {}
    }
    // Recover an opening interrupted by worker suspension without duplicating it.
    const existing = (await chrome.tabs.query({})).find(tab => tab.url === attachmentPopupUrl(token));
    if (existing) {
      entry.popupWindowId = existing.windowId;
    } else {
      const popup = await chrome.windows.create({url:attachmentPopupUrl(token),type:'popup',width:520,height:640});
      entry.popupWindowId = popup.id;
    }
    await chrome.storage.session.set({[attachmentKey(token)]:entry});
    return {ok:true,opened:true};
  });
}

// Called under the approval's updateCapture lock, only after a terminal decision.
async function finishAttachmentCapture(token, phase, closePopup = false) {
  const key = attachmentKey(token), entry = (await chrome.storage.session.get(key))[key];
  if (!entry) return;
  entry.phase = phase;
  await chrome.storage.session.set({[key]:entry});
  if (phase === 'expired') return;
  try {
    const info = await chrome.tabs.get(entry.infoTabId);
    if (info.url === attachmentInfoUrl(token)) await chrome.tabs.remove(info.id);
  } catch {}
  if (closePopup && entry.popupWindowId !== null) {
    try {
      const tabs = await chrome.tabs.query({windowId:entry.popupWindowId});
      if (tabs.some(tab=>tab.url === attachmentPopupUrl(token))) await chrome.windows.remove(entry.popupWindowId);
    } catch {}
  }
  try {
    const source = await chrome.tabs.get(entry.returnTabId);
    if (!source.incognito && source.windowId === entry.windowId) {
      await chrome.tabs.update(source.id,{active:true});
      // Raising Chrome after a successful send can cover the native progress window.
      if (phase === 'closed') {
        await chrome.windows.update(source.windowId,{focused:true});
      }
    }
  } catch {}
}

async function attachmentSurfaceClosed(kind, id) {
  const state = await chrome.storage.session.get(null);
  for (const entry of Object.values(state)) {
    if (!entry.token || entry.phase !== 'approval' || entry[kind] !== id) continue;
    await updateCapture(entry.token, async () => {
      const key = `early:${entry.token}`, early = (await chrome.storage.local.get(key))[key];
      if (early?.phase !== 'approval') return;
      early.phase = 'closed';
      await chrome.storage.local.set({[key]:early});
      await finishAttachmentCapture(entry.token,'closed',kind === 'infoTabId');
    });
  }
}

self.addEventListener('fetch',holdAttachmentNavigation);
chrome.webRequest.onBeforeRedirect.addListener(details => {
  captureAttachmentRedirect(details).catch(async () => {
    await chrome.action.setBadgeText({text:'!'});
    await chrome.action.setTitle({title:'Persetujuan gagal dibuka. Kembali ke situs sumber; tidak ada file dikirim ke RDM.'});
  });
},{urls:['http://*/*','https://*/*'],types:['main_frame']});
chrome.tabs.onRemoved.addListener(id => attachmentSurfaceClosed('infoTabId',id).catch(()=>{}));
chrome.windows.onRemoved.addListener(id => attachmentSurfaceClosed('popupWindowId',id).catch(()=>{}));
