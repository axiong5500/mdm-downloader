/* MDM 接管助手 —— 把浏览器下载转交给本机 MDM */

const DEFAULT_PORT = 17800;

async function getConf() {
  const c = await chrome.storage.local.get({ port: DEFAULT_PORT, autoCapture: true });
  return c;
}

async function sendToMDM(url, name, referer) {
  const { port } = await getConf();
  const qs = new URLSearchParams({ url, json: '1' });
  if (name) qs.set('name', name);
  if (referer) qs.set('referer', referer);
  const res = await fetch(`http://127.0.0.1:${port}/add?${qs.toString()}`, {
    method: 'GET',
    cache: 'no-store',
  });
  if (!res.ok) throw new Error('HTTP ' + res.status);
  const data = await res.json();
  if (!data.ok) throw new Error(data.error || '入队失败');
  return data;
}

async function ping() {
  const { port } = await getConf();
  try {
    const res = await fetch(`http://127.0.0.1:${port}/ping`, { cache: 'no-store' });
    return res.ok;
  } catch {
    return false;
  }
}

chrome.runtime.onInstalled.addListener(async () => {
  chrome.contextMenus.create({
    id: 'fluxdl-link',
    title: '用 MDM 下载此链接',
    contexts: ['link'],
  });
  chrome.contextMenus.create({
    id: 'fluxdl-media',
    title: '用 MDM 下载此媒体',
    contexts: ['video', 'audio', 'image'],
  });
});

chrome.contextMenus.onClicked.addListener(async (info, tab) => {
  const url = info.linkUrl || info.srcUrl;
  if (!url) return;
  try {
    await sendToMDM(url, null, tab ? tab.url : '');
  } catch (e) {
    console.warn('MDM 入队失败', e);
  }
});

// 接管浏览器自身的下载：创建后立刻取消并转交 MDM
chrome.downloads.onCreated.addListener(async (item) => {
  const { autoCapture } = await getConf();
  if (!autoCapture) return;
  if (!/^https?:/i.test(item.url)) return;
  if (!(await ping())) return;

  try {
    await sendToMDM(item.url, item.filename ? item.filename.split(/[\\/]/).pop() : null, item.referrer || '');
    await chrome.downloads.cancel(item.id);
    await chrome.downloads.erase({ id: item.id });
  } catch (e) {
    console.warn('MDM 接管失败，交回浏览器', e);
  }
});

chrome.runtime.onMessage.addListener((msg, _sender, sendResponse) => {
  if (msg && msg.type === 'grab-current-tab') {
    (async () => {
      const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
      if (!tab) return sendResponse({ ok: false, error: '没有活动标签页' });
      try {
        const data = await sendToMDM(tab.url, null, '');
        sendResponse({ ok: true, data });
      } catch (e) {
        sendResponse({ ok: false, error: String(e) });
      }
    })();
    return true;
  }
});