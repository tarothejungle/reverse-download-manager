(() => {
  if (globalThis.rdlmCpanelDownload) return;
  globalThis.rdlmCpanelDownload = true;
  const page = new URL(location.href);
  const session = /^\/(cpsess\d+)\/frontend\/[^/]+\//.exec(page.pathname)?.[1];
  if (!session || page.protocol !== 'https:') return;
  function requestApproval(value) {
    if (!document.documentElement?.hasAttribute('data-rdlm-capture')) return false;
    let url;
    try { url = new URL(String(value), location.href); } catch { return false; }
    if (!navigator.userActivation.isActive || url.origin !== page.origin || url.username || url.password ||
        url.pathname !== `/${session}/download` || !url.searchParams.get('file')) return false;
    // Only request approval. Page-world messages never authorize native delivery.
    window.postMessage({ type: 'rdlm:cpanel-download', url: url.href }, page.origin);
    return true;
  }
  const originalOpen = window.open;
  window.open = function (value, ...args) {
    return requestApproval(value) ? null : Reflect.apply(originalOpen, this, [value, ...args]);
  };
  const prototype = HTMLIFrameElement.prototype;
  const src = Object.getOwnPropertyDescriptor(prototype, 'src');
  if (src?.configurable && src.set) {
    Object.defineProperty(prototype, 'src', {
      ...src,
      set(value) {
        // cPanel downloadFile appends a hidden download_box before assigning src.
        if (this.name.startsWith('download_box_') && this.style.display === 'none' && requestApproval(value)) return;
        Reflect.apply(src.set, this, [value]);
      },
    });
  }
})();
