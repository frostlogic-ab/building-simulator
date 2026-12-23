import { defineConfig } from 'electron-vite'
import type { Plugin } from 'vite'
import { contentSecurityPolicy } from './src/content-security-policy'

function contentSecurityPolicyPlugin(): Plugin {
  let mode: 'development' | 'production' = 'production'
  return {
    name: 'content-security-policy',
    configResolved(config) {
      mode = config.command === 'serve' ? 'development' : 'production'
    },
    transformIndexHtml: () => [
      {
        tag: 'meta',
        attrs: { 'http-equiv': 'Content-Security-Policy', content: contentSecurityPolicy(mode) },
        injectTo: 'head-prepend',
      },
    ],
  }
}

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
