// Records the small building with one cabinet of each kind, for tests that run without the core. Run it
// from app/, after `cargo build`. It takes about a minute:
//
//   node tests/fixtures/record-cabinets.ts
//
// It writes cabinets.jsonl: the model, and the state at a few moments. Both have only the cabinets and the
// coolers, with their points, their pipes and their rooms.

import { writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { builtProgram, CoreProcess } from '../../src/main/core-process.ts'
import { SUBPROTOCOL, type Command, type ServerMessage } from '../../src/shared/api.ts'

type State = Extract<ServerMessage, { type: 'state' }>
type Model = Extract<ServerMessage, { type: 'model' }>

const root = join(import.meta.dirname, '../../..')
const core = new CoreProcess(builtProgram(root, 'bsim-core'), [
  join(root, 'buildings/cabinets'),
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
    cases: message.cases ?? newest?.cases ?? {},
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

const DEFROSTS = 'tall-freezer-1'
const STOPS = 'meat-cabinet'
const frostOn = (state: State) => state.frost?.[`${DEFROSTS}/coil`]?.mass ?? 0
const numberOf = ({ points }: State, point: string): number => {
  const value = points[point]?.true_value ?? points[point]?.measured
  return typeof value === 'number' ? value : NaN
}
const after = (state: State, hours: number) => (it: State) =>
  it.seconds >= state.seconds + hours * 3600

// Something may never happen after a change of the building. Then it must not wait for ever.
const limit = setTimeout(() => {
  throw new Error(`Still waiting at ${newest?.time ?? 'the start'}`)
}, 110_000)
const first = await until(() => true)
send({ type: 'set-mode', mode: { type: 'batch' } })
const settled = await until(after(first, 3))
// In normal use, with frost on each coil and no defrost
const running = await until(
  (state) =>
    after(settled, 0)(state) &&
    frostOn(state) > 0.1 &&
    Object.keys(state.points)
      .filter((point) => point.endsWith('/defrost'))
      .every((point) => state.points[point]?.measured === 1),
)
send({ type: 'set-mode', mode: { type: 'fast', speed: 60 } })
send({ type: 'write', point: `${DEFROSTS}/start-defrost`, value: true })
const defrosting = await until(
  (state) =>
    state.points[`${DEFROSTS}/defrost`]?.measured === 2 && frostOn(state) < frostOn(running) / 2,
)
send({ type: 'write', point: `${STOPS}/on`, value: false })
// Warm air from the room comes in, and leaves its water on the cold glass.
send({ type: 'change-physically', point: 'freezer-island-1/doors-held-open', value: true })
// Its night blind then comes down.
send({ type: 'write', point: 'drinks-cabinet/lights-on', value: false })
const stopped = await until(after(defrosting, 0.25))
send({ type: 'set-mode', mode: { type: 'batch' } })
const tooWarm = await until((state) => numberOf(state, `${STOPS}/goods`) > 5)
if (!model) throw new Error('The core has sent no model')
clearTimeout(limit)
socket.close()
await core.stop()

const equipment = model.equipment.filter(({ type }) => /cabinet|counter|freezer|cooler/.test(type))
const kept = new Set(equipment.map(({ id }) => id))
const connections = model.connections.filter(
  ({ medium, from, to }) => medium === 'refrigerant' && (kept.has(from.id) || kept.has(to.id)),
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
    // These say nothing about cabinets.
    network: [],
    constructions: [],
    window_types: [],
    stairs: [],
  },
  running: short(running),
  defrosting: short(defrosting),
  stopped: short(stopped),
  tooWarm: short(tooWarm),
}
// One line for each, as `{"running":{…}}`
const lines = Object.entries(recorded).map(([name, it]) => JSON.stringify({ [name]: it }))
writeFileSync(join(import.meta.dirname, 'cabinets.jsonl'), `${lines.join('\n')}\n`)
for (const [name, state] of Object.entries({ running, defrosting, stopped, tooWarm })) {
  const { time } = state
  console.log(name, time, frostOn(state), numberOf(state, `${STOPS}/goods`), state.cases)
}
