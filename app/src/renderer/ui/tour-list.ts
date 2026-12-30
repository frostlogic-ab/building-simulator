import { typeOf } from '../equipment/type'
import type { Building } from '../state/building'
import type { Tab } from './details/rows'
import { html, icon, setPressed, setText } from './dom'
import { keepTime, type Stop, textNow, TourPlayer } from './tour'
import type { View } from './view'
import './tour.css'

export const PLAY = 'M5 3.2v9.6L12.5 8z'
const PAUSE = 'M5.5 3.5v9M10.5 3.5v9'
const BACK = 'm10 3.5-4.5 4.5L10 12.5'
const NEXT = 'm6 3.5 4.5 4.5L6 12.5'

/** The stops of a tour as a list to choose from, with the buttons that play it above. */
export interface TourList {
  readonly element: HTMLElement
  /** Shows where the tour is, and the texts with the newest values. */
  update(building: Building): void
}

/** `equipment` is what the tour is of. Without it, it is of the whole building. */
export function createTourList(player: TourPlayer, equipment?: string): TourList {
  const button = (name: string, run: () => void, path: string) => {
    const made = html('button', { type: 'button', 'aria-label': name }, icon(path))
    made.title = name
    made.addEventListener('click', run)
    return made
  }
  const goBack = () => {
    player.back()
  }
  const goOn = () => {
    player.next()
  }
  const back = button('Back', goBack, BACK)
  const next = button('Next', goOn, NEXT)
  const play = html('button', { type: 'button', class: 'wide' })
  play.addEventListener('click', () => {
    if (player.isPlaying) player.pause()
    else player.play()
  })
  const controls = html(
    'div',
    { class: 'tour-controls', role: 'group', 'aria-label': 'Tour' },
    back,
    play,
    next,
  )
  const rows = player.stops.map((stop, index) => {
    const text = html('span', { class: 'text' })
    const row = html(
      'button',
      { type: 'button', 'aria-pressed': 'false' },
      html('b', {}, stop.title),
      ' ',
      text,
    )
    row.addEventListener('click', () => {
      player.go(index)
    })
    return { stop, row, text }
  })
  const list = html('ol', { class: 'tour-stops' }, ...rows.map(({ row }) => html('li', {}, row)))
  /** For those who listen. The texts themselves change all the time. */
  const arrived = html('p', { class: 'visually-hidden', role: 'status' })

  let shown: number | null = null
  return {
    element: html('div', { class: 'tour' }, controls, list, arrived),
    update: (building) => {
      const { index, isPlaying } = player
      const name = isPlaying ? 'Pause the tour' : index === null ? 'Play the tour' : 'Go on'
      if (play.textContent !== name) {
        play.replaceChildren(icon(isPlaying ? PAUSE : PLAY), html('span', {}, name))
      }
      back.disabled = index === null || index === 0
      const isLast = index === player.stops.length - 1
      next.title = next.ariaLabel = isLast ? 'End the tour' : 'Next'
      for (const { stop, text } of rows) setText(text, textNow(stop.text, building, equipment))
      rows.forEach(({ row }, at) => {
        setPressed(row, at === index)
      })
      if (index === shown) return
      shown = index
      const at = index === null ? undefined : rows[index]
      setText(arrived, at ? `${at.stop.title}. ${at.text.textContent}` : '')
      at?.row.scrollIntoView({ block: 'nearest' })
    },
  }
}

/**
 * The tour of a piece of equipment, for its page. It only moves the camera, which follows
 * `view.tourStop`, and the building goes on as it is.
 */
export function createEquipmentTour(id: string, view: View): Tab {
  const element = html('div', { hidden: '' })
  let shown: { player: TourPlayer; list: TourList } | undefined
  let newest: Building | undefined

  function create(stops: readonly Stop[]) {
    let stopTime: (() => void) | undefined
    const player = new TourPlayer(stops, {
      arrive: (index) => {
        stopTime ??= keepTime((seconds) => {
          // The user looks at something else in the meantime.
          if (element.isConnected) player.tick(seconds)
          else player.end()
        })
        view.tourStop = index
        show()
      },
      changed: show,
      ended: () => {
        stopTime?.()
        stopTime = undefined
        // Another piece of equipment may be selected by now, and is at no stop.
        view.tourStop = null
        show()
      },
    })
    return { player, list: createTourList(player, id) }
  }
  function show(): void {
    if (newest) shown?.list.update(newest)
  }

  return {
    elements: [element],
    isOf: ({ model }) => (typeOf(model, id)?.tour ?? []).length > 0,
    update: (building) => {
      newest = building
      const stops = typeOf(building.model, id)?.tour ?? []
      element.hidden = stops.length === 0
      if (stops.length === 0) return
      // The user may have changed a type of their own.
      if (shown?.player.stops !== stops) {
        shown?.player.end()
        shown = create(stops)
        element.replaceChildren(shown.list.element)
      }
      show()
    },
  }
}
