import { defineConfig } from '@playwright/test';

export default defineConfig({
  testDir: './tests/browser',
  fullyParallel: false,
  workers: 1,
  timeout: 30_000,
  use: { viewport: { width: 1440, height: 1000 }, trace: 'retain-on-failure' },
  reporter: 'list',
  webServer: [
    {
      command: 'npm run dev',
      url: 'http://127.0.0.1:1420',
      reuseExistingServer: !process.env.CI,
      timeout: 30_000,
    },
    {
      command: 'node scripts/receiver-fixture.mjs',
      url: 'http://127.0.0.1:18941',
      reuseExistingServer: false,
      timeout: 120_000,
    },
  ],
});
