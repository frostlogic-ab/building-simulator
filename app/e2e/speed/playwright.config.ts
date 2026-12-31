import { defineConfig } from '@playwright/test'
import all from '../../playwright.config'

/** For what is measured on a computer. `scripts/speed-in-app.mjs` runs it. */
export default defineConfig(all, {
  testDir: '.',
  testIgnore: [],
  outputDir: '../../test-results',
  // Two at once would slow each other down.
  workers: 1,
})
