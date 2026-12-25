import { defineConfig } from '@playwright/test'
export default defineConfig({
  testDir: './browser',
  workers: 1,
  timeout: 120000,
  expect: { timeout: 10000 },
  use: {
    viewport: { width: 1100, height: 720 },
    launchOptions: { args: ['--enable-unsafe-swiftshader'] },
    screenshot: 'only-on-failure',
  },
})
