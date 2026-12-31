// Measures on this computer whether the complete office holds 60x with the app open and its BMS
// running, and how many frames per second its 3D view has. Prints a table for docs/performance.md.
//
//   node scripts/speed-in-app.mjs                        ten minutes at 60x, and two for the 3D view
//   node scripts/speed-in-app.mjs --minutes 1            a shorter look
//   node scripts/speed-in-app.mjs --chip low-power       on the smaller of two graphics chips
//
// Plug in the power cable and close other programs first. It builds what it needs: run `npm ci` in
// app/ before the first time. A window opens. Leave it visible, and do not use the computer.

import { spawn, spawnSync } from 'node:child_process'
import { cpus, release, totalmem, type } from 'node:os'
import { join } from 'node:path'
import { parseArgs } from 'node:util'

const root = join(import.meta.dirname, '..')
const app = join(root, 'app')

const { values } = parseArgs({
  options: { minutes: { type: 'string', default: '10' }, chip: { type: 'string' } },
})
const minutes = Number(values.minutes)
if (!(minutes > 0)) {
  console.error('--minutes must be a number above 0')
  process.exit(2)
}
if (values.chip !== undefined && !['low-power', 'high-performance'].includes(values.chip)) {
  console.error('--chip must be low-power or high-performance')
  process.exit(2)
}

// npm and npx are .cmd files on Windows, which only start through a shell.
for (const [command, cwd] of [
  ['cargo build --release --package bsim-core --package bsim-bms', root],
  ['npm run build', app],
]) {
  console.log(`> ${command}`)
  const { status } = spawnSync(command, { cwd, shell: true, stdio: 'inherit' })
  if (status !== 0) process.exit(1)
}

const env = {
  ...process.env,
  BSIM_RELEASE: '1',
  BSIM_SPEED_MINUTES: String(minutes),
  ...(values.chip && { BSIM_SPEED_CHIP: values.chip }),
}
const command = 'npx playwright test --config e2e/speed/playwright.config.ts --reporter list'
console.log(`> ${command}`)
const child = spawn(command, { cwd: app, env, shell: true, stdio: ['ignore', 'pipe', 'inherit'] })
let output = ''
child.stdout.setEncoding('utf8').on('data', (text) => {
  output += text
  process.stdout.write(text)
})
child.on('close', (code) => {
  const measured = [...output.matchAll(/measured: (.*)/g)].map(([, it]) => it.trim())
  const processor = `${cpus()[0]?.model.trim()}, ${cpus().length} threads`
  const memory = `${Math.round(totalmem() / 2 ** 30)} GB`
  const rows = [`computer | ${processor}, ${memory}, ${type()} ${release()}`, ...measured]
  console.log(['', '| What | Measured |', '|---|---|', ...rows.map((it) => `| ${it} |`)].join('\n'))
  process.exit(code ?? 1)
})
