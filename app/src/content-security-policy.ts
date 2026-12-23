/** The content security policy of the page, written into index.html by electron.vite.config.ts. */
export function contentSecurityPolicy(mode: 'development' | 'production'): string {
  const development = mode === 'development'
  return [
    "default-src 'self'",
    "script-src 'self'",
    // The Vite dev server puts styles in <style> tags and sends changes over a WebSocket.
    development ? "style-src 'self' 'unsafe-inline'" : "style-src 'self'",
    development ? "connect-src 'self' ws://127.0.0.1:*" : "connect-src 'self'",
    "object-src 'none'",
    "base-uri 'none'",
    "form-action 'none'",
  ].join('; ')
}
