import { existsSync } from 'node:fs'
import { join } from 'node:path'
import { BrowserWindow, dialog, type MenuItemConstructorOptions } from 'electron'

/** What the Help menu opens. All of it is made with the package. */
export interface HelpFiles {
  /** The page with what is new in each version. */
  readonly changes: string
  /** The page with what the simulation leaves out or gets wrong. */
  readonly limits: string
  /** The folder with the lists of licences. */
  readonly licences: string
}

/** The lists of licences, with their files in the folder of licences. */
const LICENCES = [
  { id: 'third-party', label: 'Third-Party Licences' },
  { id: 'chromium', label: 'Licences in Chromium' },
  { id: 'rust-standard-library', label: 'Licences in the Rust Standard Library' },
]

/**
 * The usual menu of a desktop app, with `file` as its File menu. Its Help menu opens `help` and
 * tells the version.
 */
export function appMenu(
  file: MenuItemConstructorOptions,
  help: HelpFiles,
): MenuItemConstructorOptions[] {
  const lists = LICENCES.map(({ id, label }): MenuItemConstructorOptions => ({
    id: `licences-${id}`,
    label,
    click: () => {
      openPage(join(help.licences, `${id}.html`), label)
    },
  }))
  return [
    ...(process.platform === 'darwin' ? [{ role: 'appMenu' } as const] : []),
    file,
    { role: 'editMenu' },
    { role: 'viewMenu' },
    { role: 'windowMenu' },
    {
      role: 'help',
      submenu: [
        {
          id: 'changes',
          label: "What's New",
          click: () => {
            openPage(help.changes, "What's New")
          },
        },
        {
          id: 'limits',
          label: 'Known Limits',
          click: () => {
            openPage(help.limits, 'Known Limits')
          },
        },
        { type: 'separator' },
        ...lists,
        // On macOS it is in the menu of the app, as everywhere there.
        ...(process.platform === 'darwin'
          ? []
          : [{ type: 'separator' } as const, { role: 'about' } as const]),
      ],
    },
  ]
}

const open = new Map<string, BrowserWindow>()

function openPage(file: string, title: string): void {
  if (!existsSync(file)) {
    const message = 'This page is missing'
    const detail = `${file} is made with the package. In the source folder, run "node scripts/write-changes.mjs" and "node scripts/write-licence-list.mjs".`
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
