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
let form = false;
let refreshVersion = 0;
let refreshing = false;
document.querySelector('#name').addEventListener('input', () => { nameEdited = true; });
const lead = document.querySelector('.lead');
function syncButtons() {
  for (const button of buttons) {
    button.disabled = busy || choosingFolder || !initialized || (early && phase === 'accepted') || (button.id === 'accept' && phase !== 'approval' && phase !== 'accepted');
  }
  document.querySelector('#accept').textContent = phase === 'accepted' ? (early ? tr('Sudah dikirim ke RDM', 'Sent to RDM') : tr('Batalkan salinan Chrome saja', 'Cancel Chrome copy only')) : tr('Unduh lewat RDM', 'Download with RDM');
  const folderDisabled = busy || choosingFolder || !initialized || phase !== 'approval';
  folder.disabled = folderDisabled;
  document.querySelector('#browse-folder').disabled = folderDisabled;
  document.querySelector('#default-folder').disabled = folderDisabled;
}
async function refreshCapture() {
  const version = ++refreshVersion;
  const reply = await captureRequest('get');
  if (version !== refreshVersion) return null;
  if (!reply?.ok) throw new Error(reply?.error || tr('Tidak ada respons.', 'No response.'));
  phase = reply.phase;
  const filename = document.querySelector('#name');
  // Resetting value also clears the selection, before the first input event can mark an edit.
  if (!nameEdited && document.activeElement !== filename) filename.value = reply.item.filename || '';
  initialized = true;
  if (reply.form && !form) {
    form = true;
    document.querySelector('#form-warning').hidden = false;
    const [accept, chromeButton] = buttons;
    accept.className = 'secondary';
    chromeButton.className = '';
    accept.before(chromeButton);
  }
  if (phase === 'accepted') {
    lead.textContent = tr('RDM sudah menerima unduhan. Jangan kirim ulang.', 'RDM accepted the download. Do not send it again.');
  } else if (phase !== 'approval') {
    lead.textContent = tr('Status kiriman belum pasti. Periksa RDM sebelum melanjutkan di Chrome.', 'Delivery status unknown. Check RDM before continuing in Chrome.');
  } else if (form) {
    lead.textContent = reply.saved
      ? tr('Chrome sudah menyimpan file dari formulir ini. Anda bisa menutup jendela ini.', 'Chrome saved the file from this form. You can close this window.')
      : tr('Unduhan dari formulir dijeda di Chrome sampai Anda memilih.', 'Chrome paused this form download until you choose how to continue.');
  } else if (early) {
    lead.textContent = tr('Chrome belum memulai unduhan. Pilih aplikasi untuk mengunduh.', 'Chrome hasn’t started the download. Choose where to continue.');
  } else if (reply.chromeCancelled) {
    lead.textContent = tr('Unduhan Chrome dibatalkan. Tautan masih bisa dikirim ke RDM.', 'Chrome download canceled. You can still send the link to RDM.');
  } else {
    lead.textContent = tr('Unduhan dijeda di Chrome dan belum dikirim ke RDM.', 'Chrome paused the download. Nothing has been sent to RDM yet.');
  }
  return reply;
}
async function act(action) {
  if (busy || choosingFolder || !initialized || (action === 'accept' && !['approval', 'accepted'].includes(phase))) return;
  busy = true;
  refreshVersion++;
  syncButtons();
  status.textContent = tr('Menunggu izin Chrome bila diminta. Periksa dialog izin browser…', 'Check Chrome for a permission prompt…');
  try {
    if (early && action === 'chrome' && !await chrome.permissions.request({ permissions: ['downloads'] })) throw new Error(tr('Izin unduhan Chrome ditolak.', 'Chrome download permission denied.'));
    const useSession = action === 'accept' && phase === 'approval' && browserSessionAllowed(document.querySelector('#url').textContent);
    const replaceConfirmed = document.querySelector('#replace-confirmed').checked;
    if (action === 'accept' && phase === 'approval' && conflict.value === 'replace' && !replaceConfirmed) throw new Error(tr('Setujui penghapusan file lama, atau pilih salinan bernomor.', 'Confirm deletion of the existing file or choose a numbered copy.'));
    if (useSession && !await chrome.permissions.request({ permissions: ['cookies'], origins: [hostPattern(document.querySelector('#url').textContent)] })) throw new Error(tr('Izin cookie ditolak. Tidak ada sesi dikirim.', 'Cookie permission denied. No session was sent.'));
    status.textContent = form && action === 'accept' ? tr('RDM sedang mengirim formulir. Chrome tetap menahan salinannya…', 'RDM is resubmitting the form. Chrome is holding its copy…') : tr('Memproses pilihan…', 'Processing your choice…');
    const reply = await captureRequest(action, { name: document.querySelector('#name').value, folder: folder.value.trim(), useSession, conflictPolicy: conflict.value, replaceConfirmed });
    if (!reply?.ok) throw new Error(reply?.error || tr('Tidak ada respons. Periksa RDM dan Chrome.', 'No response. Check RDM and Chrome.'));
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
      lead.textContent = tr('Persetujuan tidak lagi tersedia. Periksa status unduhan di Chrome.', 'Approval expired or unavailable. Check your downloads in Chrome.');
    }
  }
  finally { busy = false; syncButtons(); }
}
for (const action of ['accept', 'chrome', 'cancel']) document.querySelector(`#${action}`).addEventListener('click', () => act(action));
buttons.forEach(button => button.disabled = true);
const ready = languageReady.then(() => early ? captureRequest('create', { url: earlyParams.get('link'), name: earlyParams.get('name'), referrer: earlyParams.get('referrer'), media: earlyParams.get('media') === '1', serverName: earlyParams.get('serverName') === '1' }).then(reply => {
  if (!reply?.ok) throw new Error(reply?.error || tr('Persetujuan gagal dibuat.', 'Could not create the approval request.'));
}) : undefined);
ready.then(() => refreshCapture()).then(async reply => {
  if (!reply) return;
  const item = reply.item;
   document.querySelector('#name').placeholder = early ? tr('Otomatis dari server saat diunduh (termasuk ekstensi)', 'Use the server name and extension when downloading') : tr('Menunggu nama dari Chrome; kosongkan untuk nama dari server', 'Waiting for Chrome. Leave blank to use the server name');
  document.querySelector('#source').textContent = new URL(item.url).hostname;
  if (item.media && item.url.startsWith('https:') && item.referrer.startsWith('https:')) {
    const origin = new URL(item.referrer).origin;
    document.querySelector('#source').textContent += tr(` · Unduh lewat RDM mengirim asal pemutar ${origin} dan User-Agent browser.`, ` · Download with RDM sends the player origin ${origin} and browser User-Agent.`);
  }
  document.querySelector('#url').textContent = item.url;
  const size = item.size >= 0 ? `${(item.size / 1048576).toFixed(2)} MiB` : tr('Ukuran belum diketahui', 'Size unknown');
  document.querySelector('#size').textContent = `${size} · ${item.mime || 'File'}`;
  syncButtons();
   if (early || reply.chromeCancelled) document.querySelector('footer').textContent = tr('Folder pilihan hanya dipakai RDM. Tutup untuk membatalkan; Chrome tidak otomatis memulai unduhan. Pilih Lanjut di Chrome untuk membuat permintaan baru. Persetujuan berlaku 5 menit.', 'Only RDM uses this folder. Closing cancels the request. Chrome will only start a new request if you select Continue in Chrome. Approval expires in five minutes.');
  if (reply.phase !== 'approval') status.textContent = tr('Kiriman pernah diproses. Periksa RDM sebelum melanjutkan.', 'Already processed. Check RDM before continuing.');
}).catch(error => {
  initialized = false;
  lead.textContent = tr('Persetujuan tidak lagi tersedia. Periksa status unduhan di Chrome.', 'Approval expired or unavailable. Check your downloads in Chrome.');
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
    lead.textContent = tr('Persetujuan tidak lagi tersedia. Periksa status unduhan di Chrome.', 'Approval expired or unavailable. Check your downloads in Chrome.');
    status.textContent = error.message;
  }
  finally { refreshing = false; }
  syncButtons();
}, 1000);
document.querySelector('#default-folder').addEventListener('click', () => {
  folder.value = '';
  folderStatus.textContent = tr('Folder bawaan RDM dipakai.', 'Using the default RDM folder.');
});
document.querySelector('#browse-folder').addEventListener('click', async () => {
  if (busy || choosingFolder || !initialized || phase !== 'approval') return;
  choosingFolder = true;
  syncButtons();
  folderStatus.textContent = tr('Pilih folder di dialog Windows…', 'Choose a folder in the Windows dialog…');
  try {
    const reply = await chrome.runtime.sendMessage({ action: 'chooseFolder' });
    if (!reply?.ok) throw Error(reply?.error || tr('Dialog folder tidak merespons.', 'Folder dialog did not respond.'));
    if (typeof reply.folder === 'string' && reply.folder) {
      folder.value = reply.folder;
      folderStatus.textContent = tr('Folder pilihan dipakai untuk unduhan ini.', 'Using this folder for this download.');
    } else folderStatus.textContent = tr('Pilihan dibatalkan. Folder tidak berubah.', 'Canceled. Folder unchanged.');
  } catch (error) { folderStatus.textContent = `${error.message} ` + tr('Path folder juga bisa diketik.', 'You can also type the folder path.'); }
  finally { choosingFolder = false; syncButtons(); }
});
languageReady.then(() => chrome.runtime.sendMessage({ action: 'status' })).then(reply => {
  if (reply?.ok && typeof reply.defaultFolder === 'string') {
    folder.placeholder = reply.defaultFolder;
    document.querySelector('#folder-help').textContent = tr(`Bawaan: ${reply.defaultFolder}. Kosongkan untuk memakai bawaan; pilihan hanya untuk unduhan ini.`, `Default: ${reply.defaultFolder}. Leave blank to use it. Your choice applies to this download only.`);
  } else {
    folderStatus.textContent = tr('RDM belum terhubung. Buka aplikasi RDM lalu coba lagi. Ukuran file belum diketahui tidak menghalangi unduhan.', 'Open RDM to reconnect. You can download files of unknown size.');
  }
}).catch(() => {
  folderStatus.textContent = tr('Koneksi RDM gagal diperiksa. Buka aplikasi RDM lalu coba lagi.', 'Could not check the connection. Open RDM and try again.');
});
syncButtons();
