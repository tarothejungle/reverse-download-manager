const status = document.querySelector('#status');
const toggle = document.querySelector('#site-capture');
const siteStatus = document.querySelector('#site-status');
let activeUrl;
let statusTimer;
const globalToggle = document.querySelector('#global-capture');
const globalStatus = document.querySelector('#global-status');
const grantCapture = document.querySelector('#grant-capture');
const allSites = ['http://*/*', 'https://*/*'];
function notify(text) {
  status.textContent = text;
  clearTimeout(statusTimer);
  statusTimer = setTimeout(() => { status.textContent = ''; }, 5000);
}
async function loadSite() {
  toggle.disabled = true;
  try {
    const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
    if (!tab?.url) throw Error('Buka situs HTTP/HTTPS untuk mengatur penangkapan.');
    try { activeUrl = new URL(tab.url); } catch { throw Error('Buka situs HTTP/HTTPS untuk mengatur penangkapan.'); }
    if (!['http:', 'https:'].includes(activeUrl.protocol)) throw Error('Buka situs HTTP/HTTPS untuk mengatur penangkapan.');
    const reply = await chrome.runtime.sendMessage({action:'settings:get'});
    if (!reply?.ok) throw Error(reply?.error || 'Status situs tidak tersedia.');
    const pattern = `${activeUrl.protocol}//${activeUrl.hostname}/*`;
    toggle.checked = !reply.excludedSites.includes(pattern) && (reply.scope !== 'sites' || reply.sitePatterns.includes(pattern));
    const permitted = await chrome.permissions.contains({origins:[`${activeUrl.protocol}//${activeUrl.hostname}/*`]});
    siteStatus.textContent = `${activeUrl.hostname}${!permitted ? ': izin situs belum diberikan' : !reply.enabled ? ': penangkap global nonaktif' : toggle.checked ? ': penangkap aktif' : ': dikecualikan'}`;
    toggle.disabled = false;
  } catch (error) { siteStatus.textContent = error.message; }
}
toggle.addEventListener('change', async () => {
  const enabled = toggle.checked;
  toggle.disabled = true;
  try {
    if (enabled && !await chrome.permissions.request({origins:[`${activeUrl.protocol}//${activeUrl.hostname}/*`]})) throw Error('Izin situs ditolak.');
    const reply = await chrome.runtime.sendMessage({action:'settings:setSite', enabled, origin:activeUrl.origin});
    if (!reply?.ok) throw Error(reply?.error || 'Penangkap gagal diubah.');
    notify(enabled?'Penangkap situs aktif.':'Penangkap situs nonaktif. Muat ulang halaman untuk melepas penangkap lama.');
  } catch (error) { toggle.checked = !enabled; notify(error.message); }
  finally { await loadSite(); }
});
async function loadGlobal() {
  globalToggle.disabled = true;
  try {
    const reply = await chrome.runtime.sendMessage({action:'settings:get'});
    if (!reply?.ok) throw Error(reply?.error || 'Status penangkap tidak tersedia.');
    globalToggle.checked = reply.enabled;
    grantCapture.hidden = reply.globalPermission && reply.scope !== 'sites';
    globalStatus.textContent = !reply.enabled ? 'Penangkap global nonaktif.' : reply.scope === 'sites' ? 'Mode situs lama dipertahankan. Pilih Izinkan semua situs untuk penangkapan global.' : reply.globalPermission ? 'Aktif pada situs yang diizinkan browser, kecuali pengecualian Anda.' : reply.offer ? 'Izinkan sekali untuk menangkap lintas situs. Pilihan lama tetap disimpan.' : 'Izin semua situs belum diberikan.';
    globalToggle.disabled = false;
  } catch (error) { globalStatus.textContent = error.message; }
}
globalToggle.addEventListener('change', async () => {
  const enabled = globalToggle.checked;
  globalToggle.disabled = true;
  try {
    if (enabled && !await chrome.permissions.request({origins:allSites})) throw Error('Izin semua situs ditolak. Pilihan lama dipertahankan.');
    const reply = await chrome.runtime.sendMessage({action:'settings:setGlobal',enabled});
    if (!reply?.ok) throw Error(reply?.error || 'Penangkap gagal diubah.');
  } catch (error) { notify(error.message); }
  finally { await loadGlobal(); await loadSite(); }
});
grantCapture.addEventListener('click', async () => {
  grantCapture.disabled = true;
  try {
    if (!await chrome.permissions.request({origins:allSites})) throw Error('Izin semua situs ditolak.');
    const reply = await chrome.runtime.sendMessage({action:'settings:setGlobal',enabled:true});
    if (!reply?.ok) throw Error(reply?.error || 'Penangkap gagal diubah.');
  } catch (error) { notify(error.message); }
  finally { grantCapture.disabled = false; await loadGlobal(); await loadSite(); }
});
let openingApproval = false;
const manualUrl = document.querySelector('#url');
manualUrl.addEventListener('input', () => manualUrl.removeAttribute('aria-invalid'));
document.querySelector('#manual-form').addEventListener('submit', async event => {
  event.preventDefault();
  if (openingApproval) return;
  const button = document.querySelector('#add');
  let url;
  try {
    url = new URL(manualUrl.value.trim());
    if (!['http:', 'https:'].includes(url.protocol) || url.username || url.password) throw Error('Masukkan URL HTTP/HTTPS tanpa kredensial.');
  } catch {
    manualUrl.setAttribute('aria-invalid', 'true');
    manualUrl.focus();
    notify('Masukkan URL HTTP/HTTPS tanpa kredensial.');
    return;
  }
  openingApproval = true;
  button.disabled = true;
  try {
    const reply = await chrome.runtime.sendMessage({action:'approval:open',url:url.href,referrer:activeUrl?.href});
    if (!reply?.ok) throw Error(reply?.error || 'Tidak ada respons.');
    notify('Persetujuan dibuka. Pilih nama file, folder, dan tempat mengunduh.');
  } catch (error) { notify(error.message); }
  finally { openingApproval = false; button.disabled = false; }
});
loadGlobal();
loadSite();
document.querySelector('#settings').addEventListener('click', async () => {
  try { await chrome.tabs.create({ url: `chrome://extensions/?id=${chrome.runtime.id}` }); }
  catch (error) { notify(`Detail ekstensi gagal dibuka: ${error.message}`); }
});
let checkingConnection = false;
async function checkConnection(wake = false) {
  if (checkingConnection) return;
  checkingConnection = true;
  const button = document.querySelector('#check-connection');
  const label = document.querySelector('#connection-status');
  const detail = document.querySelector('#connection-detail');
  const state = document.querySelector('.connection-state');
  button.disabled = true;
  state.dataset.state = 'checking';
  label.textContent = 'Memeriksa koneksi…';
  try {
    detail.textContent = '';
    const reply = await chrome.runtime.sendMessage({ action: 'status', wake });
    if (!reply?.ok || reply.connected !== true) throw Error(reply?.error || 'Aplikasi RDM tidak merespons.');
    state.dataset.state = 'connected';
    label.textContent = 'Terhubung ke RDM';
    detail.textContent = 'Ekstensi siap mengirim unduhan ke aplikasi.';
  } catch (error) {
    state.dataset.state = 'disconnected';
    label.textContent = 'Tidak terhubung';
    detail.textContent = 'Pastikan RDM sudah terpasang dan versinya sesuai. Koneksi akan diperiksa lagi otomatis.';
  } finally { checkingConnection = false; button.disabled = false; }
}
document.querySelector('#check-connection').addEventListener('click', () => checkConnection(true));
checkConnection(true);
setInterval(checkConnection, 15000);
