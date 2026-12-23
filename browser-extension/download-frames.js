(() => {
  if (globalThis.rdlmDownloadFrames) return;
  globalThis.rdlmDownloadFrames = true;
  const installed = new WeakSet();
  function install(frame) {
    try {
      const doc = frame.contentDocument;
      if (!doc || installed.has(doc) || !['about:blank', 'about:srcdoc'].includes(doc.URL)) return;
      installed.add(doc);
      doc.addEventListener('click', event => {
        if (!document.documentElement?.hasAttribute('data-rdlm-capture')) return;
        const anchor = event.composedPath().find(node => node instanceof frame.contentWindow.HTMLAnchorElement);
        if (!anchor || !anchor.hasAttribute('download') || event.defaultPrevented ||
            event.button !== 0 || event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;
        const url = new URL(anchor.href, doc.baseURI);
        if (!['http:', 'https:'].includes(url.protocol) || url.username || url.password) return;
        event.preventDefault();
        event.stopImmediatePropagation();
        // This bridge requests approval only, never native delivery.
        window.postMessage({ type: 'rdlm:frame-download', url: url.href,
          name: String(anchor.download || '').slice(0, 240) }, location.origin);
      }, true);
    } catch { /* Cross-origin frames remain owned by the browser. */ }
  }
  // Capture runs before the iframe's load callback creates and clicks its anchor.
  window.addEventListener('load', event => {
    if (event.target instanceof HTMLIFrameElement) install(event.target);
  }, true);
  const appendChild = Node.prototype.appendChild;
  Node.prototype.appendChild = function (node) {
    if (node instanceof HTMLIFrameElement) {
      node.addEventListener('load', () => install(node), true);
    }
    const result = Reflect.apply(appendChild, this, [node]);
    if (node instanceof HTMLIFrameElement) install(node);
    return result;
  };
})();
