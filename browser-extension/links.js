const token = location.hash.slice(1);
const $ = id => document.querySelector(`#${id}`);
const [lead, search, kind, all, list, empty, folder, browse, folderStatus, download, status] =
  ['lead', 'search', 'kind', 'all', 'list', 'empty', 'folder', 'browse-folder', 'folder-status', 'download', 'status'].map($);
const KINDS = [
  ['Arsip', /\.(?:zip|rar|7z|tar|t?gz|bz2|xz)$/i],
  ['Dokumen', /\.(?:pdf|epub|docx?|xlsx?|pptx?|csv|od[tsp]|txt|srt)$/i],
  ['Video', /\.(?:mp4|mkv|webm|avi|mov|m4v|m3u8)$/i],
  ['Audio', /\.(?:mp3|m4a|flac|wav|ogg|aac|opus)$/i],
  ['Gambar', /\.(?:jpe?g|png|gif|webp)$/i],
  ['Program', /\.(?:exe|msi|dmg|iso|apk|deb|rpm)$/i],
];
let rows = [], busy = false;

function describe(item) {
  const url = new URL(item.url);
  let name = item.name;
  if (!name && url.protocol === 'magnet:') name = url.searchParams.get('dn') || 'Magnet tanpa nama';
  if (!name) {
    name = url.searchParams.get('file')?.split('/').pop() || url.pathname.split('/').pop();
    try { name = decodeURIComponent(name); } catch {}
  }
  const type = item.torrent ? 'Torrent' : KINDS.find(([, match]) => match.test(name) || match.test(url.pathname))?.[0] || 'Lainnya';
  return { name: name || url.hostname, type, host: url.hostname };
}
function mark(row, text, failed = false) {
  row.note.textContent = text;
  row.note.classList.toggle('failed', failed);
}
function shown() { return rows.filter(row => !row.node.hidden); }
function sync() {
  const chosen = rows.filter(row => row.box?.checked);
  const open = shown().filter(row => row.box && !row.done);
  download.textContent = chosen.length ? `Unduh ${chosen.length} file` : 'Unduh file';
  download.disabled = busy || !chosen.length;
  all.disabled = busy || !open.length;
  all.checked = open.length > 0 && open.every(row => row.box.checked);
  all.indeterminate = !all.checked && open.some(row => row.box.checked);
  for (const control of [folder, browse]) control.disabled = busy;
  for (const row of rows) (row.box || row.button).disabled = busy || row.done;
}
function filter() {
  const text = search.value.trim().toLowerCase();
  for (const row of rows) row.node.hidden = !!(kind.value && row.type !== kind.value) || !`${row.name} ${row.host}`.toLowerCase().includes(text);
  empty.hidden = shown().length > 0;
  sync();
}
async function request(message) {
  const reply = await chrome.runtime.sendMessage(message);
  if (!reply?.ok) throw Error(reply?.error || 'RDM tidak merespons.');
  return reply;
}
function build(item, index) {
  const row = { index, url: item.url, ...describe(item), done: !!item.state, node: document.createElement('li'), note: document.createElement('em') };
  const line = document.createElement(item.torrent ? 'div' : 'label');
  const text = document.createElement('span'), title = document.createElement('b'), detail = document.createElement('small');
  line.className = 'row';
  title.textContent = row.name;
  detail.textContent = [row.type, row.host].filter(Boolean).join(' · ');
  text.append(title, detail);
  if (item.torrent) {
    row.button = document.createElement('button');
    row.button.type = 'button';
    row.button.className = 'secondary';
    row.button.textContent = 'Tinjau di RDM';
    row.button.setAttribute('aria-label', `Tinjau ${row.name} di RDM`);
    row.button.addEventListener('click', () => review(row));
    line.append(text, row.note, row.button);
  } else {
    row.box = document.createElement('input');
    row.box.type = 'checkbox';
    row.box.addEventListener('change', sync);
    line.append(row.box, text, row.note);
  }
  if (item.state) mark(row, item.state === 'sent' ? 'Terkirim' : 'Periksa RDM', item.state !== 'sent');
  row.node.append(line);
  return row;
}
async function review(row) {
  if (busy) return;
  busy = true;
  sync();
  status.textContent = 'Membuka tinjauan torrent…';
  try {
    await request({ action: 'links:add', token, index: row.index });
    row.done = true;
    mark(row, 'Terkirim');
    status.textContent = 'Lanjutkan tinjauan torrent di aplikasi RDM.';
  } catch (error) { status.textContent = error.message; }
  finally { busy = false; sync(); }
}
download.addEventListener('click', async () => {
  const chosen = rows.filter(row => row.box?.checked);
  if (busy || !chosen.length) return;
  busy = true;
  sync();
  let sent = 0;
  try {
    const origins = [...new Set(chosen.filter(row => browserSessionAllowed(row.url)).map(row => hostPattern(row.url)))];
    status.textContent = 'Menunggu izin Chrome bila diminta…';
    if (origins.length && !await chrome.permissions.request({ permissions: ['cookies'], origins })) throw Error('Izin cookie ditolak. Tidak ada file dikirim.');
    // Check first, so a closed app leaves every link untouched and retryable.
    status.textContent = 'Menghubungi RDM…';
    for (let attempt = 0; ; attempt++) {
      // A cold start of the app can outlast one status check.
      try { await request({ action: 'status', wake: true }); break; }
      catch (error) { if (attempt === 2) throw error; }
    }
    for (const row of chosen) {
      status.textContent = `Mengirim ${sent + 1} dari ${chosen.length}…`;
      try { await request({ action: 'links:add', token, index: row.index, folder: folder.value.trim(), useSession: browserSessionAllowed(row.url) }); }
      catch (error) {
        const state = (await request({ action: 'links:get', token })).items[row.index].state;
        row.done = !!state;
        if (state) row.box.checked = false;
        mark(row, state ? 'Periksa RDM' : 'Belum terkirim', true);
        throw error;
      }
      sent++;
      row.done = true;
      row.box.checked = false;
      mark(row, 'Terkirim');
    }
    status.textContent = `${sent} file masuk ke RDM.`;
  } catch (error) {
    status.textContent = sent ? `${sent} file terkirim, lalu berhenti: ${error.message}` : error.message;
  } finally { busy = false; sync(); }
});
all.addEventListener('change', () => {
  for (const row of shown()) if (row.box && !row.done) row.box.checked = all.checked;
  sync();
});
search.addEventListener('input', filter);
kind.addEventListener('change', filter);
$('close').addEventListener('click', () => window.close());
browse.addEventListener('click', async () => {
  if (busy) return;
  busy = true;
  sync();
  folderStatus.textContent = 'Pilih folder di dialog Windows…';
  try {
    const reply = await request({ action: 'chooseFolder' });
    if (reply.folder) folder.value = reply.folder;
    folderStatus.textContent = reply.folder ? 'Folder ini dipakai untuk semua file yang dipilih.' : 'Pilihan dibatalkan. Folder tidak berubah.';
  } catch (error) { folderStatus.textContent = `${error.message} Path folder juga bisa diketik.`; }
  finally { busy = false; sync(); }
});
request({ action: 'links:get', token }).then(reply => {
  rows = reply.items.map(build);
  list.append(...rows.map(row => row.node));
  lead.textContent = `${rows.length} tautan dari ${reply.source}. Belum ada yang diunduh.`;
  for (const type of new Set(rows.map(row => row.type))) {
    const option = document.createElement('option');
    option.value = type;
    option.textContent = `${type} (${rows.filter(row => row.type === type).length})`;
    kind.append(option);
  }
  search.disabled = kind.disabled = false;
  filter();
}).catch(error => { lead.textContent = error.message; });
request({ action: 'status' }).then(reply => { folder.placeholder = reply.defaultFolder; })
  .catch(() => { folderStatus.textContent = 'RDM belum terhubung. Aplikasinya dibuka otomatis saat mulai mengunduh.'; });
