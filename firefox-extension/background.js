'use strict';

const host = 'com.rdm.native_host';
const web = ['https://*/*', 'http://*/*'];
const english = browser.i18n?.getUILanguage().startsWith('en');

async function registerMenus() {
  await browser.menus.removeAll();
  browser.menus.create({ id: 'video', title: english ? 'Choose video quality in RDM' : 'Pilih kualitas video di RDM', contexts: ['page', 'frame', 'video', 'image', 'link'], documentUrlPatterns: web });
  browser.menus.create({ id: 'tab-video', title: english ? 'Choose video quality for this tab in RDM' : 'Pilih kualitas video tab ini di RDM', contexts: ['tab'] });
  browser.menus.create({ id: 'link', title: english ? 'Save link in RDM (paused)' : 'Simpan tautan di RDM (dijeda)', contexts: ['link'], targetUrlPatterns: web });
}

browser.runtime.onInstalled.addListener(registerMenus);
browser.runtime.onStartup?.addListener(registerMenus);
browser.runtime.onMessage.addListener((message, sender) => {
  if (sender.id !== browser.runtime.id || !['videoChoices', 'queueVideo'].includes(message.action)) return;
  if (!sender.tab || sender.tab.incognito || sender.frameId !== 0 || !sender.url?.startsWith('https://www.youtube.com/')) return;
  const url = new URL(sender.tab.url || sender.url);
  if (url.origin !== 'https://www.youtube.com' || !youtubeVideo(url) || youtubeVideo(url) !== message.payload?.video) return Promise.resolve({error:'navigation'});
  return send(message.action, message.payload).catch(() => ({error:'native'}));
});

// The video a YouTube tab shows, on a watch page or in Shorts.
function youtubeVideo(url) {
  return url.pathname === '/watch' ? url.searchParams.get('v') : /^\/shorts\/([\w-]{11})\/?$/.exec(url.pathname)?.[1];
}

async function send(action, payload) {
  const reply = await browser.runtime.sendNativeMessage(host, {
    id: `F_${crypto.randomUUID()}`,
    content: { action, isError: false, payload: JSON.stringify(payload) }
  });
  if (!reply?.content || reply.content.isError) throw Error('RDM menolak permintaan. Periksa koneksi dan tujuan unduhan.');
  return JSON.parse(reply.content.payload);
}

async function report(task) {
  let title, text;
  try {
    title = await task();
    text = 'OK';
  } catch {
    title = english ? 'Check the URL, open RDM and check Firefox registration.' : 'Permintaan gagal. Periksa URL, buka RDM dan cek registrasi Firefox.';
    text = '!';
  }
  await browser.action.setTitle({ title });
  await browser.action.setBadgeText({ text });
}

browser.action.onClicked.addListener(tab => {
  if (tab.incognito) return;
  return report(async () => {
    if ((await send('connect', null))?.connected !== true) throw Error();
    return english ? 'Connected to RDM. Right-click a page or link to send it.' : 'RDM terhubung. Klik kanan halaman atau tautan untuk mengirim.';
  });
});

browser.menus.onClicked.addListener((info, tab) => {
  if (!tab || tab.incognito || !['video', 'tab-video', 'link'].includes(info.menuItemId)) return;
  return report(async () => {
    const video = info.menuItemId === 'video' || info.menuItemId === 'tab-video';
    const raw = info.menuItemId === 'tab-video' ? tab.url : (info.linkUrl || (video && (info.pageUrl || tab.url)));
    const url = new URL(raw);
    if (!['https:', 'http:'].includes(url.protocol) || url.username || url.password) throw Error();
    url.hash = '';
    const type = video ? 'videoReview' : /\.m3u8$/i.test(url.pathname) ? 'hls' : 'http';
    const ok = await send('add', {
      items: [{ type, link: url.href, headers: {}, conflictPolicy: 'numbered' }],
      options: { silentAdd: true, silentStart: true }
    });
    if (ok !== true) throw Error();
    if (english) return video ? 'Check the video and choose a quality in RDM.' : 'Link saved in RDM as a paused download.';
    return video ? 'Periksa video dan pilih kualitas di RDM.' : 'Tautan disimpan di RDM dalam keadaan dijeda.';
  });
});
