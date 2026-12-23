(() => {
  if (globalThis.rdlmDirectLinks) return;
  globalThis.rdlmDirectLinks = true;
  const child = window.top !== window.self;
  if (child && !globalThis.rdmMedia) return;
  let captureEnabled = false;
  let eligibilityRevision = 0;
  async function refreshEligibility() {
    const revision = ++eligibilityRevision;
    captureEnabled = false;
    if (!child) document.documentElement?.removeAttribute('data-rdlm-capture');
    try {
      const reply = await chrome.runtime.sendMessage({ action: child ? 'settings:mediaFrame' : 'settings:allowed' });
      if (revision !== eligibilityRevision) return;
      captureEnabled = reply?.ok === true && reply.enabled === true;
    } catch { if (revision !== eligibilityRevision) return; captureEnabled = false; }
    globalThis.rdmMedia?.(captureEnabled);
    if (!child) document.documentElement?.toggleAttribute('data-rdlm-capture', captureEnabled);
  }
  refreshEligibility();
  chrome.storage.onChanged.addListener((changes, area) => {
    if (area === 'local' && ['autoCapture', 'captureExcludedSites', 'captureScope', 'captureSitePatterns', 'capturePermissionRevision'].some(key => key in changes)) {
      globalThis.rdmMedia?.(false);
      refreshEligibility();
    }
  });
  window.addEventListener('focus', refreshEligibility);
  document.addEventListener('DOMContentLoaded', refreshEligibility, { once: true });
  if (child) return;
  function panelUrl(value) {
    try {
      const page = new URL(location.href);
      const session = /^\/(cpsess\d+)\/frontend\/[^/]+\//.exec(page.pathname)?.[1];
      const url = new URL(value, page);
      return session && page.protocol === 'https:' && url.origin === page.origin && !url.username && !url.password &&
        url.pathname === `/${session}/download` && url.searchParams.get('file') ? url : null;
    } catch { return null; }
  }
  function approve(url, name = '') {
    chrome.runtime.sendMessage({ action: 'early:open', url: url.href, name }).then(reply => {
      if (!reply?.ok) window.alert('Persetujuan RDM gagal dibuka. Coba lagi atau matikan penangkap situs ini.');
    }).catch(() => window.alert('RDM tidak tersedia. Muat ulang halaman atau matikan penangkap situs ini.'));
  }
  // MAIN-world messages are untrusted; restrict them to this cPanel session.
  window.addEventListener('message', event => {
    if (!captureEnabled) return;
    if (event.source !== window || event.origin !== location.origin) return;
    if (event.data?.type === 'rdlm:drive-download' && location.origin === 'https://drive.google.com') {
      try {
        const url = new URL(event.data.url);
        if (url.protocol === 'https:' && !url.username && !url.password && !url.port && url.searchParams.get('id') &&
            ((url.hostname === 'drive.usercontent.google.com' && url.pathname === '/download') ||
             (url.hostname === 'drive.google.com' && url.pathname === '/uc' && url.searchParams.get('export') === 'download'))) approve(url);
      } catch {}
      return;
    }
    if (event.data?.type === 'rdlm:frame-download') {
      try {
        const url = new URL(event.data.url);
        if (['http:', 'https:'].includes(url.protocol) && !url.username && !url.password)
          approve(url, String(event.data.name || '').slice(0, 240));
      } catch {}
      return;
    }
    if (event.data?.type !== 'rdlm:cpanel-download') return;
    const url = panelUrl(event.data.url);
    if (url) approve(url);
  });
  // POST forms and ordinary navigation remain owned by the page.
  document.addEventListener('click', event => {
    if (!captureEnabled) return;
    if (event.defaultPrevented || event.button !== 0 || event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;
    const anchor = event.composedPath().find(node => node instanceof HTMLAnchorElement);
    if (!anchor || anchor.target && !['_self', '_blank'].includes(anchor.target)) return;
    // Generated download links need a live user gesture, not merely a file-like URL.
    if (!event.isTrusted && (!anchor.hasAttribute('download') || !navigator.userActivation?.isActive)) return;
    const url = new URL(anchor.href);
    const file = /\.(?:zip|rar|7z|tar|gz|bz2|xz|exe|msi|dmg|iso|apk|deb|rpm|mp3|mp4|mkv|pdf|epub|docx?|xlsx?|pptx?|csv|m3u8)$/i.test(url.pathname);
    const drive = url.protocol === 'https:' && !url.port && url.searchParams.get('id') &&
      ((url.hostname === 'drive.usercontent.google.com' && url.pathname === '/download') ||
       (url.hostname === 'drive.google.com' && url.pathname === '/uc' && url.searchParams.get('export') === 'download'));
    if (!anchor.hasAttribute('download') && !panelUrl(url) && !file && !drive) return;
    if (!['http:', 'https:'].includes(url.protocol) || url.username || url.password) return;
    event.preventDefault();
    event.stopImmediatePropagation();
    approve(url, anchor.download);
  }, true);
})();
