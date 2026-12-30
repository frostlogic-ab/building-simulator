// Builds what the app needs and opens it with hot reload, from a fresh clone too.
//
//   npm start

import { spawnSync } from 'node:child_process'
import { existsSync } from 'node:fs'
import { createServer } from 'node:net'
import { join } from 'node:path'

const root = join(import.meta.dirname, '..')
const app = join(root, 'app')

/** Each Modbus device has a port of its own, from the first one up. The office uses almost 40. */
const PORTS = 60
/** The usual first port, and others to try when a program already has one of those that follow it. */
const FIRST_PORTS = [5021, 5100, 5200, 5400]

function run(command, cwd, env = process.env) {
  console.log(`\n> ${command}`)
  // npm is a .cmd file on Windows, which only starts through a shell.
  const { status } = spawnSync(command, { cwd, env, stdio: 'inherit', shell: true })
  if (status !== 0) process.exit(status ?? 1)
}

function isFree(port) {
  return new Promise((resolve) => {
    const server = createServer()
    server.once('error', () => resolve(false))
    server.listen({ port, host: '127.0.0.1', exclusive: true }, () => {
      server.close(() => resolve(true))
    })
  })
}

async function firstTaken(first) {
  for (let port = first; port < first + PORTS; port++) {
    if (!(await isFree(port))) return port
  }
  return undefined
}

/** On Windows, a service of the system often has port 5040, which the office needs too. */
async function modbusPort() {
  for (const first of FIRST_PORTS) {
    const taken = await firstTaken(first)
    if (taken === undefined) return first
    console.log(
      `Another program uses port ${taken}, so the Modbus devices cannot begin at ${first}.`,
    )
  }
  // Any that are free.
  return 0
}

// npm writes this file last, so without it the packages are missing or incomplete.
if (!existsSync(join(app, 'node_modules/.package-lock.json'))) run('npm ci', app)
run('node scripts/trim-build.mjs', root)
run('cargo build', root)

const env = { ...process.env }
if (!env.BSIM_MODBUS_PORT) {
  const port = await modbusPort()
  if (port !== FIRST_PORTS[0]) {
    console.log(`They begin at ${port || 'any free port'} instead. Set BSIM_MODBUS_PORT to choose.`)
    env.BSIM_MODBUS_PORT = String(port)
  }
}
run('npm run dev', app, env)
