// Makes what `npm run package` packs beside the app itself: the core, the BMS,
// what is new in each version, the known limits, and the licences.

import { spawnSync } from 'node:child_process'
import { join } from 'node:path'

const root = join(import.meta.dirname, '..')

// The systems in app/electron-builder.config.mjs. The programs are built for this computer, so
// another one would get programs that do not start.
const system = `${process.platform} ${process.arch}`
if (!['win32 x64', 'darwin arm64'].includes(system)) {
  console.error(`Packages are made on Windows x64 and on Apple Silicon. This is ${system}.`)
  process.exit(1)
}

run('cargo', [
  'build',
  '--release',
  '--locked',
  '--package=bsim-core',
  '--package=bsim-bms',
  // Otherwise they need the Visual C++ runtime, which a new Windows does not have.
  '--config=target.x86_64-pc-windows-msvc.rustflags=["-Ctarget-feature=+crt-static"]',
])
run(process.execPath, [join(root, 'scripts/write-changes.mjs')])
run(process.execPath, [join(root, 'scripts/write-licence-list.mjs')])

function run(command, args) {
  const { status, error } = spawnSync(command, args, { cwd: root, stdio: 'inherit' })
  if (status === 0) return
  if (error) console.error(`Cannot run ${command}: ${error.message}`)
  process.exit(1)
}
