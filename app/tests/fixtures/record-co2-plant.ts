// Records the CO₂ plant of the supermarket, for tests that run without the core. Run it from app/,
// after `cargo build`. It takes about a minute:
//
//   node tests/fixtures/record-co2-plant.ts
//
// It writes store-cooling.jsonl: the model, and the state on a mild day, on a hot one, and some time
// after the plant was switched off. Both have only the plant, its cooler on the roof, and a few of
// the cabinets and cold rooms.

import { writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { builtProgram, CoreProcess } from '../../src/main/core-process.ts'
import {
  SUBPROTOCOL,
  type Command,
  type RefrigerantCircuit,
  type ServerMessage,
} from '../../src/shared/api.ts'

type State = Extract<ServerMessage, { type: 'state' }>
type Model = Extract<ServerMessage, { type: 'model' }>

const root = join(import.meta.dirname, '../../..')
const store = join(root, 'templates/supermarket')
const core = new CoreProcess(builtProgram(root, 'bsim-core'), [
  store,
  '--moment',
  join(store, 'moments/summer.json'),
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

const PLANT = 'cr-1'
/** One of each kind that the plant cools. */
const KEPT = new Set([PLANT, 'gc-1', 'mc-1', 'mc-19', 'dc-1', 'fi-1', 'fc-1', 'ev-1', 'ev-2'])
const measured = ({ points }: State, name: string) => Number(points[`${PLANT}/${name}`]?.measured)
const outdoors = (value: number) => {
  send({ type: 'change-physically', point: 'outdoor/temperature', value })
}
/** The temperature outdoors changes in ten minutes, and the plant follows it. */
const settled = async (isWanted: (state: State) => boolean) => {
  const { seconds } = await until(() => true)
  return until((state) => state.seconds > seconds + 2400 && isWanted(state))
}
const bothRun = (state: State) =>
  measured(state, 'chilled-1') > 30 && measured(state, 'frozen-1') > 30

const limit = setTimeout(() => {
  throw new Error(`Still waiting at ${newest?.time ?? 'the start'}`)
}, 170_000)
await until(() => true)
outdoors(8)
send({ type: 'set-mode', mode: { type: 'fast', speed: 120 } })
const mild = await settled((state) => bothRun(state) && measured(state, 'high-pressure') < 60)
outdoors(32)
const hot = await settled((state) => bothRun(state) && measured(state, 'high-pressure') > 80)
send({ type: 'write', point: `${PLANT}/on`, value: false })
const stopped = await until((state) => state.seconds > hot.seconds + 900)
if (!model) throw new Error('The core has sent no model')
clearTimeout(limit)
socket.close()
await core.stop()

const equipment = model.equipment.filter(({ id }) => KEPT.has(id))
const connections = model.connections.filter(
  ({ medium, from, to }) =>
    ['air', 'refrigerant'].includes(medium) &&
    [from.id, to.id].every((id) => KEPT.has(id) || id === 'outdoor'),
)
const pipes = new Set(connections.map(({ id }) => id))
/** Also the weather, which the cooler on the roof has a control for. */
const hasPoint = (id: string) => KEPT.has(id.split('/')[0] ?? '') || id === 'outdoor/temperature'
const only = <Value>(values: Record<string, Value> = {}) =>
  Object.fromEntries(Object.entries(values).filter(([id]) => pipes.has(id) || hasPoint(id)))
const onlyOf = (circuit: RefrigerantCircuit): RefrigerantCircuit => ({
  ...circuit,
  places: circuit.places.filter(({ at }) => KEPT.has(at.equipment)),
  flows: circuit.flows.filter(({ through }) =>
    through.type === 'pipe' ? pipes.has(through.connection) : KEPT.has(through.equipment),
  ),
})
const short = (state: State) => {
  const { priorities: _priorities, electricity: _electricity, ...rest } = state
  return {
    ...rest,
    points: only(state.points),
    flows: only(state.flows),
    frost: only(state.frost),
    refrigerant_circuits: (state.refrigerant_circuits ?? []).map(onlyOf),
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
    points: model.points.filter(({ id }) => hasPoint(id)),
    // These say nothing about the plant.
    network: [],
    constructions: [],
    window_types: [],
    stairs: [],
  },
  mild: short(mild),
  hot: short(hot),
  stopped: short(stopped),
}
// One line for each, as `{"mild":{…}}`
const lines = Object.entries(recorded).map(([name, it]) => JSON.stringify({ [name]: it }))
writeFileSync(join(import.meta.dirname, 'store-cooling.jsonl'), `${lines.join('\n')}\n`)
for (const [name, state] of Object.entries({ mild, hot, stopped })) {
  console.log(name, state.time, measured(state, 'high-pressure'), measured(state, 'chilled-1'))
}
