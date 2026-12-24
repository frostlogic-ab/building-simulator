import { join } from 'node:path'
import { defineConfig } from 'vite'
import { contentSecurityPolicyPlugin } from '../src/content-security-policy-plugin'

/** Serves the page that shows each 3D part alone. It is never a part of the app. */
export default defineConfig({
  root: join(import.meta.dirname, 'page'),
  server: {
    host: '127.0.0.1',
    port: 5180,
    fs: { allow: [join(import.meta.dirname, '../..')] },
  },
  plugins: [contentSecurityPolicyPlugin()],
})
