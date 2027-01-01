const token = location.hash.slice(1);
const status = document.querySelector('#status');
const reopen = document.querySelector('#reopen');
async function openApproval() {
  reopen.disabled = true;
  try {
    const reply = await chrome.runtime.sendMessage({ action: 'attachment:prepare', token });
    if (!reply?.ok) throw Error(reply?.error || tr('Persetujuan gagal disiapkan.', 'Could not prepare the approval window.'));
    status.textContent = tr('Pilih “Unduh lewat RDM” di jendela persetujuan.', 'Choose Download with RDM in the approval window.');
  } catch (error) {
    status.textContent = error.message;
  }
  reopen.disabled = false;
}
reopen.addEventListener('click', openApproval);
languageReady.then(openApproval);
