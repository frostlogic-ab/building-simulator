import type { Plugin } from 'vite'
import { contentSecurityPolicy } from './content-security-policy'

/** Writes the content security policy into the page. */
export function contentSecurityPolicyPlugin(): Plugin {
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
