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
    server: { host: '127.0.0.1' },
    plugins: [contentSecurityPolicyPlugin()],
  },
})
