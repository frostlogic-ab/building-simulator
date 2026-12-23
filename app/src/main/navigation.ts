/**
 * Whether the window may go to `target`. Only the page the app itself loaded is allowed, so a
 * reload works but no link or script can take the window to another site or file.
 */
export function isAppPage(target: string, appPage: string): boolean {
  if (!URL.canParse(target)) return false
  const to = new URL(target)
  const app = new URL(appPage)
  return to.protocol === app.protocol && to.host === app.host && to.pathname === app.pathname
}
