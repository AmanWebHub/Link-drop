
// DropLink Connector — background service worker
//
// Responsibilities:
//   - Context menus (Send link / Send page).
//   - Capture browser downloads and forward them to DropLink.
//   - Intercept eligible downloads before Chrome chooses a filename.
//   - Replay rejected downloads through Chrome with Save As enabled.

const BRIDGE = 'http://127.0.0.1:47654';
const CAPTURE_KEY = 'autoCapture';
const RECENT_KEY = 'recentActivity';
const PING_TIMEOUT_MS = 2000;
const MAX_URL_LEN = 4096;
const MAX_RECENT = 8;
const PENDING_CLEANUP_MS = 60000;

const pendingCaptures = new Map();

let autoCaptureEnabled = false;
let autoCapturePreferenceReady = false;

async function loadAutoCapturePreference() {
  try {
    const result = await chrome.storage.local.get(CAPTURE_KEY);
    autoCaptureEnabled = result[CAPTURE_KEY] !== false;
    autoCapturePreferenceReady = true;
  } catch (error) {
    console.warn('[DropLink] Could not read auto-capture preference:', error);
    autoCapturePreferenceReady = true;
    autoCaptureEnabled = false;
  }
}

loadAutoCapturePreference();

chrome.storage.onChanged.addListener((changes, areaName) => {
  if (areaName === 'local' && changes[CAPTURE_KEY]) {
    autoCaptureEnabled = changes[CAPTURE_KEY].newValue !== false;
    autoCapturePreferenceReady = true;
  }
});

// ---- Helpers --------------------------------------------------------------

function isValidHttpUrl(value) {
  try {
    const u = new URL(value);
    return u.protocol === 'http:' || u.protocol === 'https:';
  } catch {
    return false;
  }
}

async function flashBadge(text, color) {
  try {
    await chrome.action.setBadgeText({ text });
    await chrome.action.setBadgeBackgroundColor({ color });
    setTimeout(() => chrome.action.setBadgeText({ text: '' }), 3000);
  } catch {}
}

async function ping() {
  const ctrl = new AbortController();
  const t = setTimeout(() => ctrl.abort(), PING_TIMEOUT_MS);

  try {
    const r = await fetch(BRIDGE + '/ping', {
      cache: 'no-store',
      signal: ctrl.signal
    });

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

    try {
      data = await r.json();
    } catch {}

    if (!r.ok || !data || data.ok !== true) {
      const reason = data && data.error
        ? data.error
        : 'HTTP ' + r.status;

      return { ok: false, error: reason };
    }

    return { ok: true };
  } catch {
    return {
      ok: false,
      error: 'DropLink is not running or could not be reached.'
    };
  }
}

async function recordActivity(entry) {
  try {
    const result = await chrome.storage.local.get(RECENT_KEY);
    const list = Array.isArray(result[RECENT_KEY])
      ? result[RECENT_KEY]
      : [];

    list.unshift({ ...entry, at: Date.now() });

    while (list.length > MAX_RECENT) {
      list.pop();
    }

    await chrome.storage.local.set({
      [RECENT_KEY]: list
    });
  } catch (e) {
    console.warn('[DropLink] recordActivity failed:', e);
  }
}

// ---- Download UI suppression ---------------------------------------------

async function applyDownloadUiPreference() {
  if (
    !chrome.downloads ||
    typeof chrome.downloads.setUiOptions !== 'function'
  ) {
    return;
  }

  try {
    await chrome.downloads.setUiOptions({ enabled: false });
    console.log('[DropLink] Native download UI disabled for this profile.');
  } catch (error) {
    console.error(
      '[DropLink] Failed to disable native download UI:',
      error
    );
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

  chrome.storage.local.get(CAPTURE_KEY, (result) => {
    if (result[CAPTURE_KEY] === undefined) {
      chrome.storage.local.set({ [CAPTURE_KEY]: true });
    }

    loadAutoCapturePreference();
  });

  applyDownloadUiPreference();
});

chrome.runtime.onStartup.addListener(() => {
  loadAutoCapturePreference();
  applyDownloadUiPreference();
});

// ---- Context menu ---------------------------------------------------------

chrome.contextMenus.onClicked.addListener(async (info, tab) => {
  let url = null;

  if (info.menuItemId === 'droplink-link') {
    url = info.linkUrl;
  } else if (info.menuItemId === 'droplink-page') {
    url = info.pageUrl || (tab && tab.url);
  }

  if (!url) {
    await flashBadge('?', '#666');
    return;
  }

  if (!isValidHttpUrl(url)) {
    await flashBadge('!', '#c62828');
    return;
  }

  const result = await sendUrl(url);

  await flashBadge(
    result.ok ? '✓' : '!',
    result.ok ? '#2e7d32' : '#c62828'
  );

  await recordActivity({
    source: 'context-menu',
    url,
    ok: result.ok,
    error: result.ok ? null : result.error,
  });
});

// ---- Download capture -----------------------------------------------------

chrome.downloads.onCreated.addListener((item) => {
  if (item.byExtensionId === chrome.runtime.id) {
    console.log(
      '[DropLink] skipping extension-initiated download',
      item.id
    );
    return;
  }

  if (!autoCapturePreferenceReady) {
    console.log(
      '[DropLink] preference not loaded yet — leaving download to Chrome'
    );
    return;
  }

  if (!autoCaptureEnabled) {
    console.log(
      '[DropLink] auto-capture disabled — Chrome handles download'
    );
    return;
  }

  console.log('[DropLink] onCreated:', {
    id: item.id,
    url: item.url,
    finalUrl: item.finalUrl,
    filename: item.filename,
    mime: item.mime,
    state: item.state,
  });

  const url = isValidHttpUrl(item.url)
    ? item.url
    : (
        isValidHttpUrl(item.finalUrl)
          ? item.finalUrl
          : null
      );

  if (!url) {
    console.log(
      '[DropLink] no usable HTTP(S) URL — Chrome handles download'
    );
    return;
  }

  if (url.length > MAX_URL_LEN) {
    console.warn('[DropLink] URL too long — Chrome handles download');
    return;
  }

  // Register synchronously before any asynchronous work.
  const entry = {
    item,
    url,
    urlSource: url === item.url ? 'item.url' : 'item.finalUrl',
    cancelled: false,
    result: null,
  };

  pendingCaptures.set(item.id, entry);

  // Safety cleanup.
  setTimeout(() => {
    if (pendingCaptures.get(item.id) === entry) {
      pendingCaptures.delete(item.id);
    }
  }, PENDING_CLEANUP_MS);

  processCapture(item, entry).catch((error) => {
    console.warn('[DropLink] processCapture threw:', error);
  });
});

async function processCapture(item, entry) {
  if (!(await ping())) {
    console.log('[DropLink] DropLink not reachable');

    entry.result = {
      ok: false,
      error: 'DropLink not reachable'
    };

    await handleCaptureFailure(item, entry);
    return;
  }

  console.log('[DropLink] sending to DropLink:', entry.url);

  const result = await sendUrl(entry.url);
  entry.result = result;

  if (result.ok) {
    console.log('[DropLink] DropLink accepted the URL');

    await flashBadge('✓', '#2e7d32');

    await recordActivity({
      source: 'download-event',
      url: entry.url,
      urlSource: entry.urlSource,
      ok: true,
      error: null,
    });
  } else {
    console.warn('[DropLink] DropLink rejected:', result.error);
    await handleCaptureFailure(item, entry);
  }
}

// ---- Capture failure ------------------------------------------------------

async function handleCaptureFailure(item, entry) {
  await flashBadge('!', '#c62828');

  await recordActivity({
    source: 'download-event',
    url: entry.url,
    urlSource: entry.urlSource,
    ok: false,
    error: (entry.result && entry.result.error) || 'Unknown error',
  });

  if (entry.cancelled) {
    console.log(
      '[DropLink] replaying rejected download through Chrome:',
      entry.url
    );

    await replayThroughChrome(entry);
  } else {
    console.log(
      '[DropLink] original download was not cancelled — Chrome handles it'
    );
  }

  if (pendingCaptures.get(item.id) === entry) {
    pendingCaptures.delete(item.id);
  }
}

// ---- Chrome fallback ------------------------------------------------------

async function replayThroughChrome(entry) {
  try {
    // This is used ONLY when DropLink rejects a download
    // after the original Chrome download has been cancelled.
    // Force the Save As dialog for this rejected download.
    const downloadId = await chrome.downloads.download({
      url: entry.url,
      saveAs: true,
    });

    console.log(
      '[DropLink] Chrome fallback started, new download id =',
      downloadId
    );
  } catch (error) {
    console.error('[DropLink] Chrome fallback failed:', error);
  }
}

// ---- Conditional cancellation --------------------------------------------

chrome.downloads.onDeterminingFilename.addListener((item, suggest) => {
  const entry = pendingCaptures.get(item.id);

  if (!entry) {
    suggest();
    return;
  }

  if (entry.result && entry.result.ok === false) {
    console.log(
      '[DropLink] known rejection — letting Chrome handle download'
    );

    pendingCaptures.delete(item.id);
    suggest();
    return;
  }

  console.log(
    '[DropLink] cancelling original browser download:',
    item.id
  );

  entry.cancelled = true;

  // IMPORTANT:
  // Wait for cancellation to finish BEFORE calling suggest().
  // This prevents Chrome from opening Save As for a download
  // that DropLink eventually accepts.
  (async () => {
    try {
      await chrome.downloads.cancel(item.id);
      console.log(
        '[DropLink] original browser download cancelled:',
        item.id
      );
    } catch (error) {
      console.warn(
        '[DropLink] could not cancel original download:',
        error
      );
    }

    // Remove the cancelled download record.
    chrome.downloads.erase({ id: item.id }).catch(() => {});

    // Allow filename determination to continue only after
    // the cancellation request has completed.
    suggest();
  })();
});
