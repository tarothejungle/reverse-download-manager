// Only translate labels that shipped with the page. File names and URLs arrive later.
function tr(id, en) {
  return document.documentElement.lang === 'en' ? en : id;
}

const languageReady = (async () => {
  const picker = document.querySelector('#language');
  const fields = [];
  for (const el of document.querySelectorAll('[data-en]')) {
    const key = el.hasAttribute('placeholder') ? 'placeholder' : el.hasAttribute('aria-label') ? 'ariaLabel' : 'textContent';
    fields.push({ el, key, id: el[key] });
  }
  function apply(language) {
    document.documentElement.lang = language === 'en' ? 'en' : 'id';
    if (picker) picker.value = document.documentElement.lang;
    for (const { el, key, id } of fields) {
      el[key] = tr(id, el.dataset.en);
      if (el.hasAttribute('title')) el.title = el[key];
    }
  }
  const saved = await chrome.storage.local.get('language').catch(() => ({}));
  apply(saved.language);
  picker?.addEventListener('change', async () => {
    const language = picker.value;
    try {
      await chrome.storage.local.set({ language });
      apply(language);
      document.dispatchEvent(new Event('languagechange'));
    } catch {
      picker.value = document.documentElement.lang;
      document.querySelector('#status').textContent = tr('Bahasa gagal disimpan.', 'Could not save language.');
    }
  });
})();
