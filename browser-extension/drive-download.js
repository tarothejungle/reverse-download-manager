(() => {
  if (globalThis.rdlmDriveDownload) return;
  globalThis.rdlmDriveDownload = true;
  if (new URL(location.href).origin !== 'https://drive.google.com') return;
  function approve(value) {
    if (!document.documentElement?.hasAttribute('data-rdlm-capture')) return false;
    let url;
    try { url = new URL(String(value), location.href); } catch { return false; }
    const endpoint = url.protocol === 'https:' && !url.username && !url.password && !url.port &&
      ((url.hostname === 'drive.usercontent.google.com' && url.pathname === '/download') ||
       (url.hostname === 'drive.google.com' && url.pathname === '/uc' && url.searchParams.get('export') === 'download')) &&
      !!url.searchParams.get('id');
    if (!endpoint) return false;
    // Drive may create its iframe after asynchronous preparation. This only
    // opens approval; the page cannot authorize native delivery.
    window.postMessage({type:'rdlm:drive-download', url:url.href}, location.origin);
    return true;
  }
  const descriptor = Object.getOwnPropertyDescriptor(HTMLIFrameElement.prototype, 'src');
  if (descriptor?.configurable && descriptor.set) {
    Object.defineProperty(HTMLIFrameElement.prototype, 'src', {...descriptor,
      set(value) { if (!approve(value)) Reflect.apply(descriptor.set,this,[value]); }
    });
  }
  const setAttribute = Element.prototype.setAttribute;
  Element.prototype.setAttribute = function(name,value) {
    if (this instanceof HTMLIFrameElement && String(name).toLowerCase() === 'src' && approve(value)) return;
    return Reflect.apply(setAttribute,this,[name,value]);
  };
  const open = window.open;
  window.open = function(value,...args) {
    return approve(value) ? null : Reflect.apply(open,this,[value,...args]);
  };
})();
