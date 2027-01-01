(() => {
  const picker = document.querySelector('#appearance');
  const scheme = matchMedia('(prefers-color-scheme: dark)');
  const root = document.documentElement;
  const apply = value => {
    const theme = ['light', 'dark'].includes(value) ? value : 'system';
    root.dataset.theme = theme;
    picker?.setAttribute('aria-checked', String(theme === 'dark' || (theme === 'system' && scheme.matches)));
  };
  chrome.storage.local.get('appearance').then(value => apply(value.appearance)).catch(() => apply('system'));
  picker?.addEventListener('click', () => {
    const appearance = picker.getAttribute('aria-checked') === 'true' ? 'light' : 'dark';
    apply(appearance);
    chrome.storage.local.set({ appearance }).catch(() => {});
  });
  scheme.addEventListener('change', () => apply(root.dataset.theme));
  chrome.storage.onChanged.addListener((changes, area) => {
    if (area === 'local' && changes.appearance) apply(changes.appearance.newValue);
  });
})();
