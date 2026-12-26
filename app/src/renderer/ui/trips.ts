import type { PointId } from '../../shared/api'
import { breakersIn } from '../equipment/electricity'
import { typeOf } from '../equipment/type'
import type { Building } from '../state/building'
import type { Store } from '../state/store'
import type { Say } from './changes'
import { whatIsBehind } from './details/controls'
import { tripHint } from './details/hints'
import { nameIn, spaced } from './details/words'

/** Says it when a breaker opens by itself, and what stops then. */
export function tellTrips(store: Store, say: Say): void {
  let known: ReadonlySet<PointId> | undefined
  let past = store.past
  store.subscribe(() => {
    const { building } = store
    if (!building || building.tripped === known) return
    // What had tripped before the building was opened, or before a jump in a recording, is not news.
    const isNews = known !== undefined && store.past === past
    const before = known ?? new Set()
    known = building.tripped
    past = store.past
    const text = isNews ? tripsInWords(building, before) : ''
    if (text) say(text)
  })
}

/** What to say about the breakers that have tripped now, and not before. */
export function tripsInWords(building: Building, before: ReadonlySet<PointId>): string {
  const { model, tripped } = building
  const texts = [...tripped].flatMap((point) => {
    if (before.has(point)) return []
    const id = point.slice(0, point.indexOf('/'))
    const board = model.equipment.find((it) => it.id === id)
    const type = typeOf(model, id)
    const breaker = type && breakersIn(type, id).find((it) => it.point === point)
    if (!board || !breaker) return []
    return [tripHint(`${board.name} ${spaced(nameIn(point))}`, whatIsBehind(building, id, breaker))]
  })
  return texts.join(' ')
}
