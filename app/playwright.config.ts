import { availableParallelism } from 'node:os'
import { defineConfig } from '@playwright/test'

export default defineConfig({
  testDir: 'e2e',
  // They have a configuration of their own: the first need uv, and the others take long and want the
  // computer for themselves.
  testIgnore: ['slice-1/**', 'speed/**'],
  forbidOnly: !!process.env['CI'],
  // Half of the processors, as Playwright does itself, but no more than 4. Each test draws the building
  // in 3D, and with more at once they wait for each other until their time is up.
  workers: Math.min(4, Math.ceil(availableParallelism() / 2)),
  // The trace of an Electron app has the steps but no pictures, so take a screenshot as well.
  use: { trace: 'retain-on-failure', screenshot: 'only-on-failure' },
})
