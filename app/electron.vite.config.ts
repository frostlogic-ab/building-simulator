import { join } from 'node:path'
import { defineConfig } from 'electron-vite'
import { contentSecurityPolicyPlugin } from './src/content-security-policy-plugin'

export default defineConfig({
  main: {},
  preload: {
    build: {
      rolldownOptions: {
        // A sandboxed preload script has to be CommonJS.
        output: { format: 'cjs', entryFileNames: '[name].cjs' },
      },
    },
  },
  renderer: {
    // Listen on this computer only.
    server: {
      host: '127.0.0.1',
      // The assets and the published deviations are outside the folder of the app.
      fs: {
        allow: [
          import.meta.dirname,
          ...['../assets', '../validation'].map((it) => join(import.meta.dirname, it)),
        ],
      },
    },
    build: {
      // The content security policy allows files of the app, not images inside the code.
      assetsInlineLimit: 0,
      chunkSizeWarningLimit: 2000,
    },
    plugins: [contentSecurityPolicyPlugin()],
  },
})
