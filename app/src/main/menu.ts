import { existsSync } from 'node:fs'
import { join } from 'node:path'
import { BrowserWindow, dialog, type MenuItemConstructorOptions } from 'electron'

/** The lists of licences, with their files in the folder of licences. */
const LICENCES = [
  { id: 'third-party', label: 'Third-Party Licences' },
  { id: 'chromium', label: 'Licences in Chromium' },
  { id: 'rust-standard-library', label: 'Licences in the Rust Standard Library' },
]

/**
 * The usual menu of a desktop app, with `file` as its File menu. Its Help menu opens the lists in the
 * folder `licences`.
 */
export function appMenu(
  file: MenuItemConstructorOptions,
  licences: string,
): MenuItemConstructorOptions[] {
  const lists = LICENCES.map(({ id, label }): MenuItemConstructorOptions => ({
    id: `licences-${id}`,
    label,
    click: () => {
      openList(join(licences, `${id}.html`), label)
    },
  }))
  return [
    ...(process.platform === 'darwin' ? [{ role: 'appMenu' } as const] : []),
    file,
    { role: 'editMenu' },
    { role: 'viewMenu' },
    { role: 'windowMenu' },
    { role: 'help', submenu: lists },
  ]
}

const open = new Map<string, BrowserWindow>()

function openList(file: string, title: string): void {
  if (!existsSync(file)) {
    const message = 'The list of licences is missing'
    const detail = `${file} is made with the package. In the source folder, run "node scripts/write-licence-list.mjs".`
    void dialog.showMessageBox({ type: 'info', message, detail })
    return
  }
  const existing = open.get(file)
  if (existing) {
    existing.focus()
    return
  }
  const [parent] = BrowserWindow.getAllWindows()
  const window = new BrowserWindow({
    width: 900,
    height: 700,
    title,
    autoHideMenuBar: true,
    // It closes with the window of the app, which would otherwise not end.
    ...(parent ? { parent } : {}),
    webPreferences: {
      javascript: false,
      contextIsolation: true,
      sandbox: true,
      nodeIntegration: false,
    },
  })
  // The pages have titles of their own, such as "Credits".
  window.on('page-title-updated', (event) => {
    event.preventDefault()
  })
  open.set(file, window)
  window.on('closed', () => open.delete(file))
  void window.loadFile(file)
}
