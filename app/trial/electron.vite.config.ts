import { join } from 'node:path'
import { defineConfig } from 'electron-vite'
import { contentSecurityPolicyPlugin } from '../src/content-security-policy-plugin'

const here = import.meta.dirname
const out = (folder: string) => join(here, '../out/trial', folder)

/** Builds the 3D trial apart from the app, so nothing of it ends up in the app. */
export default defineConfig({
  main: {
    build: { outDir: out('main'), rolldownOptions: { input: join(here, 'main.ts') } },
  },
  preload: {
    build: {
      outDir: out('preload'),
      rolldownOptions: {
        input: join(here, 'preload.ts'),
        // A sandboxed preload script has to be CommonJS.
        output: { format: 'cjs', entryFileNames: '[name].cjs' },
      },
    },
  },
  renderer: {
    root: join(here, 'page'),
    server: { host: '127.0.0.1' },
    build: {
      outDir: out('renderer'),
      rolldownOptions: { input: join(here, 'page/index.html') },
      // The content security policy allows files of the app, not images inside the code.
      assetsInlineLimit: 0,
      chunkSizeWarningLimit: 2000,
    },
    plugins: [contentSecurityPolicyPlugin()],
  },
})
