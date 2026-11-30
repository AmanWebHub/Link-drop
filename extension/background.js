// DropLink Connector — background service worker
// Handles: context menus, browser download capture, auto-capture setting,
// and suppressing Chrome's native download UI.

const BRIDGE = 'http://127.0.0.1:47654';
const CAPTURE_KEY = 'autoCapture';
const RECENT_KEY = 'recentActivity';
const PING_TIMEOUT_MS = 2000;
const MAX_URL_LEN = 4096;
const MAX_RECENT = 8;

// ---- Helpers --------------------------------------------------------------

function isValidHttpUrl(value) {
  try {
    const u = new URL(value);
    return u.protocol === 'http:' || u.protocol === 'https:';
  } catch {
    return false;
  }
}

function isBlobOrDataUrl(value) {
  if (!value) return false;
  return value.startsWith('blob:') || value.startsWith('data:');
}

async function flashBadge(text, color) {
  try {
    await chrome.action.setBadgeText({ text });
    await chrome.action.setBadgeBackgroundColor({ color });
    setTimeout(() => chrome.action.setBadgeText({ text: '' }), 3000);
  } catch {}
}

// Unset == enabled. Only an explicit `false` disables capture.
async function isAutoCaptureEnabled() {
  try {
    const result = await chrome.storage.local.get(CAPTURE_KEY);
    return result[CAPTURE_KEY] !== false;
  } catch {
    return true;
  }
}

async function ping() {
  const ctrl = new AbortController();
  const t = setTimeout(() => ctrl.abort(), PING_TIMEOUT_MS);
  try {
    const r = await fetch(BRIDGE + '/ping', { cache: 'no-store', signal: ctrl.signal });
    if (!r.ok) return false;
    const data = await r.json();
    return data && data.ok === true;
  } catch {
    return false;
  } finally {
    clearTimeout(t);
  }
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
      const reason = data && data.error ? data.error : 'HTTP ' + r.status;
      return { ok: false, error: reason };
    }
    return { ok: true };
  } catch {
    return { ok: false, error: 'DropLink is not running or could not be reached.' };
  }
}

async function recordActivity(entry) {
  try {
    const result = await chrome.storage.local.get(RECENT_KEY);
    const list = Array.isArray(result[RECENT_KEY]) ? result[RECENT_KEY] : [];
    list.unshift({ ...entry, at: Date.now() });
    while (list.length > MAX_RECENT) list.pop();
    await chrome.storage.local.set({ [RECENT_KEY]: list });
  } catch (e) {
    console.warn('[DropLink] recordActivity failed:', e);
  }
}

// ---- Download UI suppression ---------------------------------------------

/**
 * Hide Chrome's native download bubble/shelf for this profile.
 *
 * This is a *global* effect: while any extension has called this, the
 * download UI is hidden for every download in the profile. The user
 * cannot override it from Chrome's settings.
 *
 * Requires "downloads.ui" in manifest.json.
 */
async function applyDownloadUiPreference() {
  if (!chrome.downloads || typeof chrome.downloads.setUiOptions !== 'function') {
    console.warn(
      '[DropLink] chrome.downloads.setUiOptions is not available on this Chrome version.'
    );
    return;
  }

  try {
    await chrome.downloads.setUiOptions({ enabled: false });
    console.log('[DropLink] Native download UI disabled for this profile.');
  } catch (error) {
    console.error('[DropLink] Failed to disable native download UI:', error);
    // Do not rethrow: a failure here should not break the download-capture
    // pipeline. The user will simply see Chrome's normal UI.
  }
}

// ---- Install / update / startup ------------------------------------------

chrome.runtime.onInstalled.addListener(() => {
  chrome.contextMenus.removeAll(() => {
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

  // Migrate: ensure the setting exists and is enabled by default.
  chrome.storage.local.get(CAPTURE_KEY, (result) => {
    if (result[CAPTURE_KEY] === undefined) {
      chrome.storage.local.set({ [CAPTURE_KEY]: true });
    }
  });

  // Hide the native download UI. This runs on install and on every update.
  applyDownloadUiPreference();
});

// Re-apply on every browser start. Preferences set via setUiOptions are
// persisted by Chrome, but calling this here makes the intent explicit and
// guards against the case where another extension (or a future Chrome update)
// might have reset the preference.
chrome.runtime.onStartup.addListener(() => {
  applyDownloadUiPreference();
});

// ---- Context-menu handler -------------------------------------------------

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
  await recordActivity({
    source: 'context-menu',
    url,
    ok: result.ok,
    error: result.ok ? null : result.error,
  });
});

// ---- Download capture -----------------------------------------------------

chrome.downloads.onCreated.addListener((item) => {
  processDownload(item).catch((e) => {
    console.warn('[DropLink] processDownload threw:', e);
  });
});

async function processDownload(item) {
  const snapshot = {
    id: item.id,
    url: item.url,
    finalUrl: item.finalUrl,
    filename: item.filename,
    mime: item.mime,
    state: item.state,
    referrer: item.referrer,
    byExtensionId: item.byExtensionId || null,
    byExtensionName: item.byExtensionName || null,
  };
  console.log('[DropLink] onCreated:', snapshot);

  if (item.byExtensionId) {
    console.log('[DropLink] skipping extension-initiated download');
    return;
  }

  if (!(await isAutoCaptureEnabled())) {
    console.log('[DropLink] auto-capture disabled — leaving browser download untouched');
    return;
  }

  // --- Pick the best URL we can use ---
  let url = null;
  let urlSource = null;

  if (item.url && isValidHttpUrl(item.url)) {
    url = item.url;
    urlSource = 'item.url';
  } else if (item.finalUrl && isValidHttpUrl(item.finalUrl)) {
    url = item.finalUrl;
    urlSource = 'item.finalUrl';
  } else {
    for (let i = 0; i < 5 && !url; i++) {
      await sleep(200);
      try {
        const found = await chrome.downloads.search({ id: item.id });
        const fresh = found && found[0];
        if (!fresh) break;
        if (fresh.finalUrl && isValidHttpUrl(fresh.finalUrl)) {
          url = fresh.finalUrl;
          urlSource = 'polled finalUrl';
        } else if (fresh.url && isValidHttpUrl(fresh.url)) {
          url = fresh.url;
          urlSource = 'polled url';
        }
      } catch (e) {
        console.log('[DropLink] search failed:', e);
      }
    }
  }

  if (!url) {
    const reason = isBlobOrDataUrl(item.url)
      ? 'Download is a blob:/data: URL — DropLink cannot capture it'
      : 'No usable http(s) URL in download event';
    console.warn('[DropLink]', reason, {
      url: item.url,
      finalUrl: item.finalUrl,
    });
    await flashBadge('?', '#666');
    await recordActivity({
      source: 'download-event',
      url: item.url || '(empty)',
      ok: false,
      error: reason,
    });
    return;
  }

  if (url.length > MAX_URL_LEN) {
    console.warn('[DropLink] URL too long, skipping');
    await flashBadge('!', '#c62828');
    return;
  }

  console.log(`[DropLink] chosen URL (${urlSource}): ${url}`);

  if (!(await ping())) {
    console.log('[DropLink] DropLink not reachable — leaving browser download');
    await flashBadge('?', '#666');
    await recordActivity({
      source: 'download-event',
      url,
      ok: false,
      error: 'DropLink not reachable',
    });
    return;
  }

  console.log('[DropLink] sending to DropLink:', url);
  const result = await sendUrl(url);
  if (!result.ok) {
    console.warn('[DropLink] send failed:', result.error);
    await flashBadge('!', '#c62828');
    await recordActivity({
      source: 'download-event',
      url,
      ok: false,
      error: result.error,
    });
    return;
  }

  // DropLink accepted the URL — now cancel the browser's copy so there is
  // no duplicate download. The native UI has already been suppressed by
  // setUiOptions, so the user will not see a lingering bubble.
  console.log('[DropLink] accepted by DropLink, cancelling browser download', item.id);
  try {
    await chrome.downloads.cancel(item.id);
  } catch (e) {
    console.log('[DropLink] cancel failed:', e);
  }
  try {
    await chrome.downloads.erase({ id: item.id });
  } catch (e) {
    console.log('[DropLink] erase failed:', e);
  }

  await flashBadge('✓', '#2e7d32');
  await recordActivity({
    source: 'download-event',
    url,
    urlSource,
    ok: true,
    error: null,
  });
}

function sleep(ms) {
  return new Promise((r) => setTimeout(r, ms));
}