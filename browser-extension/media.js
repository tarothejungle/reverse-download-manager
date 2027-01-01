(() => {
  if (globalThis.rdmMedia || chrome.extension.inIncognitoContext || /(^|\.)youtube(?:-nocookie)?\.com$/i.test(location.hostname)) return;

  let english = false;
  const tr = (id, en) => english ? en : id;
  const child = globalThis.top !== globalThis.self;
  const frames = new Map(), resources = new Map(), protectedMedia = new WeakSet();
  let page = location.href;
  const players = new Map();
  function mediaUrl(src) {
    if (!src || src.length > 8192 || !URL.canParse(src)) return;
    const url = new URL(src);
    if (!['https:', 'http:'].includes(url.protocol) || url.username || url.password ||
        /\.(?:mpd|m4s|ts|cmfv|cmfa)$/i.test(url.pathname) || /\/(?:ads?|preroll|vast|segments?|chunks?)(?:[\/_.-]|\d)/i.test(url.pathname) ||
        /(^|\.)(doubleclick\.net|googlesyndication\.com|googlevideo\.com)$/i.test(url.hostname)) return;
    url.hash = '';
    return url;
  }
  function checkPage() {
    if (page !== location.href) { page = location.href; frames.clear(); resources.clear(); }
  }
  const timing = typeof PerformanceObserver === 'function' ? new PerformanceObserver(list => {
    if (!enabled) return;
    checkPage();
    for (const entry of list.getEntries()) {
      if (!['fetch','xmlhttprequest','audio','video'].includes(entry.initiatorType)) continue;
      const url = mediaUrl(entry.name);
      if (!url || entry.responseStatus >= 400 || /\/(?:init|seg|frag|part|chunk)[-_.\d]/i.test(url.pathname)) continue;
      const candidate = /\.(m3u8|mp4|webm|mp3|m4a|ogg|wav|mkv)$/i.test(url.pathname);
      if (!candidate && !['audio','video'].includes(entry.initiatorType)) continue;
      const bytes = entry.responseStatus === 200 && entry.encodedBodySize > 0 ? entry.encodedBodySize : 0;
      if (resources.size >= 32) resources.delete(resources.keys().next().value);
      resources.set(url.href, {url,candidate,bytes});
      schedule();
    }
  }) : null;
  function sources() {
    const items = new Map();
    let blob = false, encrypted = false;
    for (const media of document.querySelectorAll('video,audio')) {
      if (media.mediaKeys || protectedMedia.has(media)) { encrypted = true; continue; }
      if (media.srcObject || media.error) continue;
      const src = media.currentSrc || media.src || media.querySelector('source[src]')?.src;
      if (src?.startsWith('blob:')) blob = true;
      const url = mediaUrl(src);
      if (!url) continue;
      if (items.has(url.href)) continue;
      const name = url.pathname.split('/').pop();
      const kind = /\.m3u8$/i.test(name) ? 'HLS' : media.localName === 'audio' ? 'Audio' : 'Video';
      const bytes = resources.get(url.href)?.bytes;
      const size = bytes && kind !== 'HLS' && `${(bytes / 1048576).toFixed(2)} MiB`;
      const active = media.paused === false && !media.ended;
      items.set(url.href, [active && 'Diputar', kind, media.videoHeight && `${media.videoHeight}p`, size, media.title || name || url.hostname].filter(Boolean).join(' · '));
    }
    if (blob && !encrypted) {
      const hls = [...resources.values()].some(r => /\.m3u8$/i.test(r.url.pathname));
      for (const {url,candidate} of resources.values()) {
        if (!candidate) continue;
        const playlist = /\.m3u8$/i.test(url.pathname);
        if ((hls && !playlist) || items.has(url.href)) continue;
        items.set(url.href, `${playlist ? 'HLS' : 'Media'} · ${url.pathname.split('/').pop()}`);
      }
    }
    players.clear();
    for (const {group,player} of frames.values()) for (const [url,label] of group) {
      if (!items.has(url) || label.startsWith('Diputar · ')) {
        items.set(url,label);
        players.set(url,player);
      }
    }
    return items;
  }

  const host = document.createElement('div');
  const root = host.attachShadow({mode:'closed'});
  const style = document.createElement('style');
  style.textContent = `
    :host { all:initial; position:fixed; top:12px; right:12px; z-index:2147483646;
      max-width:calc(100vw - 24px); font:14px/1.4 'Segoe UI',system-ui,sans-serif; color-scheme:light dark; color:light-dark(#231a13,#f3ece6) }
    header,section { background:light-dark(#fff,#1e1a17); border:1px solid light-dark(#e5ddd6,#362e28); box-shadow:0 4px 14px #0003 }
    header { display:flex; width:fit-content; margin-left:auto; border-radius:10px; overflow:hidden }
    button { background:transparent; border:0; font:inherit; color:inherit; padding:8px 12px; cursor:pointer }
    button:hover { background:light-dark(#efe9e4,#2e2722) }
    button:focus-visible { outline:2px solid light-dark(#d05806,#fcb07e); outline-offset:-2px; border-radius:8px }
    header button:first-child { background:#fcb07e; color:#2f1c07; font-weight:600 }
    header button:first-child:hover { background:#ffc59e }
    header button:first-child:focus-visible { outline-color:#2f1c07 }
    section { margin-top:6px; border-radius:10px; max-width:320px; max-height:50vh; overflow:auto; overscroll-behavior:contain }
    section button { display:block; width:100%; text-align:left; overflow-wrap:anywhere }
  `;
  const bar = document.createElement('header');
  const panel = document.createElement('section');
  panel.hidden = true;
  root.append(style, bar, panel);
  function button(parent, text, action) {
    const b = document.createElement('button');
    b.textContent = text;
    b.onclick = e => { if (e.isTrusted && enabled && host.isConnected) action(b); };
    parent.append(b);
    return b;
  }
  function expand(open) {
    panel.hidden = !open;
    toggle.setAttribute('aria-expanded', String(open));
  }
  let links = [], linkTimer;
  const linkLabel = () => tr(`${links.length} file di halaman`, `Files on this page: ${links.length}`);
  const chooseLabel = () => tr(`Pilih dari ${linkLabel()}…`, `Choose files (${links.length})…`);
  async function chooseLinks(b) {
    b.disabled = true;
    try {
      const reply = await chrome.runtime.sendMessage({action:'links:open',items:globalThis.rdmPageLinks()});
      if (!reply?.ok) throw Error();
      b.textContent = b === toggle ? `↓ ${linkLabel()}` : chooseLabel();
      if (b !== toggle) expand(false);
    } catch { b.textContent = `${tr('Coba lagi', 'Retry')} · ${linkLabel()}`; }
    finally { b.disabled = false; }
  }
  const toggle = button(bar, '', b => previous.size ? expand(panel.hidden) : chooseLinks(b));
  expand(false);
  let enabled = false, dismissed = false, timer, previous = new Map();
  function report(items) {
    chrome.runtime.sendMessage({action:'settings:mediaFrame',items:[...items].slice(0,32)}).catch(() => {});
  }
  if (child) {
    globalThis.addEventListener('pagehide', () => { if (enabled) report([]); });
    globalThis.addEventListener('pageshow', () => { if (enabled) report(sources()); });
  } else {
    chrome.runtime.onMessage.addListener((message,sender) => {
      if (sender.id !== chrome.runtime.id || sender.tab || message.action !== 'media:frame' ||
          message.page !== location.href || dismissed || !Array.isArray(message.items)) return;
      checkPage();
      const group = new Map();
      for (const pair of message.items) {
        if (!Array.isArray(pair) || typeof pair[0] !== 'string' || typeof pair[1] !== 'string') continue;
        const url = mediaUrl(pair[0]);
        if (url) group.set(url.href, `${pair[1].slice(0,160)} · ${url.hostname}`);
      }
      if (!group.size) frames.delete(message.frame);
      else if (frames.size < 32 || frames.has(message.frame)) frames.set(message.frame,{group,player:message.player});
      schedule();
    });
  }
  const close = button(bar, '×', () => { dismissed = true; globalThis.rdmMedia(false); });
  close.setAttribute('aria-label', 'Sembunyikan RDM sampai halaman dimuat ulang');
  if (!child) chrome.storage?.local.get('language').then(({language}) => {
    if (language !== 'en') return;
    english = true;
    close.setAttribute('aria-label', 'Hide RDM until the page reloads');
    refresh(true);
  }).catch(() => {});
  root.addEventListener('keydown', e => {
    if (e.key === 'Escape') { expand(false); toggle.focus(); e.stopPropagation(); }
  });
  function refresh(force = false) {
    if (!enabled) return;
    checkPage();
    const items = sources();
    if (child) {
      if (items.size !== previous.size || [...items].some(([url,label]) => previous.get(url) !== label)) report(items);
      previous = items;
      return;
    }
    const linksBefore = links.length;
    links = globalThis.rdmPageLinks?.() || [];
    if (!items.size && !links.length) { host.remove(); expand(false); previous.clear(); panel.replaceChildren(); return; }
    if (!host.isConnected) document.documentElement.append(host);
    if (!force && links.length === linksBefore && items.size === previous.size && [...items].every(([url,label]) => previous.get(url) === label)) return;
    previous = items;
    toggle.textContent = items.size ? `↓ ${tr('Unduh dengan RDM', 'Download with RDM')} (${items.size})` : `↓ ${linkLabel()}`;
    panel.replaceChildren();
    if (!items.size) expand(false);
    // Without media the button opens a window, so it has no panel to expand.
    toggle.ariaExpanded = items.size ? String(!panel.hidden) : null;
    const ranked = [...items].sort(([,a],[,b]) => Number(b.startsWith('Diputar · ')) - Number(a.startsWith('Diputar · ')));
    for (const [url,label] of ranked) {
      const title = english ? label.replace(/^Diputar · /, 'Playing · ') : label;
      button(panel, title, async b => {
        if (!sources().has(url)) return refresh();
        b.disabled = true;
        try {
          const reply = await chrome.runtime.sendMessage({action:'early:open',url,media:true,player:players.get(url)});
          if (!reply?.ok) throw Error();
          expand(false);
        } catch { b.textContent = `${tr('Coba lagi', 'Retry')} · ${title}`; }
        finally { b.disabled = false; }
      });
    }
    if (items.size && links.length) button(panel, chooseLabel(), chooseLinks);
  }
  function schedule(event) {
    if (event?.type === 'encrypted') protectedMedia.add(event.target);
    if (!timer) timer = setTimeout(() => { timer = null; refresh(); }, 150);
  }
  const selector = 'video,audio,source';
  const observer = new MutationObserver(records => {
    // Links change far more often than players, so recount them at most once a second.
    if (!child && !linkTimer && records.some(r => r.type === 'childList')) linkTimer = setTimeout(() => { linkTimer = null; schedule(); }, 1000);
    for (const r of records) {
      if (r.target.matches?.(selector)) return schedule();
      if (r.type === 'childList' && [...r.addedNodes,...r.removedNodes].some(n => n.matches?.(selector) || n.querySelector?.(selector))) return schedule();
    }
  });
  globalThis.rdmMedia = allowed => {
    if (enabled === (allowed && !dismissed)) return;
    enabled = allowed && !dismissed;
    for (const event of ['loadedmetadata','loadstart','playing','pause','emptied','encrypted','error']) {
      if (enabled) document.addEventListener(event, schedule, true);
      else document.removeEventListener(event, schedule, true);
    }
    if (enabled) {
      timing?.observe({type:'resource',buffered:true});
      observer.observe(document, {subtree:true,childList:true,attributeFilter:['src']});
      schedule();
    } else {
      timing?.disconnect();
      resources.clear();
      frames.clear();
      observer.disconnect();
      host.remove();
      panel.replaceChildren();
      previous.clear();
      clearTimeout(linkTimer);
      linkTimer = null;
      links = [];
      expand(false);
    }
  };
})();
