// Reads CHANGELOG.md, for the app and for the page of a release.

/** The part of each version, the newest first: `{ version, text }`. */
export function versionsIn(changelog) {
  const [, ...parts] = changelog.replaceAll('\r\n', '\n').split(/^## /m)
  return parts.map((part) => {
    const end = part.indexOf('\n')
    if (end === -1) return { version: part.trim(), text: '' }
    return { version: part.slice(0, end).trim(), text: part.slice(end).trim() }
  })
}

/** The page that the Help menu of the app opens. `version` is that of the app. */
export function changesPage(changelog, version) {
  const parts = versionsIn(changelog).map(
    (it) => `<h2>Version ${escape(it.version)}</h2>\n${toHtml(it.text)}`,
  )
  return `<!doctype html>
<html lang="en">
  <head>
    <meta charset="UTF-8" />
    <meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'" />
    <title>What's New</title>
    <style>
      :root { color-scheme: light dark; font-family: system-ui, sans-serif; }
      body { margin: 2rem auto; max-width: 42rem; padding: 0 1.5rem; line-height: 1.5; }
      li { margin: 0.4rem 0; }
    </style>
  </head>
  <body>
    <h1>What's new</h1>
    <p>You have version ${escape(version)} of Building Simulator.</p>
    ${parts.join('\n')}
  </body>
</html>
`
}

/** Knows only what CHANGELOG.md uses: paragraphs, lists of one level, bold text and code. */
function toHtml(text) {
  const html = []
  for (const block of text.split(/\n{2,}/).filter(Boolean)) {
    const items = block.split(/^- /m)
    if (items[0] !== '') html.push(`<p>${inline(items[0])}</p>`)
    const list = items.slice(1).map((it) => `<li>${inline(it)}</li>`)
    if (list.length > 0) html.push(`<ul>\n${list.join('\n')}\n</ul>`)
  }
  return html.join('\n')
}

function inline(text) {
  return escape(text.trim())
    .replace(/\*\*(.+?)\*\*/g, '<strong>$1</strong>')
    .replace(/`(.+?)`/g, '<code>$1</code>')
}

function escape(text) {
  return text.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;')
}
