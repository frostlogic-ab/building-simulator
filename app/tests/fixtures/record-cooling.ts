// Records the cooling of the office, for tests that run without the core. Run it from app/, after
// `cargo build`. It takes about a minute:
//
//   node tests/fixtures/record-cooling.ts
//
// It writes office-cooling.jsonl: the model, and the state at a few moments. Both have only the
// equipment that cools, with its points, its pipes and its rooms.

import { writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { builtProgram, CoreProcess } from '../../src/main/core-process.ts'
import { SUBPROTOCOL, type Command, type ServerMessage } from '../../src/shared/api.ts'

type State = Extract<ServerMessage, { type: 'state' }>
type Model = Extract<ServerMessage, { type: 'model' }>

const root = join(import.meta.dirname, '../../..')
const office = join(root, 'templates/office')
const core = new CoreProcess(builtProgram(root, 'bsim-core'), [
  office,
  '--moment',
  // In summer the air is moist, and the chiller has something to do.
  join(office, 'moments/summer.json'),
  // Another building may run on this computer.
  ...['--modbus-port', '--bacnet-port', '--opcua-port'].flatMap((it) => [it, '0']),
])
const { port, key } = await core.start()

let model: Model | undefined
let newest: State | undefined
const socket = new WebSocket(`ws://127.0.0.1:${String(port)}`, [SUBPROTOCOL, key])
socket.addEventListener('message', ({ data }) => {
  const message = JSON.parse(data as string) as ServerMessage
  if (message.type === 'model') model = message
  if (message.type === 'refused') throw new Error(message.reason)
  if (message.type !== 'state') return
  // Later states have only what changed.
  newest = {
    ...message,
    points: { ...newest?.points, ...message.points },
    flows: { ...newest?.flows, ...message.flows },
    room_temperatures: { ...newest?.room_temperatures, ...message.room_temperatures },
    refrigerant_circuits: message.refrigerant_circuits ?? newest?.refrigerant_circuits ?? [],
    frost: message.frost ?? newest?.frost ?? {},
  }
})

let sent = 0
const send = (command: Command) => {
  socket.send(JSON.stringify({ id: ++sent, command }))
}

/** The next state that is as wanted. */
async function until(isWanted: (state: State) => boolean): Promise<State> {
  for (;;) {
    if (newest && isWanted(newest)) return newest
    await new Promise((resolve) => {
      socket.addEventListener('message', resolve, { once: true })
    })
  }
}

const COIL = 'evaporator-2/coil'
const frostOn = (state: State) => state.frost?.[COIL]?.mass ?? 0
const isDefrosting = ({ points }: State) => points['evaporator-2/defrosting']?.measured === true
const flowIn = ({ refrigerant_circuits: circuits = [] }: State, equipment: string, part: string) =>
  circuits
    .flatMap(({ flows }) => flows)
    .find(({ through: it }) => {
      return it.type === 'part' && it.equipment === equipment && it.part === part
    })?.flow ?? 0

// Something may never happen after a change of the building. Then it must not wait for ever.
const limit = setTimeout(() => {
  throw new Error(`Still waiting at ${newest?.time ?? 'the start'}`)
}, 170_000)
await until(() => true)
send({ type: 'set-mode', mode: { type: 'batch' } })
// Until the chiller and the freezer room are cooled, and there is some frost in there.
const running = await until(
  (state) =>
    frostOn(state) > 0.02 &&
    flowIn(state, 'chiller-1', 'compressor') > 30 &&
    flowIn(state, 'refrigeration-plant-1', 'frozen-compressor') > 1,
)
send({ type: 'set-mode', mode: { type: 'fast', speed: 30 } })
send({ type: 'write', point: 'chiller-1/auto', value: false })
send({ type: 'write', point: 'evaporator-2/start-defrost', value: true })
const defrosting = await until(
  (state) => isDefrosting(state) && frostOn(state) < frostOn(running) / 2,
)
const stopped = await until(
  (state) =>
    Math.abs(flowIn(state, 'chiller-1', 'compressor')) < 0.01 &&
    state.seconds > running.seconds + 1200,
)
if (!model) throw new Error('The core has sent no model')
clearTimeout(limit)
socket.close()
await core.stop()

const COOLS =
  /^(chiller|buffer-tank|dry-cooler|refrigeration-plant|evaporator|room-cooler|server-rack|chilled-beam-[45]|cold-water-pump)/
const equipment = model.equipment.filter(({ id }) => COOLS.test(id))
const kept = new Set(equipment.map(({ id }) => id))
const connections = model.connections.filter(
  ({ medium, from, to }) =>
    ['air', 'water', 'refrigerant'].includes(medium) &&
    [from.id, to.id].every((id) => kept.has(id) || id === 'outdoor'),
)
const pipes = new Set(connections.map(({ id }) => id))
const only = <Value>(values: Record<string, Value> = {}) =>
  Object.fromEntries(
    Object.entries(values).filter(([id]) => pipes.has(id) || kept.has(id.split('/')[0] ?? '')),
  )
const short = (state: State) => {
  const { priorities: _priorities, electricity: _electricity, ...rest } = state
  return {
    ...rest,
    points: only(state.points),
    flows: only(state.flows),
    activity: [],
    programs: [],
  }
}
const inUse = new Set(equipment.map(({ room }) => room))
const recorded = {
  model: {
    ...model,
    equipment,
    connections,
    rooms: model.rooms.filter(({ id }) => inUse.has(id)),
    points: model.points.filter(({ id }) => kept.has(id.split('/')[0] ?? '')),
    // These say nothing about cooling.
    network: [],
    constructions: [],
    window_types: [],
    stairs: [],
  },
  running: short(running),
  defrosting: short(defrosting),
  stopped: short(stopped),
}
// One line for each, as `{"running":{…}}`
const lines = Object.entries(recorded).map(([name, it]) => JSON.stringify({ [name]: it }))
writeFileSync(join(import.meta.dirname, 'office-cooling.jsonl'), `${lines.join('\n')}\n`)
for (const [name, state] of Object.entries({ running, defrosting, stopped })) {
  console.log(name, state.time, frostOn(state), flowIn(state, 'chiller-1', 'compressor'))
}
