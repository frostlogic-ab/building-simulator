import type {
  CameraPoint,
  Film,
  PointId,
  PointInfo,
  Shot,
  ShotEvent,
  ShotView,
} from '../../shared/api'
import { floorsOf } from '../building/plan'
import type { View as CameraView } from '../scene/camera'
import type { Building } from '../state/building'
import type { Outcome } from '../state/commands'
import type { Store } from '../state/store'
import { formatValue, spaced } from '../ui/details/words'
import { html, icon, setText } from '../ui/dom'
import { formatNumber } from '../ui/format'
import { systemsOf } from '../ui/systems'
import {
  actionOn,
  cameraPointOf,
  cameraViewOf,
  lengthOf,
  LONGEST,
  moved,
  withPoint,
  withUsableTimes,
} from './shots'

const UP = 'M4 10l4-4 4 4'
const DOWN = 'M4 6l4 4 4-4'
const REMOVE = 'm4 4 8 8M12 4l-8 8'
const LOOK =
  'M1.5 8S4 3.8 8 3.8 14.5 8 14.5 8 12 12.2 8 12.2 1.5 8 1.5 8zM8 6.2a1.8 1.8 0 1 0 0 3.6 1.8 1.8 0 0 0 0-3.6z'
const HERE = 'M8 2v12M2 8h12M8 4.5a3.5 3.5 0 1 0 0 7 3.5 3.5 0 0 0 0-7z'

export interface EditorParts {
  readonly store: Store
  /** Where the user has the camera now. */
  readonly camera: () => CameraView
  readonly look: (view: CameraView) => void
  /** Shows the beginning of the shot at this place in the list. */
  readonly choose: (index: number) => void
  /** Shows what a shot highlights and cuts open. */
  readonly show: (view: ShotView | undefined) => void
  /** Gives the building these shots. The one at `index` is chosen. */
  readonly save: (film: Film, index: number) => void
  readonly preview: (index: number) => void
  readonly finish: () => void
}

export interface Editor {
  readonly element: HTMLElement
  open(film: Film, index: number): void
  close(): void
  /** Chooses the shot at this place in the list. */
  choose(index: number): void
  /**
   * Takes in what is typed in a field that still has the focus. A click on a button does not take
   * the focus away in this app, so a field would not tell of it before the button acts.
   */
  commit(): void
  /** Plays the shot that is chosen. */
  preview(): void
  /** Goes to where the keyboard was. */
  focus(): void
  /** Says what came of the last `save`. */
  saved(outcome: Outcome): void
}

/**
 * Changes the shots of the building: their names, captions and what they highlight, the points that
 * the camera passes, and what happens in them. Every change is sent to the building at once.
 */
export function createEditor(parts: EditorParts): Editor {
  const { store } = parts
  let film: Film = { shots: [] }
  let index = 0

  const list = html('ol', { class: 'shot-list', 'aria-label': 'Shots' })
  const form = html('div', { class: 'shot-form' })
  const status = html('p', { class: 'editor-status', role: 'status' })
  const heading = html('h2', { tabindex: '-1' }, 'Edit shots')
  const element = html(
    'aside',
    { class: 'editor', 'aria-label': 'Shot editor', hidden: '' },
    html('div', { class: 'title' }, heading, button('Done', parts.finish)),
    list,
    button('New shot from this view', () => {
      const camera = withPoint([], parts.camera())
      const shot = { name: `Shot ${String(film.shots.length + 1)}`, speed: 1, camera }
      change([...film.shots, shot])
      choose(film.shots.length - 1)
    }),
    form,
    status,
  )

  /** `at` is where the chosen shot is among them. */
  function change(shots: Shot[], at = index): void {
    film = { shots }
    index = at
    showList()
    parts.save(film, index)
  }

  /** Puts other values in the shot that is chosen. One that is `undefined` is left out. */
  function changeShot(values: Partial<Record<keyof Shot, unknown>>): void {
    change(film.shots.map((shot, at) => (at === index ? merged(shot, values) : shot)))
  }

  function choose(at: number): void {
    index = Math.min(Math.max(at, 0), Math.max(film.shots.length - 1, 0))
    showList()
    showForm()
    form.scrollTop = 0
    if (film.shots.length > 0) parts.choose(index)
  }

  function showList(): void {
    list.replaceChildren(
      ...film.shots.map((shot, at) => {
        const name = button(shot.name, () => {
          choose(at)
        })
        name.append(' ', html('small', {}, `${formatNumber(lengthOf(shot), 1)} s`))
        name.setAttribute('aria-pressed', String(at === index))
        const move = (by: 1 | -1) => () => {
          // Two shots change places, and the chosen one can be either of them.
          const chosen = index === at ? at + by : index === at + by ? at : index
          change(moved(film.shots, at, by), chosen)
        }
        return html(
          'li',
          {},
          name,
          iconButton(UP, `Move ${shot.name} up`, move(-1), at === 0),
          iconButton(DOWN, `Move ${shot.name} down`, move(1), at === film.shots.length - 1),
        )
      }),
    )
  }

  function showForm(): void {
    const { building } = store
    const shot = film.shots[index]
    if (!shot || !building) {
      form.replaceChildren(html('p', {}, 'There are no shots yet.'))
      return
    }
    const setView = (values: Partial<Record<keyof ShotView, unknown>>) => {
      const shown = merged<ShotView>(film.shots[index]?.view ?? {}, values)
      changeShot({ view: Object.keys(shown).length > 0 ? shown : undefined })
      parts.show(shown)
    }
    const setCaption = (values: { title?: string; text?: string }) => {
      const { title, text } = { ...film.shots[index]?.caption, ...values }
      const caption = { ...(title && { title }), ...(text && { text }) }
      changeShot({ caption: title || text ? caption : undefined })
    }
    const { view = {}, caption = {} } = shot
    const { model } = building
    const text = textField(caption.text ?? '', 400, (value) => {
      setCaption({ text: value })
    })
    const values = select(
      [
        ['', 'Insert a value…'],
        ['time', 'Time'],
        ['rooms', 'Room temperature, mean'],
        ...pointsIn(building, () => true),
      ],
      '',
      (name) => {
        text.value = `${text.value}${text.value === '' || /\s$/.test(text.value) ? '' : ' '}{${name}}`
        setCaption({ text: text.value })
        values.value = ''
        text.focus()
      },
    )
    values.setAttribute('aria-label', 'Insert a value in the text')
    const nameField = textField(shot.name, 60, (name) => {
      if (name) changeShot({ name })
      // A shot without a name could not be found in the bar.
      else nameField.value = film.shots[index]?.name ?? ''
    })
    form.replaceChildren(
      field('Name', nameField),
      field(
        'Speed of time (×)',
        numberField(shot.speed, 1, 600, 1, (speed) => {
          changeShot({ speed })
        }),
      ),
      field(
        'Caption',
        textField(caption.title ?? '', 200, (title) => {
          setCaption({ title })
        }),
      ),
      field('Text below it', text),
      values,
      field(
        'Highlight',
        select(
          systemsOf(building).map(({ id, name }) => [id, name] as const),
          view.system ?? 'all',
          (system) => {
            setView({ system: system === 'all' ? undefined : system })
          },
        ),
      ),
      field(
        'Open up',
        select(
          [
            ['', 'Nothing'],
            ...model.rooms.map(({ id, name }) => [id, name] as const),
            ...model.equipment.map(({ id, name }) => [id, name] as const),
          ],
          view.inside ?? '',
          (inside) => {
            setView({ inside: inside || undefined })
          },
        ),
      ),
      field(
        'Highest floor',
        select(
          [
            ['', 'All, with the roof'],
            ...floorsOf(model.rooms).map(({ name }, at) => [String(at), name] as const),
          ],
          view.top_floor === undefined ? '' : String(view.top_floor),
          (floor) => {
            setView({ top_floor: floor === '' ? undefined : Number(floor) })
          },
        ),
      ),
      checkField('Close the front wall', view.front_closed ?? false, (isClosed) => {
        setView({ front_closed: isClosed || undefined })
      }),
      html('h3', {}, 'Camera'),
      cameraList(shot),
      button(
        'Add camera point from this view',
        () => {
          changeCamera((now) => withPoint(now, parts.camera()))
        },
        'main-action',
      ),
      html('h3', {}, 'Events'),
      eventList(shot, building),
      newEvent(building),
      html(
        'div',
        { class: 'shot-actions' },
        button('Preview', preview, 'main-action'),
        button('Delete shot', () => {
          change(film.shots.filter((_, at) => at !== index))
          choose(index)
        }),
      ),
    )
  }

  // The camera.

  /** In the order of the camera points. */
  let secondsFields: HTMLInputElement[] = []

  /**
   * Gives the shot other camera points. `make` gets those that it has now: a field may have changed
   * them since the button was made.
   */
  function changeCamera(make: (camera: CameraPoint[]) => CameraPoint[]): void {
    const before = film.shots[index]?.camera ?? []
    const camera = withUsableTimes(make(before))
    changeShot({ camera })
    if (camera.length === before.length) {
      // Whoever changes a number is on the way to another field, which must therefore stay.
      camera.forEach((point, at) => {
        const field = secondsFields[at]
        if (field) field.valueAsNumber = point.duration_s
      })
      // The numbers and what can be moved are other ones now.
    } else refreshForm()
  }

  function cameraList({ camera }: Shot): HTMLElement {
    const change = (at: number, make: (point: CameraPoint) => CameraPoint) => {
      changeCamera((now) => now.map((it, place) => (place === at ? make(it) : it)))
    }
    const last = camera.length - 1
    secondsFields = []
    return html(
      'ol',
      { class: 'camera-points', 'aria-label': 'Camera points' },
      ...camera.map((point, at) => {
        const name = `camera point ${String(at + 1)}`
        const seconds = numberField(point.duration_s, 0, LONGEST, 0.5, (duration) => {
          change(at, (it) => ({ ...it, duration_s: duration }))
        })
        secondsFields.push(seconds)
        seconds.setAttribute(
          'aria-label',
          at === last ? `Seconds at ${name}` : `Seconds from ${name} to the next`,
        )
        return html(
          'li',
          {},
          html('b', {}, String(at + 1)),
          seconds,
          html('span', {}, at === last ? 's here' : 's to next'),
          iconButton(LOOK, `Go to ${name}`, () => {
            parts.look(cameraViewOf(film.shots[index]?.camera[at] ?? point))
          }),
          iconButton(HERE, `Set ${name} to this view`, () => {
            change(at, (it) => cameraPointOf(parts.camera(), it.duration_s))
          }),
          iconButton(
            UP,
            `Move ${name} up`,
            () => {
              changeCamera((now) => swapped(now, at, -1))
            },
            at === 0,
          ),
          iconButton(
            DOWN,
            `Move ${name} down`,
            () => {
              changeCamera((now) => swapped(now, at, 1))
            },
            at === last,
          ),
          iconButton(
            REMOVE,
            `Remove ${name}`,
            () => {
              changeCamera((now) => now.filter((_, place) => place !== at))
            },
            last === 0,
          ),
        )
      }),
    )
  }

  // What happens in the shot.

  /** As `changeCamera`, for the events. */
  function changeEvents(make: (events: ShotEvent[]) => ShotEvent[]): void {
    const events = make(film.shots[index]?.events ?? [])
    changeShot({ events: events.length > 0 ? events : undefined })
    refreshForm()
  }

  function eventList({ events = [] }: Shot, building: Building): HTMLElement {
    if (events.length === 0) return html('p', { class: 'none' }, 'Nothing happens in this shot.')
    return html(
      'ol',
      { class: 'events', 'aria-label': 'Events' },
      ...events.map((event, at) => {
        const what = inWords(event, building)
        const time = numberField(event.at_s, 0, LONGEST, 0.5, (seconds) => {
          // The form stays as it is, for the same reason as for the camera points.
          const now = film.shots[index]?.events ?? []
          const events = now.map((it, place) => (place === at ? { ...it, at_s: seconds } : it))
          changeShot({ events })
        })
        time.setAttribute('aria-label', `Seconds until: ${what}`)
        return html(
          'li',
          {},
          time,
          html('span', {}, `s: ${what}`),
          iconButton(REMOVE, `Remove: ${what}`, () => {
            changeEvents((now) => now.filter((_, place) => place !== at))
          }),
        )
      }),
    )
  }

  function newEvent(building: Building): HTMLElement {
    const value = html('span')
    const add = button('Add event', () => undefined)
    add.hidden = true
    const choice = select(
      [['', 'Change something…'], ...pointsIn(building, (it) => actionOn(it, 0) !== undefined)],
      '',
      (id) => {
        const info = building.model.points.find((it) => it.id === id)
        add.hidden = !info
        value.replaceChildren()
        if (!info) return
        const input = valueField(info, building)
        value.append(input.element)
        add.onclick = () => {
          const action = actionOn(info, input.value())
          if (action) changeEvents((now) => [...now, { at_s: 1, action }])
        }
      },
    )
    choice.setAttribute('aria-label', 'What the event changes')
    return html('div', { class: 'new-event' }, choice, value, add)
  }

  /** Makes the form again, with the keyboard where it was. */
  function refreshForm(): void {
    const label = document.activeElement?.getAttribute('aria-label')
    const top = form.scrollTop
    showForm()
    form.scrollTop = top
    if (label) form.querySelector<HTMLElement>(`[aria-label="${CSS.escape(label)}"]`)?.focus()
  }

  function commit(): void {
    const { activeElement: field } = document
    if (field instanceof HTMLInputElement && element.contains(field)) field.blur()
  }

  function preview(): void {
    if (film.shots.length > 0) parts.preview(index)
  }

  return {
    element,
    open: (shown, at) => {
      film = shown
      index = at
      showList()
      showForm()
      setText(status, 'Drag the picture to move the camera. Save the building to keep the shots.')
      element.hidden = false
      heading.focus({ preventScroll: true })
    },
    close: () => {
      commit()
      element.hidden = true
    },
    choose,
    commit,
    preview,
    focus: () => {
      heading.focus({ preventScroll: true })
    },
    saved: (outcome) => {
      const text = outcome.accepted
        ? 'The building has these shots now. Save it to keep them.'
        : `Not changed: ${outcome.reason}.`
      setText(status, text)
      status.classList.toggle('refused', !outcome.accepted)
    },
  }
}

/** `to` with other values. One that is `undefined` is left out, as in the file. */
function merged<Made extends object>(to: Made, values: Partial<Record<keyof Made, unknown>>): Made {
  const all = Object.entries({ ...to, ...values }).filter(([, value]) => value !== undefined)
  return Object.fromEntries(all) as Made
}

/** Two camera points change places, but the times stay: they belong to the way, not to the place. */
function swapped(camera: readonly CameraPoint[], at: number, by: 1 | -1): CameraPoint[] {
  return moved(camera, at, by).map((point, place) => ({
    ...point,
    duration_s: camera[place]?.duration_s ?? point.duration_s,
  }))
}

function nameOf(id: PointId, { model }: Building): string {
  const [owner = '', point = ''] = id.split('/')
  const things = [...model.equipment, ...model.rooms]
  const name =
    things.find((it) => it.id === owner)?.name ?? (owner === 'outdoor' ? 'Outdoors' : owner)
  return `${name}: ${spaced(point)}`
}

function pointsIn(
  building: Building,
  which: (point: PointInfo) => boolean,
): (readonly [string, string])[] {
  return building.model.points.filter(which).map(({ id }) => [id, nameOf(id, building)] as const)
}

/** What an event does, for example `Heating valve: open, Off`. */
function inWords({ action }: ShotEvent, building: Building): string {
  if (action.type === 'show') {
    const system = systemsOf(building).find(({ id }) => id === action.view.system)
    return `show ${system?.name ?? 'Everything'}`
  }
  const name = nameOf(action.point, building)
  if (action.type === 'set-auto') return `${name}, Auto`
  const range = building.model.points.find(({ id }) => id === action.point)?.range
  return `${name}, ${formatValue(action.value, range)}`
}

/** For the value that an event gives a point. It begins at the opposite of a switch now. */
function valueField(
  { id, range }: PointInfo,
  { points }: Building,
): { element: HTMLElement; value: () => number | boolean } {
  const now = points.get(id)
  const current = now?.true_value ?? now?.commanded
  if (range) {
    const first = typeof current === 'number' ? Math.round(current * 10) / 10 : range.min
    const input = numberField(first, range.min, range.max, 'any', () => undefined)
    input.setAttribute('aria-label', 'New value')
    return {
      element: html('span', {}, input, ` ${range.unit}`),
      value: () => input.valueAsNumber || 0,
    }
  }
  const choices = [
    ['true', 'On'],
    ['false', 'Off'],
  ] as const
  const input = select(choices, String(current !== true), () => undefined)
  input.setAttribute('aria-label', 'New value')
  return { element: input, value: () => input.value === 'true' }
}

// The parts of the form.

function button(name: string, run: () => void, look = ''): HTMLButtonElement {
  const made = html('button', { type: 'button', ...(look && { class: look }) }, name)
  made.addEventListener('click', run)
  return made
}

function iconButton(path: string, name: string, run: () => void, isOff = false): HTMLButtonElement {
  const made = html('button', { type: 'button', 'aria-label': name, title: name }, icon(path))
  made.disabled = isOff
  made.addEventListener('click', run)
  return made
}

const field = (name: string, input: HTMLElement): HTMLElement =>
  html('label', {}, html('span', {}, name), input)

function checkField(name: string, isOn: boolean, set: (isOn: boolean) => void): HTMLElement {
  const input = html('input', { type: 'checkbox' })
  input.checked = isOn
  input.addEventListener('change', () => {
    set(input.checked)
  })
  return html('label', { class: 'check' }, input, html('span', {}, name))
}

function textField(value: string, longest: number, set: (value: string) => void): HTMLInputElement {
  const input = html('input', { type: 'text', maxlength: String(longest) })
  input.value = value
  input.addEventListener('change', () => {
    set(input.value.trim())
  })
  return input
}

/** A number outside the limits becomes the nearest one that is allowed. */
function numberField(
  value: number,
  min: number,
  max: number,
  step: number | 'any',
  set: (value: number) => void,
): HTMLInputElement {
  const input = html('input', {
    type: 'number',
    min: String(min),
    max: String(max),
    step: String(step),
  })
  input.valueAsNumber = value
  input.addEventListener('change', () => {
    const wanted = Number.isNaN(input.valueAsNumber) ? value : input.valueAsNumber
    input.valueAsNumber = Math.min(max, Math.max(min, wanted))
    set(input.valueAsNumber)
  })
  return input
}

function select(
  choices: readonly (readonly [string, string])[],
  value: string,
  set: (value: string) => void,
): HTMLSelectElement {
  const input = html(
    'select',
    {},
    ...choices.map(([id, name]) => html('option', { value: id }, name)),
  )
  input.value = value
  input.addEventListener('change', () => {
    set(input.value)
  })
  return input
}
