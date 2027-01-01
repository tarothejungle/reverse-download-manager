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
    if (!tab?.url) throw Error(tr('Buka situs HTTP/HTTPS untuk mengatur penangkapan.', 'Open an HTTP or HTTPS site to set up capture.'));
    try { activeUrl = new URL(tab.url); } catch { throw Error(tr('Buka situs HTTP/HTTPS untuk mengatur penangkapan.', 'Open an HTTP or HTTPS site to set up capture.')); }
    if (!['http:', 'https:'].includes(activeUrl.protocol)) throw Error(tr('Buka situs HTTP/HTTPS untuk mengatur penangkapan.', 'Open an HTTP or HTTPS site to set up capture.'));
    const reply = await chrome.runtime.sendMessage({action:'settings:get'});
    if (!reply?.ok) throw Error(reply?.error || tr('Status situs tidak tersedia.', 'Site status unavailable.'));
    const pattern = `${activeUrl.protocol}//${activeUrl.hostname}/*`;
    toggle.checked = !reply.excludedSites.includes(pattern) && (reply.scope !== 'sites' || reply.sitePatterns.includes(pattern));
    const permitted = await chrome.permissions.contains({origins:[`${activeUrl.protocol}//${activeUrl.hostname}/*`]});
    siteStatus.textContent = `${activeUrl.hostname}${!permitted ? tr(': izin situs belum diberikan', ': site permission required') : !reply.enabled ? tr(': penangkap global nonaktif', ': global capture off') : toggle.checked ? tr(': penangkap aktif', ': capture on') : tr(': dikecualikan', ': excluded')}`;
    toggle.disabled = false;
  } catch (error) { siteStatus.textContent = error.message; }
}
toggle.addEventListener('change', async () => {
  const enabled = toggle.checked;
  toggle.disabled = true;
  try {
    if (enabled && !await chrome.permissions.request({origins:[`${activeUrl.protocol}//${activeUrl.hostname}/*`]})) throw Error(tr('Izin situs ditolak.', 'Site permission denied.'));
    const reply = await chrome.runtime.sendMessage({action:'settings:setSite', enabled, origin:activeUrl.origin});
    if (!reply?.ok) throw Error(reply?.error || tr('Penangkap gagal diubah.', 'Could not update capture settings.'));
    notify(enabled?tr('Penangkap situs aktif.', 'Site capture enabled.'):tr('Penangkap situs nonaktif. Muat ulang halaman untuk melepas penangkap lama.', 'Site capture off. Reload the page for this change to take effect.'));
  } catch (error) { toggle.checked = !enabled; notify(error.message); }
  finally { await loadSite(); }
});
async function loadGlobal() {
  globalToggle.disabled = true;
  try {
    const reply = await chrome.runtime.sendMessage({action:'settings:get'});
    if (!reply?.ok) throw Error(reply?.error || tr('Status penangkap tidak tersedia.', 'Capture status unavailable.'));
    globalToggle.checked = reply.enabled;
    grantCapture.hidden = reply.globalPermission && reply.scope !== 'sites';
    if (!reply.enabled) globalStatus.textContent = tr('Penangkapan otomatis nonaktif.', 'Automatic capture is off.');
    else if (reply.scope === 'sites') globalStatus.textContent = tr('Hanya aktif di situs pilihan Anda.', 'Active only on the sites you selected.');
    else if (reply.globalPermission) globalStatus.textContent = tr('Aktif di semua situs yang Anda izinkan.', 'Active on all sites you allow.');
    else globalStatus.textContent = tr('Akses ke semua situs belum diizinkan.', 'Access to all sites is off.');
    globalToggle.disabled = false;
  } catch (error) { globalStatus.textContent = error.message; }
}
globalToggle.addEventListener('change', async () => {
  const enabled = globalToggle.checked;
  globalToggle.disabled = true;
  try {
    if (enabled && !await chrome.permissions.request({origins:allSites})) throw Error(tr('Izin semua situs ditolak. Pilihan lama dipertahankan.', 'Access denied. Your existing choices are unchanged.'));
    const reply = await chrome.runtime.sendMessage({action:'settings:setGlobal',enabled});
    if (!reply?.ok) throw Error(reply?.error || tr('Penangkap gagal diubah.', 'Could not update capture settings.'));
  } catch (error) { notify(error.message); }
  finally { await loadGlobal(); await loadSite(); }
});
grantCapture.addEventListener('click', async () => {
  grantCapture.disabled = true;
  try {
    if (!await chrome.permissions.request({origins:allSites})) throw Error(tr('Izin semua situs ditolak.', 'Access to all sites denied.'));
    const reply = await chrome.runtime.sendMessage({action:'settings:setGlobal',enabled:true});
    if (!reply?.ok) throw Error(reply?.error || tr('Penangkap gagal diubah.', 'Could not update capture settings.'));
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
    if (!['http:', 'https:'].includes(url.protocol) || url.username || url.password) throw Error(tr('Masukkan URL HTTP/HTTPS tanpa kredensial.', 'Enter an HTTP or HTTPS URL without login details.'));
  } catch {
    manualUrl.setAttribute('aria-invalid', 'true');
    manualUrl.focus();
    notify(tr('Masukkan URL HTTP/HTTPS tanpa kredensial.', 'Enter an HTTP or HTTPS URL without login details.'));
    return;
  }
  openingApproval = true;
  button.disabled = true;
  try {
    const reply = await chrome.runtime.sendMessage({action:'approval:open',url:url.href,referrer:activeUrl?.href});
    if (!reply?.ok) throw Error(reply?.error || tr('Tidak ada respons.', 'No response.'));
    notify(tr('Persetujuan dibuka. Pilih nama file, folder, dan tempat mengunduh.', 'Review the file name, folder and download options in the new window.'));
  } catch (error) { notify(error.message); }
  finally { openingApproval = false; button.disabled = false; }
});
document.querySelector('#settings').addEventListener('click', async () => {
  try { await chrome.tabs.create({ url: `chrome://extensions/?id=${chrome.runtime.id}` }); }
  catch (error) { notify(tr('Detail ekstensi gagal dibuka: ', 'Could not open extension details: ') + error.message); }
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
  label.textContent = tr('Memeriksa koneksi…', 'Checking connection…');
  try {
    detail.textContent = '';
    const reply = await chrome.runtime.sendMessage({ action: 'status', wake });
    if (!reply?.ok || reply.connected !== true) throw Error(reply?.error || tr('Aplikasi RDM tidak merespons.', 'RDM did not respond.'));
    state.dataset.state = 'connected';
    label.textContent = tr('Terhubung ke RDM', 'Connected to RDM');
  } catch (error) {
    state.dataset.state = 'disconnected';
    label.textContent = tr('Tidak terhubung', 'Disconnected');
    detail.textContent = tr('Pastikan RDM sudah terpasang dan versinya sesuai. Koneksi akan diperiksa lagi otomatis.', 'Check that RDM is installed and up to date. The extension will retry automatically.');
  } finally { checkingConnection = false; button.disabled = false; }
}
document.querySelector('#check-connection').addEventListener('click', () => checkConnection(true));
function refreshPopup(wake) {
  loadGlobal();
  loadSite();
  checkConnection(wake);
}
document.addEventListener('languagechange', () => refreshPopup(false));
languageReady.then(() => refreshPopup(true));
setInterval(checkConnection, 15000);
