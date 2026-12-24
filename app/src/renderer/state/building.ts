import type {
  ActivityEntry,
  Flow,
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

/** A program of your own that runs a piece of equipment, with the last lines that it printed. */
export interface OwnProgram extends Omit<Program, 'new_output'> {
  /** It is the same list as long as nothing new was printed. */
  readonly output: readonly string[]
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
    programs: programs.map((it) => withOutput(it, before.programs)),
    activity: added.length > 0 ? [...before.activity, ...added] : before.activity,
  }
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

function withOutput(
  { new_output: added = [], ...program }: Program,
  before: readonly OwnProgram[],
): OwnProgram {
  const output = before.find((it) => it.equipment === program.equipment)?.output ?? []
  return {
    ...program,
    output: added.length > 0 ? [...output, ...added].slice(-KEPT_OUTPUT) : output,
  }
}
