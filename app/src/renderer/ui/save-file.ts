import { html } from './dom'

/** How long the text is kept for the window that asks where to save it, in milliseconds. */
const KEPT = 60_000

/** Lets the user save `text` as a file. The system asks where. */
export function saveFile(name: string, text: string, type: 'text/csv' | 'application/json'): void {
  const url = URL.createObjectURL(new Blob([text], { type }))
  html('a', { href: url, download: name }).click()
  setTimeout(() => {
    URL.revokeObjectURL(url)
  }, KEPT)
}
