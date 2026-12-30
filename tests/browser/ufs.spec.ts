import { expect, test } from '@playwright/test';
import { readFile } from 'node:fs/promises';

const host = 'http://127.0.0.1:18941';

test('dashboard navigation, settings, and keyboard file entry', async ({ page }) => {
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));
  await page.goto('http://127.0.0.1:1420');
  await expect(page.getByRole('heading', { name: 'Your files. Anywhere.' })).toBeVisible();
  await page.getByRole('button', { name: 'Connection options', exact: true }).click();
  await expect(page.getByRole('combobox', { name: 'Network adapter', exact: true })).toBeVisible();
  await page.getByRole('button', { name: 'Connection options', exact: true }).click();
  await expect(page.getByRole('combobox', { name: 'Network adapter', exact: true })).toHaveCount(0);
  await page.evaluate(() => document.fonts.ready);
  await page.screenshot({ path: 'artifacts/dashboard-preview.png', fullPage: true });
  await page.getByRole('button', { name: 'Movies', exact: true }).click();
  await expect(page.getByRole('button', { name: 'Choose movie folders' })).toBeVisible();
  await page.screenshot({ path: 'artifacts/movies-preview.png', fullPage: true });
  await page.getByRole('button', { name: 'Shared files', exact: true }).click();
  await expect(page.getByRole('heading', { name: 'Ready to ship.' })).toBeVisible();
  await page.getByRole('button', { name: 'Active transfers', exact: true }).click();
  await expect(page.getByRole('heading', { name: 'Follow the flow.' })).toBeVisible();
  await page.getByRole('button', { name: 'Transfer history' }).click();
  await expect(page.getByRole('heading', { name: 'A fresh start.' })).toBeVisible();
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await expect(page.getByRole('heading', { name: 'Make yourself at home.' })).toBeVisible();
  await page
    .getByRole('switch', { name: 'Watch clipboard for file paths while in background' })
    .click();
  await expect(page.getByRole('button', { name: 'Save settings' })).toBeEnabled();
  await page.screenshot({ path: 'artifacts/settings-preview.png', fullPage: true });
  await page.keyboard.press('Control+k');
  await expect(page.getByRole('dialog')).toBeVisible();
  await expect(page.getByRole('button', { name: /^Movie folders/ })).toBeVisible();
  await page.screenshot({ path: 'artifacts/add-preview.png' });
  await page
    .getByRole('textbox', { name: 'ORIGINAL FILE OR FOLDER PATHS' })
    .fill('C:\\My Files\\original.txt');
  await expect(
    page.getByRole('button', { name: 'Add to shared files', exact: true }),
  ).toBeEnabled();
  await page.keyboard.press('Escape');
  await expect(page.getByRole('dialog')).toHaveCount(0);
  expect(errors).toEqual([]);
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
});

test('phone unlock, image preview, native downloads, ZIP and live progress', async ({
  page,
  context,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.addInitScript(() => {
    Object.defineProperty(window, 'showSaveFilePicker', { value: undefined, configurable: true });
  });
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));
  await page.goto(host);
  await expect(page.getByRole('heading', { name: 'Good things. Sent your way.' })).toBeVisible();
  await page.screenshot({ path: 'artifacts/receiver-locked.png', fullPage: true });
  await page.getByLabel('Session PIN or password').fill('000000');
  await page.getByRole('button', { name: 'Unlock shared files' }).click();
  await expect(page.getByRole('alert')).toContainText('PIN doesn’t match');
  await page.getByLabel('Session PIN or password').fill('629184');
  await page.getByRole('button', { name: 'Unlock shared files' }).click();
  await expect(page.getByRole('heading', { name: 'Your delivery has arrived.' })).toBeVisible();
  expect(
    (await context.cookies()).some((cookie) => cookie.name === 'ufs_session' && cookie.httpOnly),
  ).toBe(true);
  await page.getByRole('button', { name: /^Shared files/ }).click();
  const imageCard = page
    .locator('article.file')
    .filter({ has: page.getByRole('heading', { name: 'Preview.png', exact: true }) });
  await imageCard.getByRole('button', { name: 'Preview Preview.png', exact: true }).click();
  await expect(page.getByRole('dialog')).toBeVisible();
  await expect(page.getByRole('img', { name: 'Preview.png' })).toBeVisible();
  await expect
    .poll(() =>
      page
        .getByRole('img', { name: 'Preview.png' })
        .evaluate((image: HTMLImageElement) => image.naturalWidth),
    )
    .toBeGreaterThan(0);
  await page.getByRole('button', { name: 'Close preview' }).click();
  const noteCard = page
    .locator('article.file')
    .filter({ has: page.getByRole('heading', { name: 'Delivery notes.txt', exact: true }) });
  const downloadEvent = page.waitForEvent('download');
  await noteCard.getByRole('button', { name: 'Download Delivery notes.txt', exact: true }).click();
  const download = await downloadEvent;
  expect(download.suggestedFilename()).toBe('Delivery notes.txt');
  expect(await readFile((await download.path())!, 'utf8')).toBe(
    'A direct delivery from Ultimate File Shipper.\n',
  );
  await expect(page.locator('#activity')).toContainText('Sent ✓');
  const zipEvent = page.waitForEvent('download');
  await page.getByRole('button', { name: 'Download all (.zip)' }).click();
  const zip = await zipEvent;
  expect(zip.suggestedFilename()).toBe('Ultimate File Shipper.zip');
  expect((await readFile((await zip.path())!)).subarray(0, 2).toString()).toBe('PK');
  await page.screenshot({ path: 'artifacts/receiver-unlocked.png', fullPage: true });
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  expect(errors).toEqual([]);
});

test('smart links unlock from a fragment without leaking PINs in request URLs', async ({
  page,
}) => {
  const urls: string[] = [];
  page.on('request', (request) => urls.push(request.url()));
  await page.goto(`${host}#pin=629184`);
  await expect(page.getByRole('heading', { name: 'Your delivery has arrived.' })).toBeVisible();
  expect(new URL(page.url()).hash).toBe('');
  expect(urls.every((url) => !url.includes('629184'))).toBe(true);
});

test('real HTTP server protects downloads and serves exact resumed bytes', async ({ request }) => {
  const denied = await request.get(`${host}/api/download/all`);
  expect(denied.status()).toBe(401);
  const auth = await request.post(`${host}/api/auth`, { data: { pin: '629184' } });
  expect(auth.ok()).toBe(true);
  const files = await (await request.get(`${host}/api/files`)).json();
  const file = files.items.find((item: { name: string }) => item.name === 'Delivery notes.txt');
  const response = await request.get(`${host}/api/download/${file.id}`, {
    headers: { Range: 'bytes=2-9' },
  });
  expect(response.status()).toBe(206);
  expect(await response.text()).toBe('direct d');
  expect(response.headers()['content-range']).toBe(`bytes 2-9/${file.size}`);
  const suffix = await request.get(`${host}/api/download/${file.id}`, {
    headers: { Range: 'bytes=-8' },
  });
  expect(suffix.status()).toBe(206);
  expect(await suffix.text()).toBe('hipper.\n');
  const forgedOrigin = await request.post(`${host}/api/auth`, {
    headers: { Origin: 'https://evil.test' },
    data: { pin: '629184' },
  });
  expect(forgedOrigin.status()).toBe(403);
});

// The host allows five PIN attempts a minute, so these tests share one sign-in.
let session: Awaited<ReturnType<import('@playwright/test').APIRequestContext['storageState']>>;
test.describe('one tap, one transfer', () => {
  test.beforeAll(async ({ playwright }) => {
    const api = await playwright.request.newContext();
    expect((await api.post(`${host}/api/auth`, { data: { pin: '629184' } })).ok()).toBe(true);
    session = await api.storageState();
    await api.dispose();
  });

  test('a download split into parallel requests shows one bar that completes', async ({
    playwright,
  }) => {
    // Android Chrome enables this by default. Desktop Chromium needs the flag.
    const browser = await playwright.chromium.launch({
      args: [
        '--enable-features=ParallelDownloading:request_count/3/parallel_request_delay/0/parallel_request_remaining_time/0',
      ],
    });
    try {
      const page = await browser.newPage({
        viewport: { width: 390, height: 844 },
        storageState: session,
      });
      await page.addInitScript(() => {
        Object.defineProperty(window, 'showSaveFilePicker', {
          value: undefined,
          configurable: true,
        });
      });
      await page.goto(host);
      await page.getByRole('button', { name: /^Shared files/ }).click();
      const button = page.getByRole('button', { name: 'Download Holiday film.bin', exact: true });
      const event = page.waitForEvent('download');
      await button.click();
      const download = await event;
      expect((await readFile((await download.path())!)).length).toBe(48 * 1024 * 1024);
      const rows = page.locator('#activity .transfer');
      await expect(rows).toHaveCount(1);
      await expect(rows).toContainText('Sent ✓');
      await expect(button).toContainText('Sent');
      // Outlast the handoff window: nothing may turn into a cancelled row later.
      await page.waitForTimeout(4500);
      await expect(rows).toHaveCount(1);
      await expect(rows).toContainText('Sent ✓');
    } finally {
      await browser.close();
    }
  });

  for (const [device, userAgent, targets] of [
    [
      'Android',
      'Mozilla/5.0 (Linux; Android 15; Pixel 9) Chrome/140 Mobile Safari/537.36',
      {
        'Open in video player':
          /^intent:\/\/127\.0\.0\.1:18941\/api\/play\/[^#;]+\/Sunrise%20%282020%29\.webm#Intent;.*scheme=http;type=video\/\*;/,
      },
    ],
    [
      'iPhone',
      'Mozilla/5.0 (iPhone; CPU iPhone OS 19_0 like Mac OS X) Version/19.0 Mobile Safari/604.1',
      {
        'Open in VLC': /^vlc-x-callback:\/\/x-callback-url\/stream\?url=http%3A%2F%2F127/,
        'Open in Infuse': /^infuse:\/\/x-callback-url\/play\?url=http%3A%2F%2F127/,
      },
    ],
  ] as const)
    test(`${device} hands a movie to an installed player`, async ({ browser }) => {
      const context = await browser.newContext({
        viewport: { width: 390, height: 844 },
        storageState: session,
        userAgent,
      });
      const page = await context.newPage();
      await page.addInitScript(() => {
        // Phones open LAN links over HTTP, where the clipboard API does not exist.
        Object.defineProperty(window, 'isSecureContext', { value: false });
      });
      await page.goto(host);
      await page.getByRole('searchbox', { name: 'Search movies' }).fill('sunrise');
      await page.getByRole('button', { name: 'Play Sunrise (2020) in another app' }).click();
      const player = page.getByRole('dialog', { name: 'Play in another app' });
      for (const [name, href] of Object.entries(targets))
        await expect(player.getByRole('link', { name })).toHaveAttribute('href', href);
      await player.getByRole('button', { name: 'Copy link' }).click();
      await expect(player.getByRole('button', { name: 'Copied' })).toBeVisible();
      await page.screenshot({ path: `artifacts/receiver-player-${device}.png` });
      await context.close();
    });

  test('movies can be searched, streamed, sought and downloaded', async ({ browser }) => {
    const context = await browser.newContext({
      viewport: { width: 390, height: 844 },
      storageState: session,
    });
    const page = await context.newPage();
    const errors: string[] = [];
    page.on('pageerror', (error) => errors.push(error.message));
    await page.addInitScript(() => {
      Object.defineProperty(window, 'showSaveFilePicker', { value: undefined, configurable: true });
    });
    await page.goto(host);
    const cards = page.locator('#movies .movie');
    await expect(page.locator('#file-summary')).toContainText('74 movies');
    // Folders open one at a time, and the back button goes up again.
    await expect(cards).toHaveCount(0);
    await page.getByRole('button', { name: 'Open Series, 70 videos' }).click();
    await expect(cards).toHaveCount(60);
    await page.getByRole('button', { name: 'Show more' }).click();
    await expect(cards).toHaveCount(70);
    await expect(cards.nth(9).locator('h2')).toHaveText('Episode 10');
    await page.goBack();
    await page.getByRole('button', { name: 'Open Movies, 4 videos' }).click();
    await expect(cards.locator('h2')).toHaveText(['Old Tape', 'Sunrise (2020)']);
    await page.screenshot({ path: 'artifacts/receiver-folders.png', fullPage: true });
    await page.getByRole('button', { name: 'Open Trilogy, 2 videos' }).click();
    await expect(cards.locator('h2')).toHaveText(['Harbor 2', 'Harbor 10']);
    await expect(page.locator('#movie-path')).toHaveText('All folders›Movies›Trilogy');
    await expect(cards.first()).toContainText('Movies › Trilogy');
    await page.screenshot({ path: 'artifacts/receiver-movies.png', fullPage: true });
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(
      true,
    );
    await page.locator('#movie-path').getByRole('button', { name: 'All folders' }).click();
    await page.getByRole('searchbox', { name: 'Search movies' }).fill('sun 2020');
    await expect(cards).toHaveCount(1);
    await page.getByRole('button', { name: 'Stream Sunrise (2020)' }).click();
    const video = page.locator('#preview video');
    const state = () =>
      video.evaluate((node: HTMLVideoElement) => [node.videoWidth, Math.round(node.duration)]);
    await expect.poll(state).toEqual([160, 20]);
    await video.evaluate(async (node: HTMLVideoElement) => {
      node.muted = true;
      node.currentTime = 15;
      await node.play();
    });
    await expect
      .poll(() => video.evaluate((node: HTMLVideoElement) => node.currentTime))
      .toBeGreaterThan(15.5);
    await page.screenshot({ path: 'artifacts/receiver-stream.png' });
    await page.getByRole('button', { name: 'Play in another app' }).click();
    const player = page.getByRole('dialog', { name: 'Play in another app' });
    const playlist = page.waitForEvent('download');
    await player.getByRole('link', { name: 'Open in video player' }).click();
    const list = await readFile((await (await playlist).path())!, 'utf8');
    const link = await player.getByLabel('Movie link').inputValue();
    expect(list.split('\n')).toContain(link);
    // A media player has no cookies.
    const response = await fetch(link, { headers: { Range: 'bytes=0-3' } });
    expect(response.status).toBe(206);
    expect(Buffer.from(await response.arrayBuffer()).toString('hex')).toBe('1a45dfa3');
    await player.getByRole('button', { name: 'Copy link' }).click();
    await expect(player.getByRole('button', { name: 'Copied' })).toBeVisible();
    await player.getByRole('button', { name: 'Close player options' }).click();
    await page.getByRole('button', { name: 'Close preview' }).click();
    const search = page.getByRole('searchbox', { name: 'Search movies' });
    await search.fill('');
    await search.press('ControlOrMeta+v');
    await expect(search).toHaveValue(link);
    await search.fill('sun 2020');
    const event = page.waitForEvent('download');
    await page.getByRole('button', { name: 'Download Sunrise (2020)' }).click();
    const download = await event;
    expect(download.suggestedFilename()).toBe('Sunrise (2020).webm');
    expect(await readFile((await download.path())!)).toEqual(
      await readFile('tests/fixtures/clip.webm'),
    );
    await page.getByRole('searchbox', { name: 'Search movies' }).fill('old tape');
    await page.getByRole('button', { name: 'Stream Old Tape' }).click();
    await expect(page.locator('.preview-error')).toContainText(
      'Play it in another app or download it',
    );
    expect(errors).toEqual([]);
    await context.close();
  });

  test('swiping a file starts one download, and a short swipe springs back', async ({
    browser,
  }) => {
    const context = await browser.newContext({
      viewport: { width: 390, height: 844 },
      hasTouch: true,
      isMobile: true,
      storageState: session,
    });
    const page = await context.newPage();
    const errors: string[] = [];
    page.on('pageerror', (error) => errors.push(error.message));
    await page.addInitScript(() => {
      Object.defineProperty(window, 'showSaveFilePicker', { value: undefined, configurable: true });
    });
    let downloads = 0;
    page.on('download', () => downloads++);
    await page.goto(host);
    await page.getByRole('button', { name: /^Shared files/ }).click();
    const card = page
      .locator('article.file')
      .filter({ has: page.getByRole('heading', { name: 'Delivery notes.txt', exact: true }) });
    await expect(card).toBeVisible();
    await page.waitForTimeout(2200);
    const box = (await card.boundingBox())!;
    const touch = await context.newCDPSession(page);
    const swipe = async (distance: number, screenshot?: string) => {
      const x = box.x + 40,
        y = box.y + 40;
      await touch.send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: [{ x, y }] });
      for (let step = 1; step <= 10; step++)
        await touch.send('Input.dispatchTouchEvent', {
          type: 'touchMove',
          touchPoints: [{ x: x + (distance * step) / 10, y }],
        });
      if (screenshot) await page.screenshot({ path: screenshot });
      await touch.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
    };
    await swipe(60);
    await expect(card).not.toHaveClass(/swiping/);
    await page.waitForTimeout(400);
    expect(downloads).toBe(0);
    const event = page.waitForEvent('download');
    await swipe(180, 'artifacts/receiver-swipe.png');
    expect((await event).suggestedFilename()).toBe('Delivery notes.txt');
    // Earlier tests share this sign-in, so only count rows for this file.
    await expect(
      page.locator('#activity .transfer').filter({ hasText: 'Delivery notes.txt' }),
    ).toHaveCount(1);
    expect(downloads).toBe(1);
    expect(errors).toEqual([]);
    await context.close();
  });
});
