// Optional Windows smoke test of the actual packaged WebView2 app.
// Uses only owned synthetic fixtures. It starts and stops both LAN and global modes.
import { chromium, request, expect } from '@playwright/test';
import { spawn, execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdtemp, mkdir, copyFile, writeFile, rm, access } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve, basename, sep } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('..', import.meta.url));
if (process.platform !== 'win32') throw new Error('This smoke test targets Windows WebView2.');
const host = execFileSync('rustc', ['-vV'], { encoding: 'utf8', windowsHide: true })
  .match(/^host: (.+)$/m)?.[1]
  .trim();
const target =
  process.env.CARGO_TARGET_DIR ||
  (host.endsWith('-gnu') && root.includes(' ')
    ? join(tmpdir(), `ufs-native-${createHash('sha256').update(root).digest('hex').slice(0, 12)}`)
    : join(root, 'src-tauri/target'));
const executable = join(target, 'release/ultimate-file-shipper.exe');
await access(executable);
const fixture = await mkdtemp(join(tmpdir(), 'ufs-native-smoke-'));
const samplePath = join(fixture, 'UFS smoke sample.bin'),
  picturePath = join(fixture, 'UFS smoke preview.png');
const moviesPath = join(fixture, 'UFS smoke movies');
await mkdir(join(moviesPath, 'Series', 'Season 1'), { recursive: true });
await copyFile(join(root, 'tests/fixtures/clip.webm'), join(moviesPath, 'Smoke film.webm'));
await copyFile(
  join(root, 'tests/fixtures/clip.webm'),
  join(moviesPath, 'Series', 'Season 1', 'Episode 1.webm'),
);
await writeFile(samplePath, Buffer.alloc(6 * 1024 * 1024, 42));
await writeFile(
  picturePath,
  Buffer.from(
    'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+a9V0AAAAASUVORK5CYII=',
    'base64',
  ),
);
const child = spawn(executable, [], {
  cwd: root,
  env: {
    ...process.env,
    // Keep away from the settings and browser profile of an app that is in use.
    UFS_CONFIG_DIR: join(fixture, 'config'),
    WEBVIEW2_USER_DATA_FOLDER: join(fixture, 'webview'),
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:
      '--remote-debugging-port=19223 --remote-debugging-address=127.0.0.1',
  },
  windowsHide: true,
  stdio: 'ignore',
});
let browser, page, originalSettings, movieFolder;
const checkpoint = (message) => console.log(`PASS ${message}`);
try {
  await expect
    .poll(
      async () => {
        try {
          return (await fetch('http://127.0.0.1:19223/json/version')).ok;
        } catch {
          return false;
        }
      },
      { timeout: 30_000 },
    )
    .toBe(true);
  browser = await chromium.connectOverCDP('http://127.0.0.1:19223');
  await expect.poll(() => browser.contexts()[0]?.pages().length || 0).toBeGreaterThan(0);
  page = browser.contexts()[0].pages()[0];
  const errors = [];
  page.on('pageerror', (error) => errors.push(error.message));
  const snapshot = () => page.evaluate(() => window.__TAURI_INTERNALS__.invoke('get_snapshot'));
  await expect(page.getByRole('heading', { name: 'Your files. Anywhere.' })).toBeVisible();
  const initial = await snapshot();
  if (initial.server.online || initial.items.length)
    throw new Error('Use a fresh UFS instance for this smoke test.');
  originalSettings = initial.settings;
  checkpoint('native window and Rust IPC');
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page.locator('#setting-port').fill('18942');
  await page.locator('#setting-pin').fill('629184');
  await page.locator('#setting-bandwidth').selectOption('10');
  for (const label of ['Desktop notifications', 'Delivery chime']) {
    const toggle = page.getByRole('switch', { name: label, exact: true });
    if ((await toggle.getAttribute('aria-checked')) === 'true') await toggle.click();
  }
  await page.getByRole('button', { name: 'Save settings', exact: true }).click();
  await expect.poll(async () => (await snapshot()).settings.pin).toBe('629184');
  await page.keyboard.press('Control+k');
  await page
    .getByRole('textbox', { name: 'ORIGINAL FILE OR FOLDER PATHS' })
    .fill(`${samplePath}\n${picturePath}`);
  await page.getByRole('button', { name: 'Add to shared files', exact: true }).click();
  await expect.poll(async () => (await snapshot()).items.length).toBe(2);
  await page.getByRole('button', { name: 'Shared files', exact: false }).first().click();
  const row = page.getByRole('row').filter({ hasText: 'UFS smoke sample.bin' });
  await row.getByRole('button', { name: 'Keep original', exact: true }).click();
  await expect(page.getByRole('button', { name: 'Enable source deletion' })).toBeDisabled();
  await page.getByRole('textbox', { name: 'Type DELETE to confirm' }).fill('DELETE');
  await page.getByRole('button', { name: 'Enable source deletion' }).click();
  await expect
    .poll(
      async () =>
        (await snapshot()).items.find((item) => item.name === 'UFS smoke sample.bin')?.deleteAfter,
    )
    .toBe(true);
  checkpoint('native file entry and explicit source-deletion confirmation');
  // The folder picker is a native dialog, so add the folder by path. Its videos can then be browsed.
  await page.keyboard.press('Control+k');
  await page.getByRole('textbox', { name: 'ORIGINAL FILE OR FOLDER PATHS' }).fill(moviesPath);
  await page.getByRole('button', { name: 'Add to shared files', exact: true }).click();
  await expect.poll(async () => (await snapshot()).library.roots.length).toBeGreaterThan(0);
  await expect.poll(async () => (await snapshot()).items.length).toBe(3);
  movieFolder = (await snapshot()).library.roots.find((root) => root.name === 'UFS smoke movies');
  expect(movieFolder.movies).toBe(2);
  await page.locator('nav').getByRole('button', { name: 'Movies', exact: true }).click();
  await expect(page.getByRole('listitem').filter({ hasText: 'UFS smoke movies' })).toContainText(
    '2 movies',
  );
  await page.getByRole('button', { name: 'Remember folder' }).click();
  await expect.poll(async () => (await snapshot()).library.roots[0].saved).toBe(true);
  await page.screenshot({ path: join(root, 'artifacts/native-movies.png') });
  checkpoint('movie folder registration and scan');
  await page.getByRole('button', { name: 'Dashboard', exact: true }).click();
  await page.getByRole('button', { name: 'Start server', exact: true }).click();
  await expect.poll(async () => (await snapshot()).server.online, { timeout: 15_000 }).toBe(true);
  const lanUrl = (await snapshot()).server.url;
  const client = await request.newContext({ baseURL: lanUrl });
  expect((await client.post('/api/auth', { data: { pin: '629184' } })).ok()).toBe(true);
  const files = (await (await client.get('/api/files')).json()).items;
  const sample = files.find((item) => item.name === 'UFS smoke sample.bin');
  const download = await client.get(`/api/download/${sample.id}`);
  expect(download.status()).toBe(200);
  expect((await download.body()).length).toBe(6 * 1024 * 1024);
  const library = await (await client.get('/api/library')).json();
  expect(library.movies.map((movie) => movie.name).sort()).toEqual([
    'Episode 1.webm',
    'Smoke film.webm',
  ]);
  const film = library.movies.find((movie) => movie.name === 'Smoke film.webm');
  const stream = await client.get(`/api/preview/${film.id}`, { headers: { Range: 'bytes=0-3' } });
  expect(stream.status()).toBe(206);
  expect((await stream.body()).toString('hex')).toBe('1a45dfa3');
  const transferId = download.headers()['x-ufs-transfer-id'];
  await expect
    .poll(
      async () =>
        (await snapshot()).transfers.find((t) => t.id === transferId)?.requiresConfirmation,
    )
    .toBe(true);
  await access(samplePath);
  expect((await client.post(`/api/ack/${transferId}`)).ok()).toBe(true);
  await expect
    .poll(async () => {
      try {
        await access(samplePath);
        return true;
      } catch {
        return false;
      }
    })
    .toBe(false);
  await expect.poll(async () => (await snapshot()).totalBytes).toBeGreaterThan(6 * 1024 * 1024 - 1);
  checkpoint('real LAN download, live native telemetry, and receipt-gated fixture deletion');
  await page.getByRole('button', { name: 'Share this session', exact: true }).click();
  await expect(page.locator('.qr-frame svg')).toBeVisible();
  expect(await page.locator('.share-link code').textContent()).not.toContain('#pin');
  const plainQr = await page.locator('.qr-frame svg').innerHTML();
  await page.getByLabel(/Include PIN in the QR code/).check();
  expect(await page.locator('.qr-frame svg').innerHTML()).not.toBe(plainQr);
  await page.screenshot({ path: join(root, 'artifacts/native-share.png') });
  await page.getByRole('button', { name: 'Close dialog', exact: true }).click();
  for (let index = 0; index < 4; index++) {
    const dismiss = page.getByRole('button', { name: 'Dismiss notification' }).first();
    if (!(await dismiss.count())) break;
    // Notifications also leave on their own, possibly in the middle of this click.
    await dismiss.click({ timeout: 2000 }).catch(() => {});
  }
  await page.evaluate(() => window.scrollTo(0, 0));
  await page.screenshot({ path: join(root, 'artifacts/native-dashboard.png'), fullPage: true });
  checkpoint('interactive native QR modal and standard link defaults');
  await page.getByRole('button', { name: 'Stop server', exact: true }).click();
  await expect.poll(async () => (await snapshot()).server.online).toBe(false);
  await client.dispose();
  if (process.env.UFS_SMOKE_GLOBAL !== '0') {
    await page.getByRole('button', { name: 'Connection options', exact: true }).click();
    await page.getByRole('button', { name: 'Global', exact: true }).click();
    await expect.poll(async () => (await snapshot()).settings.mode).toBe('global');
    await page.getByRole('button', { name: 'Start server', exact: true }).click();
    await expect
      .poll(async () => (await snapshot()).server.url?.startsWith('https://') || false, {
        timeout: 45_000,
      })
      .toBe(true);
    const publicUrl = (await snapshot()).server.url;
    const remote = await request.newContext({ baseURL: publicUrl, timeout: 10_000 });
    let reportedPendingDns = false;
    await expect
      .poll(
        async () => {
          try {
            return (await remote.get('/')).status();
          } catch (error) {
            if (!reportedPendingDns) {
              console.log('Waiting for the new tunnel hostname:', error.message.split('\n')[0]);
              reportedPendingDns = true;
            }
            return 0;
          }
        },
        { timeout: 90_000, intervals: [1000, 2000, 3000] },
      )
      .toBe(200);
    expect((await remote.post('/api/auth', { data: { pin: '629184' } })).status()).toBe(200);
    const cookies = (await remote.storageState()).cookies;
    expect(
      cookies.some((cookie) => cookie.name === 'ufs_session' && cookie.secure && cookie.httpOnly),
    ).toBe(true);
    const remoteFiles = (await (await remote.get('/api/files')).json()).items;
    const preview = remoteFiles.find((item) => item.name === 'UFS smoke preview.png');
    const range = await remote.get(`/api/download/${preview.id}`, {
      headers: { Range: 'bytes=0-7' },
    });
    expect(range.status()).toBe(206);
    expect((await range.body()).length).toBe(8);
    await remote.dispose();
    await page.getByRole('button', { name: 'Stop server', exact: true }).click();
    await expect.poll(async () => (await snapshot()).server.online).toBe(false);
    checkpoint('bundled public HTTPS tunnel, secure cookies, and range streaming');
  }
  expect(errors).toEqual([]);
  checkpoint('no native WebView runtime errors');
} finally {
  if (page) {
    await page
      .evaluate(
        async ([settings, folder]) => {
          await window.__TAURI_INTERNALS__.invoke('stop_server');
          const state = await window.__TAURI_INTERNALS__.invoke('get_snapshot');
          for (const item of state.items)
            await window.__TAURI_INTERNALS__.invoke('remove_item', { id: item.id });
          if (folder)
            await window.__TAURI_INTERNALS__.invoke('remove_library_folder', { id: folder });
          if (settings) await window.__TAURI_INTERNALS__.invoke('update_settings', { settings });
        },
        [originalSettings, movieFolder?.id],
      )
      .catch(() => {});
    await browser?.close().catch(() => {});
  }
  child.kill();
  const absolute = resolve(fixture);
  if (
    absolute.startsWith(resolve(tmpdir()) + sep) &&
    basename(absolute).startsWith('ufs-native-smoke-')
  )
    await rm(absolute, { recursive: true, force: true, maxRetries: 20, retryDelay: 250 });
}
