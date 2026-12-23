const id = Number(new URLSearchParams(location.search).get('id'));
const earlyParams = new URLSearchParams(location.hash?.slice(1) || location.search);
const early = earlyParams.has('link') || earlyParams.get('attachment') === '1';
const token = earlyParams.get('token');
function captureRequest(action, values = {}) {
  return chrome.runtime.sendMessage({ action: `${early ? 'early' : 'capture'}:${action}`, id, token, ...values });
}
const status = document.querySelector('#status');
const buttons = ['accept', 'chrome', 'cancel'].map(id => document.querySelector(`#${id}`));
const folder = document.querySelector('#folder');
const folderStatus = document.querySelector('#folder-status');
folder.addEventListener('input', () => { folderStatus.textContent = ''; });
let choosingFolder = false;
const conflict = document.querySelector('#conflict');
conflict.addEventListener('change', () => {
  document.querySelector('#replace-warning').hidden = conflict.value !== 'replace';
  document.querySelector('#replace-confirmed').checked = false;
});
let initialized = false;
let busy = false;
let phase = 'approval';
let nameEdited = false;
let refreshVersion = 0;
let refreshing = false;
// Chrome match patterns ignore ports; a pattern with `:2083` matches nothing,
// so the cookies API would return an empty list. Request the host only.
function hostPattern(value) {
  const url = new URL(value);
  return `${url.protocol}//${url.hostname}/*`;
}
document.querySelector('#name').addEventListener('input', () => { nameEdited = true; });
const lead = document.querySelector('.lead');
function syncButtons() {
  for (const button of buttons) {
    button.disabled = busy || choosingFolder || !initialized || (early && phase === 'accepted') || (button.id === 'accept' && phase !== 'approval' && phase !== 'accepted');
  }
  document.querySelector('#accept').textContent = phase === 'accepted' ? (early ? 'Sudah dikirim ke RDM' : 'Batalkan salinan Chrome saja') : 'Unduh lewat RDM';
  const folderDisabled = busy || choosingFolder || !initialized || phase !== 'approval';
  folder.disabled = folderDisabled;
  document.querySelector('#browse-folder').disabled = folderDisabled;
  document.querySelector('#default-folder').disabled = folderDisabled;
}
async function refreshCapture() {
  const version = ++refreshVersion;
  const reply = await captureRequest('get');
  if (version !== refreshVersion) return null;
  if (!reply?.ok) throw new Error(reply?.error || 'Tidak ada respons.');
  phase = reply.phase;
  const filename = document.querySelector('#name');
  // Resetting value also clears the selection, before the first input event can mark an edit.
  if (!nameEdited && document.activeElement !== filename) filename.value = reply.item.filename || '';
  initialized = true;
  lead.textContent = phase === 'approval' ? (early ? 'Chrome belum memulai unduhan. Pilih tempat melanjutkan.' : reply.chromeCancelled ? 'Unduhan Chrome dibatalkan. Tautan masih bisa dikirim ke RDM.' : 'Chrome dijeda sementara. Belum ada file dikirim ke RDM.')
    : phase === 'accepted' ? 'RDM sudah menerima kiriman. Jangan kirim ulang.'
    : 'Status kiriman belum pasti. Periksa RDM sebelum melanjutkan di Chrome.';
  return reply;
}
async function act(action) {
  if (busy || choosingFolder || !initialized || (action === 'accept' && !['approval', 'accepted'].includes(phase))) return;
  busy = true;
  refreshVersion++;
  syncButtons();
  status.textContent = 'Menunggu izin Chrome bila diminta. Periksa dialog izin browser…';
  try {
    if (early && action === 'chrome' && !await chrome.permissions.request({ permissions: ['downloads'] })) throw new Error('Izin unduhan Chrome ditolak.');
    const useSession = action === 'accept' && phase === 'approval' && browserSessionAllowed(document.querySelector('#url').textContent);
    const replaceConfirmed = document.querySelector('#replace-confirmed').checked;
    if (action === 'accept' && phase === 'approval' && conflict.value === 'replace' && !replaceConfirmed) throw new Error('Setujui penghapusan file lama, atau pilih salinan bernomor.');
    if (useSession && !await chrome.permissions.request({ permissions: ['cookies'], origins: [hostPattern(document.querySelector('#url').textContent)] })) throw new Error('Izin cookie ditolak. Tidak ada sesi dikirim.');
    status.textContent = 'Memproses pilihan…';
    const reply = await captureRequest(action, { name: document.querySelector('#name').value, folder: folder.value.trim(), useSession, conflictPolicy: conflict.value, replaceConfirmed });
    if (!reply?.ok) throw new Error(reply?.error || 'Tidak ada respons. Periksa RDM dan Chrome.');
    initialized = false;
    phase = 'closed';
    if (chrome.windows?.getCurrent) {
      const current = await chrome.windows.getCurrent();
      if (current.type === 'popup') await chrome.windows.remove(current.id);
      else window.close();
    } else window.close();
  } catch (error) {
    status.textContent = error.message;
    try { await refreshCapture(); }
    catch {
      initialized = false;
      lead.textContent = 'Persetujuan tidak lagi tersedia. Periksa status unduhan di Chrome.';
    }
  }
  finally { busy = false; syncButtons(); }
}
for (const action of ['accept', 'chrome', 'cancel']) document.querySelector(`#${action}`).addEventListener('click', () => act(action));
buttons.forEach(button => button.disabled = true);
const ready = early ? captureRequest('create', { url: earlyParams.get('link'), name: earlyParams.get('name'), referrer: earlyParams.get('referrer'), media: earlyParams.get('media') === '1', serverName: earlyParams.get('serverName') === '1' }).then(reply => {
  if (!reply?.ok) throw new Error(reply?.error || 'Persetujuan gagal dibuat.');
}) : Promise.resolve();
ready.then(() => refreshCapture()).then(async reply => {
  if (!reply) return;
  const item = reply.item;
   document.querySelector('#name').placeholder = early ? 'Otomatis dari server saat diunduh (termasuk ekstensi)' : 'Menunggu nama dari Chrome; kosongkan untuk nama dari server';
  document.querySelector('#source').textContent = new URL(item.url).hostname;
  if (item.media && item.url.startsWith('https:') && item.referrer.startsWith('https:')) {
    document.querySelector('#source').textContent += ` · Unduh lewat RDM mengirim asal pemutar ${new URL(item.referrer).origin} dan User-Agent browser.`;
  }
  document.querySelector('#url').textContent = item.url;
  document.querySelector('#size').textContent = item.size >= 0 ? `${(item.size / 1048576).toFixed(2)} MiB · ${item.mime || 'File'}` : `Ukuran belum diketahui · ${item.mime || 'File'}`;
  syncButtons();
   if (early || reply.chromeCancelled) document.querySelector('footer').textContent = 'Folder pilihan hanya dipakai RDM. Tutup untuk membatalkan; Chrome tidak otomatis memulai unduhan. Pilih Lanjut di Chrome untuk membuat permintaan baru. Persetujuan berlaku 5 menit.';
  if (reply.phase !== 'approval') status.textContent = 'Kiriman pernah diproses. Periksa RDM sebelum melanjutkan.';
}).catch(error => {
  initialized = false;
  lead.textContent = 'Persetujuan tidak lagi tersedia. Periksa status unduhan di Chrome.';
  status.textContent = error.message;
  syncButtons();
});
setInterval(async () => {
  if (!initialized || busy || refreshing) return;
  refreshing = true;
  const version = refreshVersion + 1;
  try { await refreshCapture(); }
  catch (error) {
    if (version !== refreshVersion) return;
    initialized = false;
    lead.textContent = 'Persetujuan tidak lagi tersedia. Periksa status unduhan di Chrome.';
    status.textContent = error.message;
  }
  finally { refreshing = false; }
  syncButtons();
}, 1000);
document.querySelector('#default-folder').addEventListener('click', () => {
  folder.value = '';
  folderStatus.textContent = 'Folder bawaan RDM dipakai.';
});
document.querySelector('#browse-folder').addEventListener('click', async () => {
  if (busy || choosingFolder || !initialized || phase !== 'approval') return;
  choosingFolder = true;
  syncButtons();
  folderStatus.textContent = 'Pilih folder di dialog Windows…';
  try {
    const reply = await chrome.runtime.sendMessage({ action: 'chooseFolder' });
    if (!reply?.ok) throw Error(reply?.error || 'Dialog folder tidak merespons.');
    if (typeof reply.folder === 'string' && reply.folder) {
      folder.value = reply.folder;
      folderStatus.textContent = 'Folder pilihan dipakai untuk unduhan ini.';
    } else folderStatus.textContent = 'Pilihan dibatalkan. Folder tidak berubah.';
  } catch (error) { folderStatus.textContent = `${error.message} Path folder juga bisa diketik.`; }
  finally { choosingFolder = false; syncButtons(); }
});
chrome.runtime.sendMessage({ action: 'status' }).then(reply => {
  if (reply?.ok && typeof reply.defaultFolder === 'string') {
    folder.placeholder = reply.defaultFolder;
    document.querySelector('#folder-help').textContent = `Bawaan: ${reply.defaultFolder}. Kosongkan untuk memakai bawaan; pilihan hanya untuk unduhan ini.`;
  } else {
    folderStatus.textContent = 'RDM belum terhubung. Buka aplikasi RDM lalu coba lagi. Ukuran file belum diketahui tidak menghalangi unduhan.';
  }
}).catch(() => {
  folderStatus.textContent = 'Koneksi RDM gagal diperiksa. Buka aplikasi RDM lalu coba lagi.';
});
syncButtons();
