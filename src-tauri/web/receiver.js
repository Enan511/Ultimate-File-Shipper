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
  taps: new Map(),
  rows: new Map(),
  seen: new Set(),
  polling: false,
  library: { version: null, roots: [], movies: [] },
  libraryAt: 0,
  view: null,
  path: [],
  shown: 0,
  watching: null,
  playing: null,
};
const PAGE = 60;
const byName = new Intl.Collator(undefined, { numeric: true, sensitivity: 'base' });
const reducedMotion = matchMedia('(prefers-reduced-motion: reduce)');
const coarsePointer = matchMedia('(pointer: coarse)');
const pause = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const buzz = (pattern) => {
  if (!reducedMotion.matches) navigator.vibrate?.(pattern);
};
// Restart a one-shot CSS animation, even if it is still playing.
function play(node, name) {
  node.classList.remove(name);
  void node.offsetWidth;
  node.classList.add(name);
}
// crypto.randomUUID needs HTTPS, and LAN sharing uses plain HTTP.
function requestId() {
  const bytes = crypto.getRandomValues(new Uint8Array(16));
  bytes[6] = (bytes[6] & 0x0f) | 0x40;
  bytes[8] = (bytes[8] & 0x3f) | 0x80;
  const hex = [...bytes].map((byte) => byte.toString(16).padStart(2, '0')).join('');
  return hex.replace(/^(.{8})(.{4})(.{4})(.{4})(.{12})$/, '$1-$2-$3-$4-$5');
}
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
  const node = $('toast');
  node.textContent = message;
  node.hidden = false;
  node.classList.remove('leaving');
  play(node, 'entering');
  clearTimeout(toastTimeout);
  toastTimeout = setTimeout(() => {
    node.classList.add('leaving');
    toastTimeout = setTimeout(() => {
      node.hidden = true;
    }, 200);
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
  // Versions restart with the host, so an old one must not hide a new library.
  state.library = { version: null, roots: [], movies: [] };
  state.libraryAt = 0;
  for (const id of ['player', 'preview']) if ($(id).open) $(id).close();
  releaseWake();
}
async function unlock(pin) {
  $('unlock').disabled = true;
  $('unlock').classList.add('busy');
  $('auth-error').textContent = '';
  try {
    await api('/api/auth', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ pin }),
    });
    $('pin').value = '';
    $('locked').classList.add('opening');
    buzz(12);
    if (!reducedMotion.matches) await pause(420);
    await loadFiles();
  } catch (error) {
    $('auth-error').textContent = error.message;
    play($('unlock-form'), 'shake');
    buzz([20, 50, 20]);
  } finally {
    $('locked').classList.remove('opening');
    $('unlock').classList.remove('busy');
    $('unlock').disabled = false;
  }
}
async function loadFiles() {
  const data = await api('/api/files');
  await loadLibrary();
  state.authenticated = true;
  $('locked').hidden = true;
  $('unlocked').hidden = false;
  // Folder cards also depend on which videos the library has found.
  const signature = JSON.stringify([data.items, state.library.version]);
  if (signature !== state.lastFiles) {
    state.lastFiles = signature;
    state.items = data.items;
    renderFiles();
  }
  renderViews();
}
async function loadLibrary() {
  if (Date.now() - state.libraryAt < 5000) return;
  const { version } = state.library;
  const data = await api(`/api/library${version === null ? '' : `?version=${version}`}`);
  state.libraryAt = Date.now();
  if (!data.movies) return;
  const roots = new Map(data.roots.map((root) => [root.id, root.name]));
  state.library = {
    version: data.version,
    roots: data.roots,
    movies: data.movies
      .map((movie) => {
        const dot = movie.name.lastIndexOf('.');
        const folders = movie.folder.split('/').filter(Boolean);
        const place = [roots.get(movie.root), ...folders];
        return {
          ...movie,
          title: dot > 0 ? movie.name.slice(0, dot) : movie.name,
          type: dot > 0 ? movie.name.slice(dot + 1).toUpperCase() : 'VIDEO',
          path: [movie.root, ...folders],
          place: place.join(' › '),
          text: `${movie.name} ${place.join(' ')}`.toLowerCase(),
        };
      })
      .sort((a, b) => byName.compare(a.title, b.title) || byName.compare(a.place, b.place)),
  };
  renderMovies(true);
}
function renderViews() {
  const library = state.library.roots.length > 0;
  $('views').hidden = !library;
  $('movie-count').textContent = state.library.movies.length;
  $('file-count').textContent = state.items.length;
  const view = !library
    ? 'files'
    : state.view || (selectedFile && state.items.length ? 'files' : 'movies');
  $('movies-view').hidden = view !== 'movies';
  $('files-view').hidden = view !== 'files';
  for (const button of $('views').children)
    button.setAttribute('aria-pressed', String(button.dataset.view === view));
  const list = view === 'movies' ? state.library.movies : state.items;
  const noun = view === 'movies' ? 'movie' : 'shared item';
  $('file-summary').textContent =
    `${list.length} ${noun}${list.length === 1 ? '' : 's'} · ${fmt(list.reduce((sum, item) => sum + item.size, 0))} · Direct from the host’s device`;
}
// Where the visitor is: a library folder id followed by folder names.
function currentPath() {
  const { roots, movies } = state.library;
  // One library folder needs no extra step to open it.
  const path = state.path.length || roots.length !== 1 ? [...state.path] : [roots[0].id];
  while (path.length && !movies.some((movie) => within(movie, path))) path.pop();
  return path;
}
const within = (movie, path) => path.every((part, index) => movie.path[index] === part);
function openFolder(path) {
  state.path = path;
  $('movie-search').value = '';
  // The browser's back button returns to the folder above.
  history.pushState({ path }, '');
  renderMovies();
  $('views').scrollIntoView({ block: 'start' });
}
// A library update keeps the list as long as it was, so it never jumps while scrolling.
function renderMovies(keep = false) {
  const words = $('movie-search').value.toLowerCase().split(/\s+/).filter(Boolean);
  const sort = $('movie-sort').value;
  const path = currentPath();
  let found = state.library.movies.filter(
    (movie) => within(movie, path) && words.every((word) => movie.text.includes(word)),
  );
  if (sort === 'new') found.sort((a, b) => b.modified - a.modified);
  if (sort === 'size') found.sort((a, b) => b.size - a.size);
  // Searching or sorting looks through every folder below this one.
  if (!words.length && sort === 'name') found = byFolder(found, path);
  state.shown = keep ? Math.max(state.shown, PAGE) : PAGE;
  state.found = found;
  $('movies').replaceChildren(...found.slice(0, state.shown).map(entryCard));
  if (!found.length)
    $('movies').append(
      element(
        'div',
        'empty',
        state.library.movies.length
          ? 'No movies match your search.'
          : 'No movies found yet. Videos in the host’s folders will appear here.',
      ),
    );
  $('movies-more').hidden = found.length <= state.shown;
  renderPath(path);
  renderButtons();
}
function byFolder(movies, path) {
  const folders = new Map();
  const loose = [];
  for (const movie of movies) {
    const name = movie.path[path.length];
    if (name === undefined) loose.push(movie);
    else if (folders.has(name)) folders.get(name).push(movie);
    else folders.set(name, [movie]);
  }
  const groups = [];
  for (const [name, inside] of folders) {
    // A folder around a single film would only be an extra tap.
    if (inside.length === 1) loose.push(inside[0]);
    else
      groups.push({
        target: [...path, name],
        name: folderName(name, path.length),
        count: inside.length,
        size: inside.reduce((sum, movie) => sum + movie.size, 0),
      });
  }
  groups.sort((a, b) => byName.compare(a.name, b.name));
  loose.sort((a, b) => byName.compare(a.title, b.title));
  return [...groups, ...loose];
}
const folderName = (part, depth) =>
  depth ? part : state.library.roots.find((root) => root.id === part)?.name || 'Movies';
function renderPath(path) {
  const top = state.library.roots.length === 1 ? 1 : 0;
  const nav = $('movie-path');
  nav.hidden = path.length <= top;
  if (nav.hidden) return nav.replaceChildren();
  const steps = path.map((part, index) => [folderName(part, index), path.slice(0, index + 1)]);
  if (!top) steps.unshift(['All folders', []]);
  nav.replaceChildren(
    ...steps.flatMap(([name, target], index) => {
      if (index === steps.length - 1) {
        const here = element('span', '', name);
        here.setAttribute('aria-current', 'page');
        return [here];
      }
      const button = element('button', '', name);
      button.type = 'button';
      button.addEventListener('click', () => openFolder(target));
      return [button, element('i', '', '›')];
    }),
  );
}
const entryCard = (entry) => (entry.target ? folderCard(entry) : movieCard(entry));
function folderCard(entry) {
  const card = element('button', 'folder-card');
  card.type = 'button';
  const info = element('span', 'file-info');
  info.append(
    element('strong', '', entry.name),
    element('span', '', `${entry.count} videos · ${fmt(entry.size)}`),
  );
  card.append(element('span', 'file-icon', '▤'), info, element('span', 'folder-open', '›'));
  card.setAttribute('aria-label', `Open ${entry.name}, ${entry.count} videos`);
  card.addEventListener('click', () => openFolder(entry.target));
  return card;
}
function movieCard(movie) {
  const card = element('article', 'file movie');
  const body = element('div', 'file-body');
  const top = element('div', 'file-top');
  const info = element('div', 'file-info');
  info.append(
    element('h2', '', movie.title),
    element('p', '', `${fmt(movie.size)} · ${movie.type}`),
    element('p', 'place', movie.place),
  );
  top.append(element('div', 'file-icon', '▷'), info);
  const actions = element('div', 'file-buttons');
  const stream = element('button', 'subtle', '▷ Stream');
  stream.setAttribute('aria-label', `Stream ${movie.title}`);
  stream.addEventListener('click', () => watch(movie));
  const start = () => downloadFile(`/api/download/${movie.id}`, movie.name, movie.id);
  const download = element('button', 'primary download');
  download.dataset.key = movie.id;
  dressButton(download, 'Download');
  download.setAttribute('aria-label', `Download ${movie.title}`);
  download.addEventListener('click', start);
  const app = element('button', 'subtle', '↗ Play in app');
  app.setAttribute('aria-label', `Play ${movie.title} in another app`);
  app.addEventListener('click', () => openPlayer(movie));
  actions.append(stream, app, download);
  body.append(top, actions);
  card.append(swipeLane(), body);
  swipeToDownload(card, body, start);
  return card;
}
function swipeLane() {
  const lane = element('div', 'swipe-lane');
  lane.setAttribute('aria-hidden', 'true');
  lane.append(element('span', 'swipe-arrow', '↓'), element('span', 'swipe-text'));
  return lane;
}
function renderFiles() {
  let entering = 0;
  const nodes = state.items.map((item) => {
    const card = element('article', 'file');
    const body = element('div', 'file-body');
    if (!state.seen.has(item.id)) {
      state.seen.add(item.id);
      card.classList.add('enter');
      card.style.animationDelay = `${Math.min(entering++, 8) * 55}ms`;
    }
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
    body.append(top);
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
    const videos = state.library.movies.some((movie) => movie.root === item.library);
    if (videos) {
      const button = element('button', 'subtle', '▷ Open videos');
      button.setAttribute('aria-label', `Open videos in ${item.name}`);
      button.addEventListener('click', () => {
        state.view = 'movies';
        renderViews();
        openFolder([item.library]);
      });
      actions.append(button);
    }
    const start = () =>
      downloadFile(
        `/api/download/${item.id}`,
        item.isDirectory ? `${item.name}.zip` : item.name,
        item.id,
      );
    const download = element('button', 'primary download');
    download.dataset.key = item.id;
    dressButton(download, videos ? 'Download ZIP' : 'Download');
    download.setAttribute('aria-label', `Download ${item.name}`);
    download.addEventListener('click', start);
    actions.append(download);
    body.append(actions);
    if (item.deleteAfter)
      body.append(
        element('p', 'delete-note', 'Host requests confirmation after you save this file.'),
      );
    card.append(swipeLane(), body);
    swipeToDownload(card, body, start);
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
  $('swipe-hint').hidden = !state.items.length || state.swiped === true;
  if (state.items.length && !state.nudged && coarsePointer.matches) {
    state.nudged = true;
    nodes[0].classList.add('nudge');
  }
  renderButtons();
}
function dressButton(button, label) {
  button.dataset.label = label;
  button.dataset.phase = 'idle';
  button.replaceChildren(
    element('span', 'fill'),
    element('span', 'button-icon', '↓'),
    element('span', 'button-label', label),
  );
}
// Each download button mirrors the transfer that its last tap started.
function renderButtons() {
  for (const button of document.querySelectorAll('button.download')) {
    const tap = state.taps.get(button.dataset.key);
    const transfer =
      tap && state.transfers.find((t) => (tap.id ? t.id === tap.id : t.request === tap.request));
    let phase = 'idle',
      ratio = 0,
      label = button.dataset.label,
      icon = '↓';
    if (tap && !transfer) {
      if (Date.now() - tap.at < 20000) {
        phase = 'starting';
        label = 'Starting…';
      } else state.taps.delete(button.dataset.key);
    } else if (transfer?.status === 'active') {
      phase = 'active';
      const bytes = state.direct.get(transfer.id)?.bytes ?? transfer.bytes;
      ratio = transfer.total ? Math.min(bytes / transfer.total, 1) : 1;
      label = transfer.total ? `Sending ${Math.floor(ratio * 100)}%` : `Sending · ${fmt(bytes)}`;
      if (!transfer.total) phase = 'streaming';
    } else if (transfer?.status === 'completed') {
      tap.doneAt ??= Date.now();
      if (Date.now() - tap.doneAt < 5000) {
        phase = 'done';
        ratio = 1;
        label = 'Sent';
        icon = '✓';
      } else state.taps.delete(button.dataset.key);
    } else if (transfer) {
      phase = 'stopped';
      label = 'Try again';
      icon = '↻';
    }
    const changed = button.dataset.phase !== phase;
    button.dataset.phase = phase;
    button.querySelector('.fill').style.transform = `scaleX(${ratio})`;
    button.querySelector('.button-label').textContent = label;
    if (changed) {
      const glyph = button.querySelector('.button-icon');
      glyph.textContent = icon;
      play(glyph, 'pop');
      const card = button.closest('.file');
      if (phase === 'done') {
        buzz([12, 40, 18]);
        if (card) play(card, 'delivered');
      }
    }
  }
  $('download-all').disabled = state.items.length === 0;
}
// Follow the finger, arm past the threshold, and start on release.
function swipeToDownload(card, body, start) {
  const threshold = 96;
  let origin = null,
    swiping = false,
    armed = false,
    suppressClick = 0;
  const text = card.querySelector('.swipe-text');
  const settle = () => {
    origin = null;
    swiping = armed = false;
    card.classList.remove('swiping', 'armed');
    body.style.transform = '';
  };
  body.addEventListener('pointerdown', (event) => {
    if (event.pointerType === 'mouse' || !event.isPrimary) return;
    origin = { x: event.clientX, y: event.clientY };
  });
  body.addEventListener('pointermove', (event) => {
    if (!origin || !event.isPrimary) return;
    const dx = event.clientX - origin.x,
      dy = event.clientY - origin.y;
    if (!swiping) {
      if (dx < 12 || dx < Math.abs(dy) * 1.4) return;
      swiping = true;
      body.setPointerCapture(event.pointerId);
      card.classList.remove('nudge', 'enter');
      card.classList.add('swiping');
    }
    const pull = Math.max(0, dx - 12);
    const offset = pull < threshold ? pull : threshold + (pull - threshold) * 0.22;
    body.style.transform = `translateX(${offset}px)`;
    const now = pull >= threshold;
    if (now !== armed) {
      armed = now;
      card.classList.toggle('armed', armed);
      if (armed) buzz(14);
    }
    text.textContent = armed ? 'Release' : 'Download';
  });
  body.addEventListener('pointerup', () => {
    const go = swiping && armed;
    if (swiping) suppressClick = Date.now() + 400;
    settle();
    if (go) {
      state.swiped = true;
      $('swipe-hint').hidden = true;
      start();
    }
  });
  body.addEventListener('pointercancel', settle);
  body.addEventListener(
    'click',
    (event) => {
      if (Date.now() < suppressClick) {
        event.preventDefault();
        event.stopPropagation();
      }
    },
    true,
  );
}
async function downloadFile(url, name, key) {
  const tap = state.taps.get(key);
  const phase = document.querySelector(`button.download[data-key="${key}"]`)?.dataset.phase;
  if (tap && (phase === 'starting' || phase === 'active' || phase === 'streaming')) {
    // An accidental double tap must not start the same file twice.
    const now = Date.now();
    if (phase === 'starting' || !tap.warnedAt || now - tap.warnedAt > 6000) {
      if (phase !== 'starting') tap.warnedAt = now;
      toast(
        phase === 'starting'
          ? 'Starting your download…'
          : 'Already on its way. Tap again to start over.',
      );
      return;
    }
  }
  if (typeof window.showSaveFilePicker !== 'function' || !window.isSecureContext) {
    // The browser may split this into several requests. The id keeps them together.
    const request = requestId();
    state.taps.set(key, { request, at: Date.now() });
    renderButtons();
    const link = element('a');
    link.href = `${url}?request=${request}`;
    link.download = name;
    document.body.append(link);
    link.click();
    link.remove();
    toast('Download started. Your browser handles saving and resume.');
    for (const delay of [350, 900]) setTimeout(poll, delay);
    return;
  }
  let writable, controller, transferId;
  try {
    const handle = await window.showSaveFilePicker({ suggestedName: name });
    state.taps.set(key, { at: Date.now() });
    renderButtons();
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
    state.taps.set(key, { id: transferId, at: Date.now() });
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
    if (controller) state.taps.delete(key);
    if (error.name !== 'AbortError') toast(error.message || 'Download failed. Please try again.');
  } finally {
    if (transferId) state.direct.delete(transferId);
    renderButtons();
    await syncWake();
  }
}
function watch(movie) {
  state.watching = movie;
  $('external').hidden = false;
  $('external-text').textContent =
    'No picture or no sound? This browser may not support the format. Players such as VLC handle almost everything.';
  // Seeking opens new requests. The id lets the host show them as one viewing.
  preview({
    name: movie.title,
    mime: 'video/',
    url: `/api/preview/${movie.id}?request=${requestId()}`,
    failed: 'This browser can’t play this movie. Play it in another app or download it.',
  });
}
// The ways this device can hand a link to a video player.
function playerApps(movie, url, playlist) {
  const agent = navigator.userAgent;
  if (/android/i.test(agent)) {
    const store = 'https://play.google.com/store/apps/details?id=org.videolan.vlc';
    // Without a package name, Android uses the default player or asks which one to use.
    return {
      apps: [
        {
          label: 'Open in video player',
          href: `intent://${url.host}${url.pathname}#Intent;action=android.intent.action.VIEW;scheme=${url.protocol.slice(0, -1)};type=video/*;S.title=${encodeURIComponent(movie.title)};S.browser_fallback_url=${encodeURIComponent(store)};end`,
        },
      ],
      note: 'Android opens your default video player, or lets you choose one.',
    };
  }
  if (
    /iphone|ipad|ipod/i.test(agent) ||
    (/macintosh/i.test(agent) && navigator.maxTouchPoints > 1)
  ) {
    const target = encodeURIComponent(url.href);
    return {
      apps: [
        {
          label: 'Open in VLC',
          href: `vlc-x-callback://x-callback-url/stream?url=${target}`,
        },
        { label: 'Open in Infuse', href: `infuse://x-callback-url/play?url=${target}` },
      ],
      note: 'iPhone and iPad have no default video player, so pick an app you have installed. For any other player, copy the link.',
    };
  }
  return {
    apps: [{ label: 'Open in video player', href: playlist, download: true }],
    note: 'This downloads a small playlist file. Open it to start the movie in the player your computer uses for playlists.',
  };
}
async function openPlayer(movie) {
  for (const media of $('preview-content').querySelectorAll('video')) media.pause();
  $('player-movie').textContent = movie.title;
  $('player-link').value = '';
  $('player-note').textContent = 'Creating a link…';
  $('player-error').textContent = '';
  $('copy-link').textContent = 'Copy link';
  $('copy-link').disabled = true;
  $('player-apps').replaceChildren();
  state.playing = movie;
  $('player').showModal();
  try {
    const link = await api(`/api/library/${movie.id}/link`, { method: 'POST' });
    // Another movie may have been opened while this link was on its way.
    if (state.playing !== movie) return;
    const url = new URL(link.url, location.href);
    const { apps, note } = playerApps(movie, url, link.playlist);
    $('player-link').value = url.href;
    $('player-note').textContent = note;
    $('copy-link').disabled = false;
    $('player-apps').replaceChildren(
      ...apps.map(({ label, href, download }) => {
        const app = element('a', 'primary', label);
        app.href = href;
        if (download) app.download = '';
        return app;
      }),
    );
  } catch (error) {
    if (state.playing !== movie) return;
    $('player-note').textContent = '';
    $('player-error').textContent = error.message;
  }
}
async function copyLink() {
  const field = $('player-link');
  let copied = false;
  // The clipboard API needs HTTPS, and LAN sharing uses plain HTTP.
  if (window.isSecureContext && navigator.clipboard)
    copied = await navigator.clipboard.writeText(field.value).then(
      () => true,
      () => false,
    );
  if (!copied) {
    field.focus();
    field.setSelectionRange(0, field.value.length);
    copied = document.execCommand('copy');
  }
  $('copy-link').textContent = copied ? 'Copied ✓' : 'Copy link';
  $('player-error').textContent = copied ? '' : 'Press and hold the link to copy it.';
}
function preview(item) {
  $('preview-name').textContent = item.name;
  const kind = item.mime.startsWith('video/')
    ? 'video'
    : item.mime.startsWith('audio/')
      ? 'audio'
      : 'img';
  const player = element(kind);
  player.src = item.url || `/api/preview/${item.id}`;
  if (kind !== 'img') {
    player.controls = true;
    player.preload = 'metadata';
    player.setAttribute('playsinline', '');
  } else player.alt = item.name;
  const content = $('preview-content');
  content.classList.add('loading');
  player.addEventListener(kind === 'img' ? 'load' : 'loadedmetadata', () =>
    content.classList.remove('loading'),
  );
  player.addEventListener('error', () => {
    if (!player.isConnected || !$('preview').open) return;
    content.classList.remove('loading');
    content.replaceChildren(
      element('p', 'preview-error', item.failed || 'This preview could not be loaded.'),
    );
  });
  content.replaceChildren(player);
  $('preview').showModal();
}
function stopPreview() {
  state.watching = null;
  $('external').hidden = true;
  for (const media of $('preview-content').querySelectorAll('video,audio')) {
    media.pause();
    media.removeAttribute('src');
    media.load();
  }
  $('preview-content').replaceChildren();
}
function createRow(t) {
  const node = element('article', 'transfer enter');
  const line = element('div', 'transfer-line');
  const row = {
    node,
    status: null,
    glyph: element('span', 'transfer-glyph'),
    label: element('span'),
    bar: element('div', 'bar'),
    fill: element('i'),
    size: element('span'),
    speed: element('span'),
    actions: element('div', 'transfer-actions'),
    action: '',
  };
  line.append(row.glyph, element('span', 'transfer-name', t.name), row.label);
  row.bar.setAttribute('role', 'progressbar');
  row.bar.setAttribute('aria-label', t.name);
  row.bar.append(row.fill);
  const meta = element('div', 'transfer-meta');
  meta.append(row.size, row.speed);
  node.append(line, row.bar, meta, row.actions);
  return row;
}
function updateRow(row, t) {
  const direct = state.direct.get(t.id),
    bytes = direct ? direct.bytes : t.bytes;
  if (row.status !== t.status) {
    row.status = t.status;
    row.node.dataset.status = t.status;
    row.label.className = `status-${t.status}`;
    row.glyph.textContent = { active: '↓', completed: '✓' }[t.status] || '✕';
    play(row.glyph, 'pop');
  }
  row.label.textContent =
    t.status === 'completed'
      ? direct
        ? 'Saving…'
        : t.confirmed
          ? 'Saved ✓'
          : 'Sent ✓'
      : t.status === 'active'
        ? 'Sending…'
        : t.status;
  const streaming = t.status === 'active' && !t.total;
  const ratio = t.status === 'completed' ? 1 : t.total ? Math.min(bytes / t.total, 1) : 0;
  row.bar.classList.toggle('streaming', streaming);
  row.fill.style.transform = streaming ? '' : `scaleX(${ratio})`;
  if (streaming) row.bar.removeAttribute('aria-valuenow');
  else row.bar.setAttribute('aria-valuenow', String(Math.round(ratio * 100)));
  row.size.textContent = `${fmt(bytes)}${t.total ? ` / ${fmt(t.total)}` : ' · ZIP stream'}`;
  row.speed.textContent =
    t.status === 'active' && t.speedBps
      ? `${fmt(t.speedBps)}/s${t.etaSeconds ? ` · ${t.etaSeconds}s left` : ''}`
      : '';
  // Buttons are only replaced when they change, so a poll never swallows a tap.
  const action = direct ? 'cancel' : t.requiresConfirmation ? 'confirm' : '';
  if (action === row.action) return;
  row.action = action;
  row.actions.replaceChildren();
  if (action === 'cancel') {
    const cancel = element('button', 'subtle', 'Cancel');
    cancel.addEventListener('click', () => direct.controller.abort());
    row.actions.append(cancel);
  } else if (action === 'confirm') {
    const confirm = element('button', 'subtle', 'I saved this download →');
    confirm.addEventListener('click', () => {
      state.confirming = t.id;
      $('confirm-text').textContent =
        `Check your browser’s Downloads and make sure “${t.name}” is completely saved before continuing.`;
      $('confirm').showModal();
    });
    row.actions.append(confirm);
  }
}
function renderActivity() {
  const transfers = state.transfers.filter((t) => !t.preview).slice(0, 40);
  $('activity-section').hidden = transfers.length === 0;
  const shown = new Set(transfers.map((t) => t.id));
  for (const [id, row] of state.rows) {
    if (shown.has(id)) continue;
    row.node.remove();
    state.rows.delete(id);
  }
  // Rows stay in place between polls, so bars glide instead of being redrawn.
  transfers.forEach((t, index) => {
    let row = state.rows.get(t.id);
    if (!row) state.rows.set(t.id, (row = createRow(t)));
    updateRow(row, t);
    const list = $('activity');
    if (list.children[index] !== row.node)
      list.insertBefore(row.node, list.children[index] || null);
  });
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
  downloadFile('/api/download/all', 'Ultimate File Shipper.zip', 'all'),
);
dressButton($('download-all'), 'Download all (.zip)');
$('download-all').classList.add('download');
$('download-all').dataset.key = 'all';
// Ripples grow from the exact point that was touched.
document.addEventListener('pointerdown', (event) => {
  const button = event.target.closest?.('button');
  if (!button || button.disabled || reducedMotion.matches) return;
  const box = button.getBoundingClientRect();
  const ripple = element('span', 'ripple');
  const size = Math.hypot(box.width, box.height) * 2;
  ripple.style.width = ripple.style.height = `${size}px`;
  ripple.style.left = `${event.clientX - box.left - size / 2}px`;
  ripple.style.top = `${event.clientY - box.top - size / 2}px`;
  ripple.addEventListener('animationend', () => ripple.remove());
  button.append(ripple);
});
// iOS only applies :active styles when the page listens for touches.
document.addEventListener('touchstart', () => {}, { passive: true });
// Pull the preview down to dismiss it.
{
  const dialog = $('preview');
  let startY = null;
  const release = () => {
    startY = null;
    dialog.classList.remove('dragging');
    dialog.style.transform = '';
    dialog.style.opacity = '';
  };
  dialog.addEventListener('pointerdown', (event) => {
    if (event.pointerType === 'mouse' || !event.isPrimary) return;
    if (event.target.closest('.preview-head, img') && !event.target.closest('button'))
      startY = event.clientY;
  });
  dialog.addEventListener('pointermove', (event) => {
    if (startY === null || !event.isPrimary) return;
    const pull = Math.max(0, event.clientY - startY);
    dialog.classList.add('dragging');
    dialog.style.transform = `translateY(${pull}px) scale(${1 - Math.min(pull, 300) / 3000})`;
    dialog.style.opacity = String(1 - Math.min(pull, 300) / 500);
  });
  dialog.addEventListener('pointerup', (event) => {
    const dismiss = startY !== null && event.clientY - startY > 110;
    release();
    if (dismiss) dialog.close();
  });
  dialog.addEventListener('pointercancel', release);
}
for (const button of $('views').children)
  button.addEventListener('click', () => {
    state.view = button.dataset.view;
    renderViews();
  });
$('movie-search').addEventListener('input', () => renderMovies());
window.addEventListener('popstate', (event) => {
  state.path = event.state?.path || [];
  renderMovies();
});
$('movie-sort').addEventListener('change', () => renderMovies());
$('movies-more').addEventListener('click', () => {
  $('movies').append(...state.found.slice(state.shown, state.shown + PAGE).map(entryCard));
  state.shown += PAGE;
  $('movies-more').hidden = state.found.length <= state.shown;
  renderButtons();
});
$('open-external').addEventListener('click', () => state.watching && openPlayer(state.watching));
$('copy-link').addEventListener('click', copyLink);
$('close-player').addEventListener('click', () => $('player').close());
$('player').addEventListener('close', () => {
  state.playing = null;
});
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
function connection(online) {
  $('connection').classList.toggle('waiting', !online);
  $('connection-text').textContent = online ? 'Private sharing' : 'Reconnecting…';
}
async function poll() {
  if (!state.authenticated || state.polling) return;
  state.polling = true;
  try {
    // Watching keeps the session open, so a long film is not cut off by its age.
    const data = await api(`/api/activity${state.watching ? '?watching=true' : ''}`);
    state.transfers = data.transfers;
    connection(true);
    renderActivity();
    renderButtons();
    await syncWake();
    await loadFiles();
  } catch (error) {
    if (state.authenticated) connection(false);
  } finally {
    state.polling = false;
  }
}
// Fragment credentials never enter request URLs, access logs, or referrers.
const fragmentPin = new URLSearchParams(location.hash.slice(1)).get('pin');
if (location.hash) history.replaceState(null, '', location.pathname + location.search);
if (fragmentPin) unlock(fragmentPin);
else loadFiles().catch(() => lock());
setInterval(poll, 1500);
