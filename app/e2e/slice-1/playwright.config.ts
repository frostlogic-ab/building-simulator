import { defineConfig } from '@playwright/test'
import all from '../../playwright.config'

/** For the tests that need more than Node.js and Rust. `scripts/slice-1.mjs` runs them. */
export default defineConfig(all, { testDir: '.', testIgnore: [], outputDir: '../../test-results' })
