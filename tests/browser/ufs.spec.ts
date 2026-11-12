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
