(() => {
  const api = globalThis.browser || chrome;
  if (api.extension.inIncognitoContext) return;
  const current = () => location.pathname === '/watch' && new URL(location.href).searchParams.get('v');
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
    const player = video && document.querySelector('#movie_player');
    if (video === last && host?.isConnected && host.parentNode === player) return;
    host?.remove();
    last = video;
    if (!player?.querySelector?.('video') || !/^[\w-]{11}$/.test(video)) return;
    host = document.createElement('div');
    const root = host.attachShadow({mode: 'closed'});
    const style = document.createElement('style');
    style.textContent = `
      :host { position:absolute; top:12px; right:12px; z-index:65; color-scheme:light dark;
        font:14px/1.4 system-ui; color:CanvasText; text-align:right; max-width:95% }
      button { font:inherit; color:inherit; background:Canvas; border:0; border-radius:7px;
        padding:7px 10px; min-height:36px; cursor:pointer }
      button:hover,button:focus-visible { outline:2px solid #c56827; outline-offset:-2px }
      header { display:flex; justify-content:flex-end; gap:3px }
      header button { background:#fcb07e; color:#301b08; font-weight:600 }
      section { margin-top:5px; padding:8px; border-radius:10px; background:Canvas;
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
    const toggle = button(bar, '↓ Unduh dengan RDM', async () => {
      panel.hidden = !panel.hidden;
      toggle.setAttribute('aria-expanded', String(!panel.hidden));
      if (panel.hidden || busy) return;
      await load(false);
    });
    async function load(full, detail = false) {
      if (busy) return;
      busy = true;
      panel.textContent = 'Memeriksa format…';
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
        if (detail) button(panel, 'Kembali ke pilihan utama', () => load(false));
        for (const audio of [false, true]) {
          const choices = list.filter(f => f.audio === audio);
          if (!choices.length) continue;
          const heading = document.createElement('strong');
          heading.textContent = audio ? 'Audio saja' : 'Video + audio';
          panel.append(heading);
          for (const {id, ext, height, kbps, fps, hdr, codec} of choices) {
            const quality = audio ? (id === ':mp3' ? 'Kualitas tinggi' : kbps && `${kbps} kbps`) : height && `${height}p`;
            const label = [quality, !audio && fps && `${fps} fps`, hdr && 'HDR', ext.toUpperCase(), detail && codec, detail && id !== ':mp3' && `ID ${id}`];
            button(panel, label.filter(Boolean).join(' · '), async () => {
              if (busy) return;
              busy = true;
              panel.textContent = 'Mengirim ke RDM…';
              try {
                const result = await api.runtime.sendMessage({action:'queueVideo', payload:{video,id,ext,title:data.title}});
                if (!result?.queued) throw Error();
                panel.textContent = 'Masuk antrean RDM.';
              } catch { panel.textContent = 'Periksa antrean RDM sebelum mencoba lagi.'; }
              finally { busy = false; }
            });
          }
        }
        if (!detail) button(panel, 'Tampilkan semua format', () => load(false, true));
        if (detail && data.more) button(panel, 'Periksa format lain', () => load(true, true));
      } catch (error) {
        if (!active()) return;
        panel.textContent = error.message === 'navigation' ? 'Halaman video belum sinkron.' :
          error.message === 'native' ? 'RDM gagal memeriksa format video.' : 'Ekstensi tidak menerima balasan.';
        button(panel, 'Coba lagi', () => load(full, detail)).focus();
        if (full && data) button(panel, 'Kembali ke pilihan utama', () => load(false));
      }
      finally { busy = false; }
    }
    toggle.setAttribute('aria-expanded', 'false');
    button(bar, '×', () => { root.host.hidden = true; }).setAttribute('aria-label', 'Sembunyikan RDM');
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
