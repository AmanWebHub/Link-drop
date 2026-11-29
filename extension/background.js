const BRIDGE = 'http://127.0.0.1:47654';

chrome.runtime.onInstalled.addListener(() => {
  chrome.contextMenus.create({
    id: 'droplink-link',
    title: 'Send link to DropLink',
    contexts: ['link'],
  });
  chrome.contextMenus.create({
    id: 'droplink-page',
    title: 'Send this page to DropLink',
    contexts: ['page'],
  });
});

function isValidHttpUrl(value) {
  try {
    const u = new URL(value);
    return u.protocol === 'http:' || u.protocol === 'https:';
  } catch { return false; }
}

async function flashBadge(text, color) {
  try {
    await chrome.action.setBadgeText({ text });
    await chrome.action.setBadgeBackgroundColor({ color });
    setTimeout(() => chrome.action.setBadgeText({ text: '' }), 3000);
  } catch {}
}

async function sendUrl(url) {
  try {
    const r = await fetch(BRIDGE + '/download', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ url }),
    });
    let data = null;
    try { data = await r.json(); } catch {}
    if (!r.ok || !data || data.ok !== true) {
      const reason = (data && data.error) ? data.error : ('HTTP ' + r.status);
      return { ok: false, error: reason };
    }
    return { ok: true };
  } catch {
    return { ok: false, error: 'DropLink is not running or could not be reached.' };
  }
}

chrome.contextMenus.onClicked.addListener(async (info, tab) => {
  let url = null;
  if (info.menuItemId === 'droplink-link') {
    url = info.linkUrl;
  } else if (info.menuItemId === 'droplink-page') {
    url = info.pageUrl || (tab && tab.url);
  }
  if (!url) { await flashBadge('?', '#666'); return; }
  if (!isValidHttpUrl(url)) { await flashBadge('!', '#c62828'); return; }

  const result = await sendUrl(url);
  await flashBadge(result.ok ? '✓' : '!', result.ok ? '#2e7d32' : '#c62828');
});