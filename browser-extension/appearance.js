(() => {
  const picker = document.querySelector('#appearance');
  const apply = value => {
    document.documentElement.dataset.theme = ['light', 'dark'].includes(value) ? value : 'system';
    if (picker) picker.value = document.documentElement.dataset.theme;
  };
  chrome.storage.local.get('appearance').then(value => apply(value.appearance)).catch(() => apply('system'));
  picker?.addEventListener('change', () => {
    apply(picker.value);
    chrome.storage.local.set({ appearance: picker.value }).catch(() => {});
  });
  chrome.storage.onChanged.addListener((changes, area) => {
    if (area === 'local' && changes.appearance) apply(changes.appearance.newValue);
  });
})();
