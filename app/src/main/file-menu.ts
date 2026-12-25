import { Menu, type MenuItemConstructorOptions } from 'electron'
import type { Files } from './files'

/** The items that need a building. */
const FOR_A_BUILDING = [
  'save',
  'save-as',
  'save-as-template',
  'save-moment',
  'open-moment',
  'close-building',
]

/**
 * The File menu. Tests find its items by their ids. `nameTemplate` asks the user for a name, and
 * then saves the building as a template.
 */
export function fileMenu(files: Files, nameTemplate: () => void): MenuItemConstructorOptions {
  return {
    label: '&File',
    submenu: [
      item('open', 'Open…', 'CmdOrCtrl+O', () => files.open()),
      { type: 'separator' },
      item('save', 'Save', 'CmdOrCtrl+S', () => files.save()),
      item('save-as', 'Save As…', 'CmdOrCtrl+Shift+S', () => files.saveAs()),
      { id: 'save-as-template', label: 'Save as Template…', click: nameTemplate },
      { type: 'separator' },
      item('save-moment', 'Save Moment…', 'CmdOrCtrl+Shift+M', () => files.saveMoment()),
      item('open-moment', 'Open Moment…', 'CmdOrCtrl+Shift+O', () => files.openMoment()),
      { type: 'separator' },
      item('close-building', 'Close Building', 'CmdOrCtrl+Shift+W', () => files.close()),
      { role: process.platform === 'darwin' ? 'close' : 'quit' },
    ],
  }
}

/** Turns off what needs a building when none is open. */
export function followBuilding(isOpen: boolean): void {
  const menu = Menu.getApplicationMenu()
  for (const id of FOR_A_BUILDING) {
    const found = menu?.getMenuItemById(id)
    if (found) found.enabled = isOpen
  }
}

function item(
  id: string,
  label: string,
  accelerator: string,
  run: () => Promise<void>,
): MenuItemConstructorOptions {
  return { id, label, accelerator, click: () => void run() }
}
