/** The content security policy of the page, written into index.html by electron.vite.config.ts. */
export function contentSecurityPolicy(mode: 'development' | 'production'): string {
  const development = mode === 'development'
  return [
    "default-src 'self'",
    "script-src 'self'",
    // The Vite dev server puts styles in <style> tags.
    development ? "style-src 'self' 'unsafe-inline'" : "style-src 'self'",
    // The pictures of templates, which the app reads for the page.
    "img-src 'self' data:",
    // The core, on a port that is new for each start. The Vite dev server sends changes this way too.
    "connect-src 'self' ws://127.0.0.1:*",
    "object-src 'none'",
    "base-uri 'none'",
    "form-action 'none'",
  ].join('; ')
}
