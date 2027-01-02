import type {
  ActivityEntry,
  ElectricFlow,
  Flow,
  LinkMessage,
  Model,
  PointId,
  PointValues,
  Priorities,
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
  | 'model'
  | 'points'
  | 'priorities'
  | 'flows'
  | 'electricity'
  | 'tripped'
  | 'without_power'
  | 'room_temperatures'
  | 'people_in_rooms'
  | 'activity'
  | 'programs'
> {
  readonly model: Model
  readonly points: ReadonlyMap<PointId, PointValues>
  /**
   * What is asked of the points that the network may write, by priority. It is empty in a recording,
   * which does not have it.
   */
  readonly priorities: ReadonlyMap<PointId, Priorities>
  /**
   * What truly passes each duct, pipe and part. A duct or a pipe has the id of its connection, and
   * a part is, for example, `ahu-1/coil/water`.
   */
  readonly flows: ReadonlyMap<string, Flow>
  /**
   * What truly passes each cable, breaker and meter. A cable has the id of its connection, and a
   * breaker is, for example, `main-board-1/breaker-2`. It is empty without an electricity supply.
   */
  readonly electricity: ReadonlyMap<string, ElectricFlow>
  /** The breakers that switched themselves off, by the point of their handle. */
  readonly tripped: ReadonlySet<PointId>
  /** The equipment that needs electricity and gets none. */
  readonly withoutPower: ReadonlySet<string>
  /** The true temperature of the air in °C, by the id of the room. */
  readonly roomTemperatures: ReadonlyMap<string, number>
  /**
   * How many people are in each room now, by its id. A recording from before the core told this has
   * none: see `peopleIn`.
   */
  readonly peopleInRooms: ReadonlyMap<string, number>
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
      priorities: new Map(),
      flows: new Map(),
      electricity: new Map(),
      tripped: new Set(),
      withoutPower: new Set(),
      roomTemperatures: new Map(),
      peopleInRooms: new Map(),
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
    priorities,
    flows,
    electricity,
    tripped = [],
    without_power: withoutPower = [],
    room_temperatures: temperatures,
    people_in_rooms: people,
    refrigerant_circuits: circuits = before.refrigerant_circuits,
    frost = before.frost,
    cases = before.cases,
    activity: added,
    programs,
    ...now
  } = message
  const points = new Map([...before.points, ...Object.entries(changed)])
  if (changes?.points) {
    const left = new Set(changes.points.map(({ id }) => id))
    for (const id of points.keys()) if (!left.has(id)) points.delete(id)
  }
  // With a change of the model come all flows and priorities, so that none of a duct that
  // is gone stays.
  const flowsBefore = changes ? [] : before.flows
  const prioritiesBefore = changes ? [] : before.priorities
  return {
    ...now,
    // The core tells of these only when something in them has changed.
    ...(circuits && { refrigerant_circuits: circuits }),
    ...(frost && { frost }),
    ...(cases && { cases }),
    model: changes ? { ...before.model, ...changes } : before.model,
    points,
    priorities:
      priorities || changes
        ? new Map([...prioritiesBefore, ...Object.entries(priorities ?? {})])
        : before.priorities,
    flows:
      flows || changes ? new Map([...flowsBefore, ...Object.entries(flows ?? {})]) : before.flows,
    electricity:
      electricity || changes
        ? new Map([...(changes ? [] : before.electricity), ...Object.entries(electricity ?? {})])
        : before.electricity,
    tripped: new Set(tripped),
    withoutPower: new Set(withoutPower),
    roomTemperatures: temperatures
      ? new Map([...before.roomTemperatures, ...Object.entries(temperatures)])
      : before.roomTemperatures,
    peopleInRooms: people
      ? new Map([...before.peopleInRooms, ...Object.entries(people)])
      : before.peopleInRooms,
    programs: programs.map((it) => withNews(it, before.programs)),
    activity: added.length > 0 ? [...before.activity, ...added] : before.activity,
  }
}

/**
 * The building after it has gone back to a kept moment. `message` has everything, as the first one
 * has. Only what programs have said is still there. The model is the same one if it did not change.
 */
export function momentGoneBackTo(before: Building, message: StateMessage): Building {
  const nothing = {
    points: new Map(),
    priorities: new Map(),
    flows: new Map(),
    electricity: new Map(),
    roomTemperatures: new Map(),
    peopleInRooms: new Map(),
    activity: [],
  }
  const { refrigerant_circuits: _circuits, frost: _frost, cases: _cases, ...others } = before
  return nextMoment({ ...others, ...nothing }, message)
}

/**
 * Names the BMS wherever it says who wrote. The core cannot tell it from other programs: it knows
 * each of them by its address. `bms` has the addresses of the BMS. It is the same building when the
 * BMS is nowhere in it.
 */
export function withBms(building: Building, bms: ReadonlySet<string>): Building {
  const isBms = ({ who }: { readonly who: string }) => bms.has(who)
  const named = <Item extends { readonly who: string }>(items: readonly Item[]): Item[] =>
    items.map((it) => (isBms(it) ? { ...it, who: 'BMS' } : it))
  const { activity, priorities } = building
  const inActivity = activity.some(isBms)
  const inPriorities = [...priorities.values()].some(({ written }) => written.some(isBms))
  if (!inActivity && !inPriorities) return building
  return {
    ...building,
    activity: inActivity ? named(activity) : activity,
    priorities: inPriorities
      ? new Map([...priorities].map(([id, it]) => [id, { ...it, written: named(it.written) }]))
      : priorities,
  }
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
