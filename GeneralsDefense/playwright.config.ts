import { defineConfig } from '@playwright/test'

export default defineConfig({
  testDir: './browser',
  // The Rust production host runs one skirmish at a time.
  workers: 1,
  timeout: 180_000,
  expect: { timeout: 30_000 },
  use: {
    baseURL: process.env.GENERALS_DEFENSE_URL || 'http://127.0.0.1:4191/',
    viewport: { width: 1024, height: 640 },
    launchOptions: {
      args:
        process.platform === 'darwin'
          ? ['--use-angle=metal', '--enable-gpu', '--ignore-gpu-blocklist']
          : ['--enable-unsafe-swiftshader'],
    },
    screenshot: 'only-on-failure',
  },
})
