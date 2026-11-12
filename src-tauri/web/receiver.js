'use strict';
const $ = (id) => document.getElementById(id);
const state = {
  authenticated: false,
  items: [],
  transfers: [],
  lastFiles: '',
  wake: null,
  wakeWanted: false,
  direct: new Map(),
  confirming: null,
};
const selectedFile = new URLSearchParams(location.search).get('file');
const fmt = (bytes) => {
  if (!bytes) return '0 B';
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  const i = Math.min(4, Math.floor(Math.log(bytes) / Math.log(1000)));
  return `${(bytes / 1000 ** i).toFixed(i > 1 ? 1 : 0)} ${units[i]}`;
};
const element = (tag, className, text) => {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text != null) node.textContent = text;
  return node;
};
let toastTimeout;
function toast(message) {
  $('toast').textContent = message;
  $('toast').hidden = false;
  clearTimeout(toastTimeout);
  toastTimeout = setTimeout(() => {
    $('toast').hidden = true;
  }, 6000);
}
async function api(url, options = {}) {
  const response = await fetch(url, { credentials: 'same-origin', cache: 'no-store', ...options });
  const data = await response.json().catch(() => ({}));
  if (!response.ok) {
    if (response.status === 401 && url !== '/api/auth') lock();
    throw new Error(data.error || `Request failed (${response.status})`);
  }
  return data;
}
function lock() {
  state.authenticated = false;
  $('locked').hidden = false;
  $('unlocked').hidden = true;
  $('pin').value = '';
  releaseWake();
}
async function unlock(pin) {
  $('unlock').disabled = true;
  $('auth-error').textContent = '';
  try {
    await api('/api/auth', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ pin }),
    });
    $('pin').value = '';
    await loadFiles();
  } catch (error) {
    $('auth-error').textContent = error.message;
  } finally {
    $('unlock').disabled = false;
  }
}
async function loadFiles() {
  const data = await api('/api/files');
  state.authenticated = true;
  $('locked').hidden = true;
  $('unlocked').hidden = false;
  const signature = JSON.stringify(data.items);
  if (signature !== state.lastFiles) {
    state.lastFiles = signature;
    state.items = data.items;
    renderFiles();
  }
}
function renderFiles() {
  $('file-summary').textContent =
    `${state.items.length} shared ${state.items.length === 1 ? 'item' : 'items'} · ${fmt(state.items.reduce((sum, item) => sum + item.size, 0))} · Direct from the host’s device`;
  $('download-all').disabled = state.items.length === 0;
  const nodes = state.items.map((item) => {
    const card = element('article', 'file');
    if (item.id === selectedFile) {
      card.classList.add('selected-file');
      card.setAttribute('aria-label', `Shared with you: ${item.name}`);
    }
    const top = element('div', 'file-top');
    const icon = element(
      'div',
      'file-icon',
      item.isDirectory
        ? '▤'
        : item.mime.startsWith('video/')
          ? '▷'
          : item.mime.startsWith('image/')
            ? '▧'
            : item.mime.startsWith('audio/')
              ? '♫'
              : '↗',
    );
    const info = element('div', 'file-info');
    info.append(
      element('h2', '', item.name),
      element(
        'p',
        '',
        `${fmt(item.size)}${item.isDirectory ? ` · ${item.fileCount} files · ZIP on download` : ` · ${item.name.split('.').pop().toUpperCase()} file`}`,
      ),
    );
    top.append(icon, info);
    card.append(top);
    const actions = element('div', 'file-buttons');
    if (
      !item.isDirectory &&
      /^(video|audio|image)\//.test(item.mime) &&
      item.mime !== 'image/svg+xml'
    ) {
      const button = element('button', 'subtle', '▷ Preview');
      button.setAttribute('aria-label', `Preview ${item.name}`);
      button.addEventListener('click', () => preview(item));
      actions.append(button);
    }
    const download = element('button', 'primary', '↓ Download');
    download.setAttribute('aria-label', `Download ${item.name}`);
    download.addEventListener('click', () =>
      downloadFile(`/api/download/${item.id}`, item.isDirectory ? `${item.name}.zip` : item.name),
    );
    actions.append(download);
    card.append(actions);
    if (item.deleteAfter)
      card.append(
        element('p', 'delete-note', 'Host requests confirmation after you save this file.'),
      );
    return card;
  });
  if (!nodes.length)
    nodes.push(
      element(
        'div',
        'empty',
        'Nothing shared yet. Files will appear here when your host adds them.',
      ),
    );
  $('files').replaceChildren(...nodes);
}
async function downloadFile(url, name) {
  if (typeof window.showSaveFilePicker !== 'function' || !window.isSecureContext) {
    const link = element('a');
    link.href = url;
    link.download = name;
    document.body.append(link);
    link.click();
    link.remove();
    toast('Download started. Your browser handles saving and resume.');
    return;
  }
  let writable, controller, transferId;
  try {
    const handle = await window.showSaveFilePicker({ suggestedName: name });
    controller = new AbortController();
    const response = await fetch(url, {
      credentials: 'same-origin',
      cache: 'no-store',
      signal: controller.signal,
    });
    if (!response.ok || !response.body)
      throw new Error(
        (await response.json().catch(() => ({}))).error || 'Could not start this download.',
      );
    transferId = response.headers.get('x-ufs-transfer-id');
    writable = await handle.createWritable();
    const reader = response.body.getReader();
    state.direct.set(transferId, {
      name,
      bytes: 0,
      total: Number(response.headers.get('content-length')) || null,
      controller,
    });
    await syncWake();
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      await writable.write(value);
      const progress = state.direct.get(transferId);
      if (progress) progress.bytes += value.byteLength;
    }
    await writable.close();
    writable = null;
    // File System Access has confirmed the complete file was written to the receiver.
    let confirmed = false;
    for (let attempt = 0; attempt < 10 && !confirmed; attempt++) {
      try {
        await api(`/api/ack/${transferId}`, { method: 'POST' });
        confirmed = true;
      } catch {
        await new Promise((resolve) => setTimeout(resolve, 200));
      }
    }
    toast(
      confirmed
        ? `${name} saved to your device.`
        : 'File saved. Confirm it below if the host requests a receipt.',
    );
  } catch (error) {
    if (controller) controller.abort();
    if (writable) await writable.abort().catch(() => {});
    if (error.name !== 'AbortError') toast(error.message || 'Download failed. Please try again.');
  } finally {
    if (transferId) state.direct.delete(transferId);
    await syncWake();
  }
}
function preview(item) {
  $('preview-name').textContent = item.name;
  const kind = item.mime.startsWith('video/')
    ? 'video'
    : item.mime.startsWith('audio/')
      ? 'audio'
      : 'img';
  const player = element(kind);
  player.src = `/api/preview/${item.id}`;
  if (kind !== 'img') {
    player.controls = true;
    player.preload = 'metadata';
    player.setAttribute('playsinline', '');
  } else player.alt = item.name;
  $('preview-content').replaceChildren(player);
  $('preview').showModal();
}
function stopPreview() {
  for (const media of $('preview-content').querySelectorAll('video,audio')) {
    media.pause();
    media.removeAttribute('src');
    media.load();
  }
  $('preview-content').replaceChildren();
}
function renderActivity() {
  const transfers = state.transfers.filter((t) => !t.preview).slice(0, 40);
  $('activity-section').hidden = transfers.length === 0;
  $('activity').replaceChildren(
    ...transfers.map((t) => {
      const direct = state.direct.get(t.id),
        bytes = direct ? direct.bytes : t.bytes;
      const node = element('article', 'transfer');
      const line = element('div', 'transfer-line');
      line.append(
        element('span', '', t.name),
        element(
          'span',
          `status-${t.status}`,
          t.status === 'completed'
            ? direct
              ? 'Saving…'
              : t.confirmed
                ? 'Saved ✓'
                : 'Sent ✓'
            : t.status === 'active'
              ? 'Sending…'
              : t.status,
        ),
      );
      const meta = element('div', 'transfer-meta');
      meta.append(
        element('span', '', `${fmt(bytes)}${t.total ? ` / ${fmt(t.total)}` : ' · ZIP stream'}`),
        element(
          'span',
          '',
          t.status === 'active' && t.speedBps
            ? `${fmt(t.speedBps)}/s${t.etaSeconds ? ` · ${t.etaSeconds}s left` : ''}`
            : '',
        ),
      );
      const progress = element('progress');
      progress.max = t.total || 1;
      if (t.total || t.status !== 'active')
        progress.value = t.status === 'completed' ? progress.max : Math.min(bytes, progress.max);
      node.append(line, progress, meta);
      if (direct) {
        const cancel = element('button', 'subtle', 'Cancel');
        cancel.addEventListener('click', () => direct.controller.abort());
        node.append(cancel);
      }
      if (t.requiresConfirmation && !direct) {
        const confirm = element('button', 'subtle', 'I saved this download →');
        confirm.addEventListener('click', () => {
          state.confirming = t.id;
          $('confirm-text').textContent =
            `Check your browser’s Downloads and make sure “${t.name}” is completely saved before continuing.`;
          $('confirm').showModal();
        });
        node.append(confirm);
      }
      return node;
    }),
  );
}
async function releaseWake() {
  if (state.wake) {
    const wake = state.wake;
    state.wake = null;
    await wake.release().catch(() => {});
  }
}
async function syncWake() {
  const active = state.direct.size > 0 || state.transfers.some((t) => t.status === 'active');
  if (!state.wakeWanted || !active || document.visibilityState !== 'visible') {
    await releaseWake();
    return;
  }
  if (!state.wake && navigator.wakeLock) {
    try {
      state.wake = await navigator.wakeLock.request('screen');
      state.wake.addEventListener('release', () => {
        state.wake = null;
      });
      $('wake-note').textContent = 'Your screen stays awake during this transfer.';
    } catch {
      $('wake-note').textContent =
        'Your browser could not keep the screen awake. Keep this page visible during downloads.';
    }
  }
}
$('unlock-form').addEventListener('submit', (event) => {
  event.preventDefault();
  unlock($('pin').value);
});
$('logout').addEventListener('click', async () => {
  try {
    await api('/api/logout', { method: 'POST' });
    lock();
  } catch (error) {
    toast(error.message);
  }
});
$('download-all').addEventListener('click', () =>
  downloadFile('/api/download/all', 'Ultimate File Shipper.zip'),
);
$('close-preview').addEventListener('click', () => $('preview').close());
$('preview').addEventListener('close', stopPreview);
$('confirm-cancel').addEventListener('click', () => $('confirm').close());
$('confirm-saved').addEventListener('click', async () => {
  $('confirm-saved').disabled = true;
  try {
    const result = await api(`/api/ack/${state.confirming}`, { method: 'POST' });
    $('confirm').close();
    toast(result.message);
    await loadFiles();
  } catch (error) {
    toast(error.message);
  } finally {
    $('confirm-saved').disabled = false;
  }
});
$('wake-toggle').addEventListener('change', async (event) => {
  state.wakeWanted = event.target.checked;
  await syncWake();
});
document.addEventListener('visibilitychange', syncWake);
if (!('wakeLock' in navigator) || !window.isSecureContext) {
  $('wake-toggle').disabled = true;
  $('wake-note').textContent = 'Screen wake lock is available in supported browsers over HTTPS.';
}
async function poll() {
  if (!state.authenticated) return;
  try {
    const data = await api('/api/activity');
    state.transfers = data.transfers;
    renderActivity();
    await syncWake();
    await loadFiles();
  } catch (error) {
    if (state.authenticated) $('wake-note').textContent = 'Waiting for the host to reconnect…';
  }
}
// Fragment credentials never enter request URLs, access logs, or referrers.
const fragmentPin = new URLSearchParams(location.hash.slice(1)).get('pin');
if (location.hash) history.replaceState(null, '', location.pathname + location.search);
if (fragmentPin) unlock(fragmentPin);
else loadFiles().catch(() => lock());
setInterval(poll, 1500);
