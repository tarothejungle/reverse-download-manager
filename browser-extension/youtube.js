(() => {
  const api = globalThis.browser || chrome;
  if (api.extension.inIncognitoContext) return;
  let english = !!globalThis.browser && api.i18n?.getUILanguage().startsWith('en');
  const tr = (id, en) => english ? en : id;
  api.storage?.local?.get('language').then(({language}) => {
    if (language !== 'en') return;
    english = true;
    last = undefined; sync();
  }).catch(() => {});
  const current = () => location.pathname === '/watch' ? new URL(location.href).searchParams.get('v') :
    /^\/shorts\/([\w-]{11})\/?$/.exec(location.pathname)?.[1];
  function primary(formats) {
    const groups = new Map();
    const score = f => (f.direct ? 1000000 : 0) + (f.codec === 'H.264' ? 200000 : 0) + (f.kbps || 0);
    for (const f of formats) {
      const key = f.audio ? `audio:${f.ext}` : f.height ? `${f.height}:${f.fps || 0}:${!!f.hdr}` : `unknown:${f.id}`;
      if (!groups.has(key) || score(f) > score(groups.get(key))) groups.set(key, f);
    }
    return [...groups.values()];
  }
  let last, host;
  function sync() {
    const video = current();
    const shorts = location.pathname.startsWith('/shorts/');
    const player = video && document.querySelector(shorts ? '#shorts-player' : '#movie_player');
    if (video === last && host?.isConnected && host.parentNode === player) return;
    host?.remove();
    last = video;
    if (!player?.querySelector?.('video') || !/^[\w-]{11}$/.test(video)) return;
    host = document.createElement('div');
    // Shorts keeps its own controls in the top corners.
    if (shorts) host.style.top = '72px';
    const root = host.attachShadow({mode: 'closed'});
    const style = document.createElement('style');
    style.textContent = `
      :host { position:absolute; top:12px; right:12px; z-index:65; color-scheme:light dark;
        font:14px/1.4 'Segoe UI',system-ui,sans-serif; color:light-dark(#231a13,#f3ece6); text-align:right; max-width:95% }
      button { font:inherit; color:inherit; background:light-dark(#fff,#1e1a17); border:0; border-radius:8px;
        padding:7px 10px; min-height:36px; cursor:pointer }
      button:hover { background:light-dark(#efe9e4,#2e2722) }
      button:focus-visible { outline:2px solid light-dark(#d05806,#fcb07e); outline-offset:-2px }
      header { display:flex; justify-content:flex-end; gap:3px }
      header button { background:#fcb07e; color:#2f1c07; font-weight:600 }
      header button:hover { background:#ffc59e }
      header button:focus-visible { outline-color:#2f1c07 }
      section { margin-top:5px; padding:8px; border-radius:10px; background:light-dark(#fff,#1e1a17);
        box-shadow:0 3px 15px #0005; text-align:left; max-height:min(310px,45vh); overflow:auto; overscroll-behavior:contain }
      section button { display:block; width:100%; text-align:left }
      strong { display:block; padding:5px 10px }
    `;
    const bar = document.createElement('header');
    const panel = document.createElement('section');
    panel.hidden = true;
    panel.setAttribute('aria-live', 'polite');
    root.append(style, bar, panel);
    player.append(host);
    const active = () => root.host.isConnected && current() === video;
    function button(parent, text, click) {
      const b = document.createElement('button');
      b.type = 'button';
      b.textContent = text;
      b.onclick = e => { if (e.isTrusted && active()) click(); };
      parent.append(b);
      return b;
    }
    let data, busy = false, loaded = 0;
    const toggle = button(bar, tr('↓ Unduh dengan RDM', '↓ Download with RDM'), async () => {
      panel.hidden = !panel.hidden;
      toggle.setAttribute('aria-expanded', String(!panel.hidden));
      if (panel.hidden || busy) return;
      await load(false);
    });
    async function load(full, detail = false) {
      if (busy) return;
      busy = true;
      panel.textContent = tr('Memeriksa format…', 'Checking formats…');
      try {
        if (full || !data || Date.now() - loaded >= 120000) {
          for (let attempt = 0; attempt < 2; attempt++) {
            if (!active()) return;
            const result = await api.runtime.sendMessage({action:'videoChoices', payload:{video,full}}).catch(() => null);
            if (result?.choices?.length) {
              data = result;
              loaded = Date.now();
              break;
            }
            if (attempt || !active()) throw Error(result?.error || 'connection');
            await new Promise(resolve => setTimeout(resolve, 500));
          }
        }
        if (!active()) return;
        if (!data?.choices?.length) throw Error();
        panel.replaceChildren();
        panel.scrollTop = 0;
        const list = detail ? data.choices : primary(data.choices);
        if (detail) button(panel, tr('Kembali ke pilihan utama', 'Back to main choices'), () => load(false));
        for (const audio of [false, true]) {
          const choices = list.filter(f => f.audio === audio);
          if (!choices.length) continue;
          const heading = document.createElement('strong');
          heading.textContent = audio ? tr('Audio saja', 'Audio only') : 'Video + audio';
          panel.append(heading);
          for (const {id, ext, height, kbps, fps, hdr, codec} of choices) {
            const quality = audio ? (id === ':mp3' ? tr('Kualitas tinggi', 'High quality') : kbps && `${kbps} kbps`) : height && `${height}p`;
            const label = [quality, !audio && fps && `${fps} fps`, hdr && 'HDR', ext.toUpperCase(), detail && codec, detail && id !== ':mp3' && `ID ${id}`];
            button(panel, label.filter(Boolean).join(' · '), async () => {
              if (busy) return;
              busy = true;
              panel.textContent = tr('Mengirim ke RDM…', 'Sending to RDM…');
              try {
                const result = await api.runtime.sendMessage({action:'queueVideo', payload:{video,id,ext,title:data.title}});
                if (!result?.queued) throw Error();
                panel.textContent = tr('Masuk antrean RDM.', 'Added to the RDM queue.');
              } catch { panel.textContent = tr('Periksa antrean RDM sebelum mencoba lagi.', 'Check the RDM queue before retrying.'); }
              finally { busy = false; }
            });
          }
        }
        if (!detail) button(panel, tr('Tampilkan semua format', 'Show all formats'), () => load(false, true));
        if (detail && data.more) button(panel, tr('Periksa format lain', 'Check other formats'), () => load(true, true));
      } catch (error) {
        if (!active()) return;
        panel.textContent = error.message === 'navigation' ? tr('Halaman video belum sinkron.', 'Waiting for the video page to update.') :
          error.message === 'native' ? tr('RDM gagal memeriksa format video.', 'RDM could not check video formats.') : tr('Ekstensi tidak menerima balasan.', 'No response received.');
        button(panel, tr('Coba lagi', 'Retry'), () => load(full, detail)).focus();
        if (full && data) button(panel, tr('Kembali ke pilihan utama', 'Back to main choices'), () => load(false));
      }
      finally { busy = false; }
    }
    toggle.setAttribute('aria-expanded', 'false');
    button(bar, '×', () => { root.host.hidden = true; }).setAttribute('aria-label', tr('Sembunyikan RDM', 'Hide RDM'));
    for (const type of ['click','pointerdown','mousedown','dblclick','keydown','keyup','wheel']) {
      root.addEventListener(type, e => {
        e.stopPropagation();
        if (type === 'keydown' && e.key === 'Escape') {
          panel.hidden = true;
          toggle.setAttribute('aria-expanded', 'false');
          toggle.focus();
        }
      });
    }
  }
  document.addEventListener('yt-navigate-finish', sync);
  window.addEventListener('popstate', sync);
  document.addEventListener('loadedmetadata', sync, true);
  sync();
})();
