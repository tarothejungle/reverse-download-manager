const token = location.hash.slice(1);
const status = document.querySelector('#status');
const reopen = document.querySelector('#reopen');
async function openApproval() {
  reopen.disabled = true;
  try {
    const reply = await chrome.runtime.sendMessage({ action: 'attachment:prepare', token });
    if (!reply?.ok) throw Error(reply?.error || 'Persetujuan gagal disiapkan.');
    status.textContent = 'Pilih Unduh lewat RDM di popup persetujuan. Tab situs sumber tidak diubah.';
  } catch (error) {
    status.textContent = error.message;
  }
  reopen.disabled = false;
}
reopen.addEventListener('click', openApproval);
openApproval();
