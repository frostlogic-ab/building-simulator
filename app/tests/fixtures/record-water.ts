// Records the tap water of the office, for tests that run without the core. Run it from app/, after
// `cargo build`:
//
//   node tests/fixtures/record-water.ts
//
// It writes office-water.jsonl: the model, and the state at a few moments. A state has only the points
// and the flows of the tap water, and of what warms it.

import { writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { builtProgram, CoreProcess } from '../../src/main/core-process.ts'
import { SUBPROTOCOL, type Command, type ServerMessage } from '../../src/shared/api.ts'

type State = Required<Pick<Extract<ServerMessage, { type: 'state' }>, 'flows'>> &
  Extract<ServerMessage, { type: 'state' }>

const root = join(import.meta.dirname, '../../..')
const office = join(root, 'templates/office')
const core = new CoreProcess(builtProgram(root, 'bsim-core'), [
  office,
  '--moment',
  join(office, 'moments/winter.json'),
  // Another building may run on this computer.
  '--modbus-port',
  '0',
  '--bacnet-port',
  '0',
])
const { port, key } = await core.start()

const KEPT =
  /^(water-main|hot-water-station|taps|district-heating|substation|[a-z0-9-]*-water-valve)/
const kept = <Value>(values: Record<string, Value>, pattern = KEPT) =>
  Object.fromEntries(Object.entries(values).filter(([id]) => pattern.test(id)))

let model: Extract<ServerMessage, { type: 'model' }> | undefined
let newest: State | undefined
const socket = new WebSocket(`ws://127.0.0.1:${String(port)}`, [SUBPROTOCOL, key])
socket.addEventListener('message', ({ data }) => {
  const message = JSON.parse(data as string) as ServerMessage
  if (message.type === 'model') model = message
  // Later states have only what changed.
  if (message.type === 'state') {
    newest = {
      ...message,
      points: { ...newest?.points, ...message.points },
      flows: message.flows ?? newest?.flows ?? {},
    }
  }
  if (message.type === 'refused') throw new Error(message.reason)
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

const hourOf = ({ time }: State) => Number(time.slice(11, 13))
const flowOf = ({ flows }: State, id: string) => Math.abs(flows[id]?.flow ?? 0)
const STREET = 'water-main-1/main/water'
/** All in one place, and one more. */
const TAPS = ['taps-1/kitchen', 'taps-1/basin', 'taps-1/toilet', 'taps-2/toilet'] as const

const first = await until(() => true)
send({ type: 'set-mode', mode: { type: 'fast', speed: 600 } })
// It starts at midnight, when nobody is there.
const night = await until(({ seconds }) => seconds > first.seconds + 120)
// Someone flushes a toilet in the first place, and nobody uses water in the other one.
const day = await until(
  (state) =>
    hourOf(state) >= 7 &&
    flowOf(state, 'taps-1/toilet/cold') > 0.02 &&
    flowOf(state, 'taps-2/toilet/cold') === 0,
)
send({ type: 'set-mode', mode: { type: 'fast', speed: 10 } })
for (const point of TAPS) send({ type: 'change-physically', point, value: true })
const open = await until((state) => flowOf(state, STREET) > 0.6)

/** The state a while after a valve was shut. */
async function without(valve: string, from: State): Promise<State> {
  send({ type: 'change-physically', point: valve, value: false })
  return until((state) => state.seconds > from.seconds + 30)
}
// The taps of the first place with only one of their waters
const [COLD, HOT] = ['floor-2-cold-water-valve/open', 'floor-2-hot-water-valve/open']
const hotOnly = await without(COLD, open)
send({ type: 'change-physically', point: COLD, value: true })
const coldOnly = await without(HOT, hotOnly)
send({ type: 'change-physically', point: HOT, value: true })
const again = await until(({ seconds }) => seconds > coldOnly.seconds + 30)
const shut = await without('hot-water-station-1/supply-valve', again)

if (!model) throw new Error('The core has sent no model')
const pipes = model.connections.filter(({ from, to }) => KEPT.test(from.id) && KEPT.test(to.id))
const flows = new RegExp(`${KEPT.source}|^(${pipes.map(({ id }) => id).join('|')})$`)
const short = (state: State) => ({
  ...state,
  points: kept(state.points),
  flows: kept(state.flows, flows),
  activity: [],
  programs: [],
})
const file = join(import.meta.dirname, 'office-water.jsonl')
const recorded = {
  model: {
    ...model,
    // These say nothing about water.
    network: [],
    constructions: [],
    window_types: [],
    stairs: [],
    points: model.points.filter(({ id }) => KEPT.test(id)),
  },
  night: short(night),
  day: short(day),
  open: short(open),
  hotOnly: short(hotOnly),
  coldOnly: short(coldOnly),
  shut: short(shut),
}
// One line for each, as `{"night":{…}}`
const lines = Object.entries(recorded).map(([name, it]) => JSON.stringify({ [name]: it }))
writeFileSync(file, `${lines.join('\n')}\n`)
socket.close()
await core.stop()
for (const [name, { time, flows: all }] of Object.entries({
  night,
  day,
  open,
  hotOnly,
  coldOnly,
  shut,
})) {
  console.log(name, time, all[STREET]?.flow)
}
