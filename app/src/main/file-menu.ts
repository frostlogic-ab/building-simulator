import type { MenuItemConstructorOptions } from 'electron'
import type { Files } from './files'

/** The File menu. Tests find its items by their ids. */
export function fileMenu(files: Files): MenuItemConstructorOptions {
  return {
    label: '&File',
    submenu: [
      item('open', 'Open…', 'CmdOrCtrl+O', () => files.open()),
      { type: 'separator' },
      item('save', 'Save', 'CmdOrCtrl+S', () => files.save()),
      item('save-as', 'Save As…', 'CmdOrCtrl+Shift+S', () => files.saveAs()),
      { type: 'separator' },
      item('save-moment', 'Save Moment…', 'CmdOrCtrl+Shift+M', () => files.saveMoment()),
      item('open-moment', 'Open Moment…', 'CmdOrCtrl+Shift+O', () => files.openMoment()),
      { type: 'separator' },
      { role: process.platform === 'darwin' ? 'close' : 'quit' },
    ],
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
