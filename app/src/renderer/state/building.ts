import type {
  ActivityEntry,
  Model,
  PointId,
  PointValues,
  ServerMessage,
  State,
} from '../../shared/api'

type Message<Type extends ServerMessage['type']> = Extract<ServerMessage, { type: Type }>
export type StateMessage = Message<'state'>

/** The whole building at one moment. It never changes: the next moment is a new one. */
export interface Building extends Omit<State, 'model' | 'points' | 'activity'> {
  readonly model: Model
  readonly points: ReadonlyMap<PointId, PointValues>
  /** The whole activity list, the oldest first. */
  readonly activity: readonly ActivityEntry[]
}

/** The building right after the core has sent its model, with the first state. */
export function firstMoment(model: Model, message: StateMessage): Building {
  return nextMoment({ ...message, model, points: new Map(), activity: [] }, message)
}

/** Puts the news in `message` into the building as it was before. */
export function nextMoment(before: Building, message: StateMessage): Building {
  const { type, model: changes, points: changed, activity: added, ...now } = message
  const points = new Map([...before.points, ...Object.entries(changed)])
  if (changes?.points) {
    const left = new Set(changes.points.map(({ id }) => id))
    for (const id of points.keys()) if (!left.has(id)) points.delete(id)
  }
  return {
    ...now,
    model: changes ? { ...before.model, ...changes } : before.model,
    points,
    activity: added.length > 0 ? [...before.activity, ...added] : before.activity,
  }
}
