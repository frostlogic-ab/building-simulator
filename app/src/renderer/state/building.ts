import type {
  ActivityEntry,
  Flow,
  LinkMessage,
  Model,
  PointId,
  PointValues,
  Program,
  ServerMessage,
  State,
} from '../../shared/api'

type Message<Type extends ServerMessage['type']> = Extract<ServerMessage, { type: Type }>
export type StateMessage = Message<'state'>

/** How many of the last lines of a program are kept. The core keeps as many. */
const KEPT_OUTPUT = 200

/** The same for what it and the core have said to each other. */
const KEPT_MESSAGES = 20

/** A program of your own that runs a piece of equipment, with the last that it printed and said. */
export interface OwnProgram extends Omit<Program, 'new_output' | 'new_messages'> {
  /** The last lines. It is the same list as long as nothing new was printed. */
  readonly output: readonly string[]
  /** The last messages both ways, the oldest first. It is the same list until there is a new one. */
  readonly messages: readonly LinkMessage[]
}

/** The whole building at one moment. It never changes: the next moment is a new one. */
export interface Building extends Omit<
  State,
  'model' | 'points' | 'flows' | 'room_temperatures' | 'activity' | 'programs'
> {
  readonly model: Model
  readonly points: ReadonlyMap<PointId, PointValues>
  /**
   * What truly passes each duct, pipe and part. A duct or a pipe has the id of its connection, and
   * a part is, for example, `ahu-1/coil/water`.
   */
  readonly flows: ReadonlyMap<string, Flow>
  /** The true temperature of the air in °C, by the id of the room. */
  readonly roomTemperatures: ReadonlyMap<string, number>
  readonly programs: readonly OwnProgram[]
  /** The whole activity list, the oldest first. */
  readonly activity: readonly ActivityEntry[]
}

/** The building right after the core has sent its model, with the first state. */
export function firstMoment(model: Model, message: StateMessage): Building {
  return nextMoment(
    {
      ...message,
      model,
      points: new Map(),
      flows: new Map(),
      roomTemperatures: new Map(),
      activity: [],
      programs: [],
    },
    message,
  )
}

/** Puts the news in `message` into the building as it was before. */
export function nextMoment(before: Building, message: StateMessage): Building {
  const {
    type,
    model: changes,
    points: changed,
    flows,
    room_temperatures: temperatures,
    activity: added,
    programs,
    ...now
  } = message
  const points = new Map([...before.points, ...Object.entries(changed)])
  if (changes?.points) {
    const left = new Set(changes.points.map(({ id }) => id))
    for (const id of points.keys()) if (!left.has(id)) points.delete(id)
  }
  // With a change of the model come all flows, so that none of a duct that is gone stays.
  const flowsBefore = changes ? [] : before.flows
  return {
    ...now,
    model: changes ? { ...before.model, ...changes } : before.model,
    points,
    flows:
      flows || changes ? new Map([...flowsBefore, ...Object.entries(flows ?? {})]) : before.flows,
    roomTemperatures: temperatures
      ? new Map([...before.roomTemperatures, ...Object.entries(temperatures)])
      : before.roomTemperatures,
    programs: programs.map((it) => withNews(it, before.programs)),
    activity: added.length > 0 ? [...before.activity, ...added] : before.activity,
  }
}

/**
 * The building after it has gone back to a kept moment. `message` has everything, as the first one
 * has. Only what programs have said is still there. The model is the same one if it did not change.
 */
export function momentGoneBackTo(before: Building, message: StateMessage): Building {
  const nothing = { points: new Map(), flows: new Map(), roomTemperatures: new Map(), activity: [] }
  return nextMoment({ ...before, ...nothing }, message)
}

/**
 * Names the BMS in the activity list. The core cannot tell it from other programs: it knows each of
 * them by its address. `bms` has the addresses of the BMS.
 */
export function withBms(
  activity: readonly ActivityEntry[],
  bms: ReadonlySet<string>,
): readonly ActivityEntry[] {
  if (!activity.some(({ who }) => bms.has(who))) return activity
  return activity.map((entry) => (bms.has(entry.who) ? { ...entry, who: 'BMS' } : entry))
}

function withNews(
  { new_output: lines = [], new_messages: said = [], ...program }: Program,
  before: readonly OwnProgram[],
): OwnProgram {
  const { output = [], messages = [] } =
    before.find((it) => it.equipment === program.equipment) ?? {}
  return {
    ...program,
    output: lines.length > 0 ? [...output, ...lines].slice(-KEPT_OUTPUT) : output,
    messages: said.length > 0 ? [...messages, ...said].slice(-KEPT_MESSAGES) : messages,
  }
}
