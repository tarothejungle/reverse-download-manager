const token = location.hash.slice(1);
const $ = id => document.querySelector(`#${id}`);
const [lead, search, kind, all, list, empty, folder, browse, folderStatus, download, status] =
  ['lead', 'search', 'kind', 'all', 'list', 'empty', 'folder', 'browse-folder', 'folder-status', 'download', 'status'].map($);
const kinds = () => [
  [tr('Arsip', 'Archives'), /\.(?:zip|rar|7z|tar|t?gz|bz2|xz)$/i],
  [tr('Dokumen', 'Documents'), /\.(?:pdf|epub|docx?|xlsx?|pptx?|csv|od[tsp]|txt|srt)$/i],
  ['Video', /\.(?:mp4|mkv|webm|avi|mov|m4v|m3u8)$/i],
  ['Audio', /\.(?:mp3|m4a|flac|wav|ogg|aac|opus)$/i],
  [tr('Gambar', 'Images'), /\.(?:jpe?g|png|gif|webp)$/i],
  [tr('Program', 'Programs'), /\.(?:exe|msi|dmg|iso|apk|deb|rpm)$/i],
];
let rows = [], busy = false;

function describe(item) {
  const url = new URL(item.url);
  let name = item.name;
  if (!name && url.protocol === 'magnet:') name = url.searchParams.get('dn') || tr('Magnet tanpa nama', 'Unnamed magnet');
  if (!name) {
    name = url.searchParams.get('file')?.split('/').pop() || url.pathname.split('/').pop();
    try { name = decodeURIComponent(name); } catch {}
  }
  const type = item.torrent ? 'Torrent' : kinds().find(([, match]) => match.test(name) || match.test(url.pathname))?.[0] || tr('Lainnya', 'Other');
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
  download.textContent = chosen.length ? tr(`Unduh ${chosen.length} file`, `Download (${chosen.length})`) : tr('Unduh file', 'Download files');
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
  if (!reply?.ok) throw Error(reply?.error || tr('RDM tidak merespons.', 'RDM did not respond.'));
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
    row.button.textContent = tr('Tinjau di RDM', 'Review in RDM');
    row.button.setAttribute('aria-label', tr(`Tinjau ${row.name} di RDM`, `Review ${row.name} in RDM`));
    row.button.addEventListener('click', () => review(row));
    line.append(text, row.note, row.button);
  } else {
    row.box = document.createElement('input');
    row.box.type = 'checkbox';
    row.box.addEventListener('change', sync);
    line.append(row.box, text, row.note);
  }
  if (item.state) mark(row, item.state === 'sent' ? tr('Terkirim', 'Sent') : tr('Periksa RDM', 'Check RDM'), item.state !== 'sent');
  row.node.append(line);
  return row;
}
async function review(row) {
  if (busy) return;
  busy = true;
  sync();
  status.textContent = tr('Membuka tinjauan torrent…', 'Opening torrent review…');
  try {
    await request({ action: 'links:add', token, index: row.index });
    row.done = true;
    mark(row, tr('Terkirim', 'Sent'));
    status.textContent = tr('Lanjutkan tinjauan torrent di aplikasi RDM.', 'Continue reviewing the torrent in RDM.');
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
    status.textContent = tr('Menunggu izin Chrome bila diminta…', 'Check Chrome for a permission prompt…');
    if (origins.length && !await chrome.permissions.request({ permissions: ['cookies'], origins })) throw Error(tr('Izin cookie ditolak. Tidak ada file dikirim.', 'Cookie permission denied. No files were sent.'));
    // Check first, so a closed app leaves every link untouched and retryable.
    status.textContent = tr('Menghubungi RDM…', 'Connecting to RDM…');
    for (let attempt = 0; ; attempt++) {
      // A cold start of the app can outlast one status check.
      try { await request({ action: 'status', wake: true }); break; }
      catch (error) { if (attempt === 2) throw error; }
    }
    for (const row of chosen) {
      status.textContent = tr(`Mengirim ${sent + 1} dari ${chosen.length}…`, `Sending ${sent + 1} of ${chosen.length}…`);
      try { await request({ action: 'links:add', token, index: row.index, folder: folder.value.trim(), useSession: browserSessionAllowed(row.url) }); }
      catch (error) {
        const state = (await request({ action: 'links:get', token })).items[row.index].state;
        row.done = !!state;
        if (state) row.box.checked = false;
        mark(row, state ? tr('Periksa RDM', 'Check RDM') : tr('Belum terkirim', 'Unsent'), true);
        throw error;
      }
      sent++;
      row.done = true;
      row.box.checked = false;
      mark(row, tr('Terkirim', 'Sent'));
    }
    status.textContent = tr(`${sent} file masuk ke RDM.`, `Sent to RDM: ${sent}.`);
  } catch (error) {
    status.textContent = sent ? tr(`${sent} file terkirim, lalu berhenti: ${error.message}`, `Stopped after sending ${sent}: ${error.message}`) : error.message;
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
  folderStatus.textContent = tr('Pilih folder di dialog Windows…', 'Choose a folder in the Windows dialog…');
  try {
    const reply = await request({ action: 'chooseFolder' });
    if (reply.folder) folder.value = reply.folder;
    folderStatus.textContent = reply.folder ? tr('Folder ini dipakai untuk semua file yang dipilih.', 'Using this folder for all selected files.') : tr('Pilihan dibatalkan. Folder tidak berubah.', 'Canceled. Folder unchanged.');
  } catch (error) { folderStatus.textContent = `${error.message} ` + tr('Path folder juga bisa diketik.', 'You can also type the folder path.'); }
  finally { busy = false; sync(); }
});
languageReady.then(() => request({ action: 'links:get', token })).then(reply => {
  rows = reply.items.map(build);
  list.append(...rows.map(row => row.node));
  lead.textContent = tr(`${rows.length} tautan dari ${reply.source}. Belum ada yang diunduh.`, `Links from ${reply.source}: ${rows.length}. No downloads started yet.`);
  for (const type of new Set(rows.map(row => row.type))) {
    const option = document.createElement('option');
    option.value = type;
    option.textContent = `${type} (${rows.filter(row => row.type === type).length})`;
    kind.append(option);
  }
  search.disabled = kind.disabled = false;
  filter();
}).catch(error => { lead.textContent = error.message; });
languageReady.then(() => request({ action: 'status' })).then(reply => { folder.placeholder = reply.defaultFolder; })
  .catch(() => { folderStatus.textContent = tr('RDM belum terhubung. Aplikasinya dibuka otomatis saat mulai mengunduh.', 'RDM will open automatically when you start downloading.'); });
