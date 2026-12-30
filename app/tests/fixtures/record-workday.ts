// Records how many people the core has in each room of the office on a workday, for tests that run
// without the core. Run it from app/, after `cargo build`. It takes about three minutes:
//
//   node tests/fixtures/record-workday.ts
//
// It writes office-workday.json: the first state in each hour of the first Monday.

import { writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { builtProgram, CoreProcess } from '../../src/main/core-process.ts'
import { SUBPROTOCOL, type ServerMessage } from '../../src/shared/api.ts'

const root = join(import.meta.dirname, '../../..')
const core = new CoreProcess(builtProgram(root, 'bsim-core'), [
  join(root, 'templates/office'),
  // Another building may run on this computer.
  ...['--modbus-port', '--bacnet-port', '--opcua-port'].flatMap((it) => [it, '0']),
])
const { port, key } = await core.start()
const socket = new WebSocket(`ws://127.0.0.1:${String(port)}`, [SUBPROTOCOL, key])

const hours: { time: string; people: Record<string, number> }[] = []
let people: Record<string, number> = {}
await new Promise<void>((resolve, reject) => {
  // Something may never happen after a change of the building. Then it must not wait for ever.
  const limit = setTimeout(() => {
    reject(new Error(`Still waiting after ${hours.at(-1)?.time ?? 'the start'}`))
  }, 600_000)
  socket.addEventListener('open', () => {
    socket.send(JSON.stringify({ id: 1, command: { type: 'set-mode', mode: { type: 'batch' } } }))
  })
  socket.addEventListener('message', ({ data }) => {
    const message = JSON.parse(data as string) as ServerMessage
    if (message.type === 'refused') reject(new Error(message.reason))
    if (message.type !== 'state') return
    // Later states have only what changed.
    people = { ...people, ...message.people_in_rooms }
    const { time } = message
    const last = hours.at(-1)
    if (last && time.slice(0, 13) === last.time.slice(0, 13)) return
    if (hours.length === 24) {
      clearTimeout(limit)
      resolve()
      return
    }
    hours.push({ time, people })
  })
})
socket.close()
await core.stop()

const file = join(import.meta.dirname, 'office-workday.json')
const lines = hours.map((it) => `  ${JSON.stringify(it)}`)
writeFileSync(file, `[\n${lines.join(',\n')}\n]\n`)
console.log(`${String(hours.length)} hours in ${file}`)
