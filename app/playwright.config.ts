import { defineConfig } from '@playwright/test'

export default defineConfig({
  testDir: 'e2e',
  forbidOnly: !!process.env['CI'],
  // The trace of an Electron app has the steps but no pictures, so take a screenshot as well.
  use: { trace: 'retain-on-failure', screenshot: 'only-on-failure' },
})
