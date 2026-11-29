const BRIDGE = 'http://127.0.0.1:47654';
const PING_TIMEOUT_MS = 2000;
const SEND_TIMEOUT_MS = 12000;

const els = {
  status:  document.getElementById('status'),
  url:     document.getElementById('url'),
  send:    document.getElementById('send'),
  current: document.getElementById('current'),
  message: document.getElementById('message'),
};

function setStatus(connected) {
  els.status.classList.remove('unknown');
  els.status.classList.toggle('connected', connected);
  els.status.classList.toggle('disconnected', !connected);
  els.status.title = connected ? 'DropLink is running' : 'DropLink is not running';
}

function showMessage(text, kind) {
  els.message.textContent = text;
  els.message.className = 'message ' + (kind || 'info');
}
function clearMessage() {
  els.message.textContent = '';
  els.message.className = 'message';
}
function isValidHttpUrl(value) {
  try {
    const u = new URL(value);
    return u.protocol === 'http:' || u.protocol === 'https:';
  } catch { return false; }
}

async function ping() {
  const ctrl = new AbortController();
  const timer = setTimeout(() => ctrl.abort(), PING_TIMEOUT_MS);
  try {
    const r = await fetch(BRIDGE + '/ping', { cache: 'no-store', signal: ctrl.signal });
    if (!r.ok) return false;
    const data = await r.json();
    return data && data.ok === true && data.app === 'DropLink';
  } catch { return false; }
  finally { clearTimeout(timer); }
}

async function sendUrl(url) {
  const ctrl = new AbortController();
  const timer = setTimeout(() => ctrl.abort(), SEND_TIMEOUT_MS);
  try {
    const r = await fetch(BRIDGE + '/download', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ url }),
      signal: ctrl.signal,
    });
    let data = null;
    try { data = await r.json(); } catch {}
    if (!r.ok || !data || data.ok !== true) {
      const reason = (data && data.error) ? data.error : ('Server responded ' + r.status);
      return { ok: false, error: reason };
    }
    return { ok: true };
  } catch (e) {
    if (e.name === 'AbortError') return { ok: false, error: 'DropLink did not respond in time.' };
    return { ok: false, error: 'Could not reach DropLink. Is the desktop app running?' };
  } finally { clearTimeout(timer); }
}

async function handleSend() {
  clearMessage();
  const url = els.url.value.trim();
  if (!url) { showMessage('Enter a URL first.', 'error'); return; }
  if (!isValidHttpUrl(url)) { showMessage('Only http:// and https:// URLs are supported.', 'error'); return; }

  els.send.disabled = true;
  els.send.textContent = 'Sending…';

  const connected = await ping();
  setStatus(connected);
  if (!connected) {
    showMessage('DropLink is not running. Start the desktop app and try again.', 'error');
    els.send.disabled = false;
    els.send.textContent = 'Send to DropLink';
    return;
  }

  const result = await sendUrl(url);
  els.send.disabled = false;
  els.send.textContent = 'Send to DropLink';

  if (result.ok) showMessage('Sent to DropLink. The download has started.', 'success');
  else showMessage(result.error, 'error');
}

async function handleCurrentPage() {
  clearMessage();
  try {
    const tabs = await chrome.tabs.query({ active: true, currentWindow: true });
    const tab = tabs && tabs[0];
    if (!tab || !tab.url) { showMessage('Could not read the current tab URL.', 'error'); return; }
    if (!isValidHttpUrl(tab.url)) { showMessage('This page is not an http/https URL.', 'error'); return; }
    els.url.value = tab.url;
    showMessage('Current page URL loaded. Click Send to DropLink.', 'info');
  } catch {
    showMessage('Could not read the current tab.', 'error');
  }
}

els.send.addEventListener('click', handleSend);
els.current.addEventListener('click', handleCurrentPage);
els.url.addEventListener('keydown', (e) => { if (e.key === 'Enter') handleSend(); });

ping().then(setStatus);