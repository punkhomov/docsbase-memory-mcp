import { watchdogMs } from '../packages/client/test/watchdog.ts';
import { defineConfig } from '@playwright/test';
export default defineConfig({
  testDir: './tests',
  testMatch: '**/*.spec.ts',
  workers: 1,
  retries: 0,
  timeout: watchdogMs(60000),
  expect: { timeout: watchdogMs(5000) },
  use: {
    headless: true,
    launchOptions: {
      timeout: watchdogMs(30000),
      executablePath: process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE,
    },
    screenshot: 'only-on-failure',
    trace: 'retain-on-failure',
  },
  reporter: [['list'], ['html', { open: 'never' }]],
});
