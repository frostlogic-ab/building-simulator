import type {
  ActivityEntry,
  Flow,
  Model,
  PointId,
  PointValues,
  ServerMessage,
  State,
} from '../../shared/api'

type Message<Type extends ServerMessage['type']> = Extract<ServerMessage, { type: Type }>
export type StateMessage = Message<'state'>

/** The whole building at one moment. It never changes: the next moment is a new one. */
export interface Building extends Omit<State, 'model' | 'points' | 'flows' | 'activity'> {
  readonly model: Model
  readonly points: ReadonlyMap<PointId, PointValues>
  /**
   * What truly passes each duct, pipe and part. A duct or a pipe has the id of its connection, and
   * a part is, for example, `ahu-1/coil/water`.
   */
  readonly flows: ReadonlyMap<string, Flow>
  /** The whole activity list, the oldest first. */
  readonly activity: readonly ActivityEntry[]
}

/** The building right after the core has sent its model, with the first state. */
export function firstMoment(model: Model, message: StateMessage): Building {
  return nextMoment(
    { ...message, model, points: new Map(), flows: new Map(), activity: [] },
    message,
  )
}

/** Puts the news in `message` into the building as it was before. */
export function nextMoment(before: Building, message: StateMessage): Building {
  const { type, model: changes, points: changed, flows, activity: added, ...now } = message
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
    activity: added.length > 0 ? [...before.activity, ...added] : before.activity,
  }
}
