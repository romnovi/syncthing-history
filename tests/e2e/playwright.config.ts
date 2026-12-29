import { defineConfig, devices } from '@playwright/test';

// Set BASE_URL to test a server that is already running; otherwise the
// container image is started on fresh sample data.
export default defineConfig({
  testDir: '.',
  fullyParallel: true,
  globalSetup: process.env.BASE_URL ? undefined : './container.ts',
  use: { trace: 'retain-on-failure' },
  projects: [
    { name: 'desktop', use: devices['Desktop Chrome'] },
    { name: 'phone', use: devices['Pixel 7'] },
  ],
});
