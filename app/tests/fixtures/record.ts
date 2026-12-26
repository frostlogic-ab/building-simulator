// Records what the core and the app say to each other, for tests that run without the core.
// Run it from app/, after `cargo build`:
//
//   node tests/fixtures/record.ts
//
// It writes one-room.jsonl. Each line has the time in milliseconds since the first message, and
// either a message of the core (`received`) or a command to it (`sent`).

import { writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { builtProgram, CoreProcess } from '../../src/main/core-process.ts'
import { SUBPROTOCOL, type Command } from '../../src/shared/api.ts'

/** The commands, each with how long to go on after it, in milliseconds. */
const STEPS: [Command, number][] = [
  [{ type: 'set-mode', mode: { type: 'fast', speed: 60 } }, 700],
  [{ type: 'set-hand', point: 'ahu-1/heating-valve', value: 80 }, 1000],
  [{ type: 'write', point: 'ahu-1/fan-speed-setpoint', value: 60 }, 700],
  // Refused, because it is a sensor.
  [{ type: 'write', point: 'ahu-1/supply-air', value: 20 }, 100],
  [{ type: 'set-auto', point: 'ahu-1/heating-valve' }, 1000],
  [{ type: 'set-mode', mode: { type: 'paused' } }, 300],
]

const root = join(import.meta.dirname, '../../..')
const core = new CoreProcess(builtProgram(root, 'bsim-core'), [
  join(root, 'buildings/one-room'),
  // Another building may run on this computer.
  '--modbus-port',
  '0',
  '--bacnet-port',
  '0',
  '--opcua-port',
  '0',
])
const { port, key } = await core.start()

const lines: string[] = []
let start: number | undefined
function record(what: 'sent' | 'received', message: string): void {
  start ??= performance.now()
  const at = Math.round(performance.now() - start)
  lines.push(`{"at":${String(at)},"${what}":${message}}\n`)
}

const socket = new WebSocket(`ws://127.0.0.1:${String(port)}`, [SUBPROTOCOL, key])
socket.addEventListener('message', ({ data }) => {
  record('received', data as string)
})
await new Promise((resolve, reject) => {
  socket.addEventListener('message', resolve, { once: true })
  socket.addEventListener('error', () => {
    reject(new Error('The core refused the connection'))
  })
})

await sleep(500)
for (const [index, [command, pause]] of STEPS.entries()) {
  const message = JSON.stringify({ id: index + 1, command })
  record('sent', message)
  socket.send(message)
  await sleep(pause)
}

// Nothing that comes while the core ends belongs to the recording.
const file = join(import.meta.dirname, 'one-room.jsonl')
writeFileSync(file, lines.join(''))
socket.close()
await core.stop()
console.log(`${String(lines.length)} messages in ${file}`)
