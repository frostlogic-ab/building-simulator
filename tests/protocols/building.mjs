// Starts a building for the tests with clients from others.

import assert from 'node:assert/strict'
import { execFile, execFileSync, spawn } from 'node:child_process'
import { existsSync, mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { createInterface } from 'node:readline'
import { promisify } from 'node:util'

const root = join(import.meta.dirname, '../..')
const core = join(
  root,
  'target/debug',
  process.platform === 'win32' ? 'bsim-core.exe' : 'bsim-core',
)
const KEY = 'a-key-for-tests-with-40-characters-in-it'
const PORTS = ['modbus', 'bacnet', 'opcua', 'link'].flatMap((it) => [`--${it}-port`, '0'])

export const office = join(root, 'templates/office')
export const TIME = { timeout: 180_000 }

/** What the core says about each device of `building`, over one protocol or over all of them. */
export function addressesOf(building, protocol) {
  assert.ok(existsSync(core), 'Run `cargo build -p bsim-core` first.')
  const options = ['--format', 'json', ...(protocol ? ['--protocol', protocol] : [])]
  return JSON.parse(execFileSync(core, ['addresses', building, ...options], { encoding: 'utf8' }))
}

/** Starts to serve `building` at free ports: another one may run on this computer. */
export async function serve(building) {
  // The settings of whoever runs this stay as they are.
  const user = mkdtempSync(join(tmpdir(), 'bsim-user-'))
  const program = spawn(core, ['serve', building, ...PORTS], {
    stdio: ['pipe', 'pipe', 'inherit'],
    env: { ...process.env, BSIM_USER_FOLDER: user },
  })
  const ended = new Promise((resolve) => program.once('exit', resolve))
  program.stdin.write(`${KEY}\n`)
  const lines = createInterface(program.stdout)[Symbol.asyncIterator]()
  const { value: api } = await lines.next()
  return {
    api,
    lines,
    user,
    async end() {
      // It ends by itself then.
      program.stdin.end()
      await ended
      rmSync(user, { recursive: true, force: true })
    },
  }
}

/** Runs the building fast for so many simulated seconds, as the app would, and then in real time. */
export async function runFor(seconds, api) {
  const app = await connect(api)
  app.setMode({ type: 'fast', speed: 600 })
  await app.until((state) => state.seconds >= seconds)
  app.setMode({ type: 'live' })
  app.close()
}

/** A connection to the local API, as the app has one. */
export async function connect(api) {
  const socket = new WebSocket(`ws://127.0.0.1:${api}`, ['building-simulator', KEY])
  let id = 0
  let failed
  const waiting = new Set()
  const fail = (text) => () => {
    failed ??= new Error(text)
    for (const it of waiting) it.reject(failed)
  }
  socket.onerror = fail('The local API does not answer.')
  socket.onclose = fail('The local API has closed the connection.')
  socket.onmessage = ({ data }) => {
    const message = JSON.parse(data)
    if (message.type !== 'state') return
    for (const it of waiting) if (it.isEnough(message)) it.resolve(message)
  }
  await new Promise((resolve, reject) => {
    waiting.add({ reject, isEnough: () => false })
    socket.onopen = resolve
  })
  waiting.clear()
  return {
    setMode: (mode) =>
      socket.send(JSON.stringify({ id: ++id, command: { type: 'set-mode', mode } })),
    /** Waits for a state of the building that is enough, and gives it. */
    until: (isEnough) =>
      new Promise((resolve, reject) => {
        if (failed) return reject(failed)
        waiting.add({ resolve, reject, isEnough })
      }),
    close() {
      socket.onclose = null
      socket.close()
    },
  }
}

/** Runs a client in Python and gives what it saw. uv gets all that the client needs. */
export async function see(client, argument) {
  const script = join(import.meta.dirname, client)
  const run = ['run', '--quiet', '--locked', '--script', script, argument]
  const { stdout } = await promisify(execFile)('uv', run, { encoding: 'utf8', ...TIME })
  return JSON.parse(stdout)
}
