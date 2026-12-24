import type { End, PortPoints } from '../../../shared/api'
import { openPorts, typeOf, waitsFor } from '../../equipment/type'
import type { Building } from '../../state/building'
import { html, setText } from '../dom'
import { formatNumber } from '../format'
import type { Placement } from '../placement'
import { type Line, Rows, type Tab } from './rows'
import { endInWords, listed, namesOf, spaced, words } from './words'

/** One thing that a port can be connected to. */
export interface Choice {
  /** The id of what it is, and of the port there. Empty for nothing. */
  readonly key: string
  readonly text: string
}

/** A port with its choices, the best first. `now` is what it is connected to, or empty. */
export interface PortChoices {
  readonly id: string
  readonly name: string
  readonly choices: readonly Choice[]
  readonly now: string
  /** What is chosen until the user chooses something else. */
  readonly suggested: string
}

const keyOf = ({ id, port }: End): string => `${id}/${port}`

const endOf = (key: string): End => {
  const [id = '', port = ''] = key.split('/')
  return { id, port }
}

/** What the user can choose for each port. */
export function choicesFor(
  model: Pick<Building['model'], 'equipment' | 'rooms'>,
  ports: readonly PortPoints[],
): PortChoices[] {
  return ports.map(({ port, required, connected_to: [current], points }) => {
    const now = current ? keyOf(current) : ''
    const choices = points.map(({ at, length_m: length, is_at_work: isAtWork }) => ({
      key: keyOf(at),
      text: `${endInWords(model, at)}, ${formatNumber(length, 1)} m${isAtWork ? '' : ', not connected itself'}`,
    }))
    // It may be connected to something that would not be suggested.
    if (current && !choices.some(({ key }) => key === now)) {
      choices.unshift({ key: now, text: endInWords(model, current) })
    }
    if (choices.length === 0) choices.push({ key: '', text: 'Nothing suitable in this building' })
    else if (!required && !current) choices.unshift({ key: '', text: 'Not connected' })
    return { id: port, name: words(port), choices, now, suggested: now || (choices[0]?.key ?? '') }
  })
}

/**
 * What a piece of equipment is connected to. The nearest suitable place is suggested for each port that
 * is still open, and the user can choose another one.
 */
export function createConnectionChoices(id: string, placement: Placement): Tab {
  const note = html('p', { class: 'note' })
  const list = html('div', { class: 'connections' })
  const connect = html('button', { type: 'button', class: 'main-action' }, 'Connect')
  const element = html(
    'section',
    { class: 'connections', 'aria-label': 'Connections' },
    html('h3', {}, 'Connections'),
    note,
    list,
    connect,
  )
  element.hidden = true
  /** What the user has chosen for each port, by its id. */
  const chosen = new Map<string, string>()
  let ports: PortChoices[] = []
  let asked: readonly unknown[] = []
  let isBusy = false
  const rows = new Rows(list, (port) =>
    createChoice((key) => {
      chosen.set(port, key)
      show()
    }),
  )

  const keyFor = ({ id: port, choices, suggested }: PortChoices): string => {
    const key = chosen.get(port)
    return choices.some((it) => it.key === key) && key !== undefined ? key : suggested
  }
  const changed = () => ports.filter((port) => keyFor(port) !== '' && keyFor(port) !== port.now)

  function show(): void {
    rows.update(ports, (row, port) => {
      row.update(port, keyFor(port))
    })
    connect.hidden = changed().length === 0
    connect.disabled = isBusy
  }

  connect.addEventListener('click', () => {
    const ends = Object.fromEntries(changed().map((port) => [port.id, endOf(keyFor(port))]))
    isBusy = true
    show()
    void placement.connect(id, ends).finally(() => {
      isBusy = false
      chosen.clear()
      show()
    })
  })

  return {
    elements: [element],
    update: ({ model }) => {
      const open = openPorts(model, id)
      const type = typeOf(model, id)
      const hasPorts = type?.connections.some(({ required = true }) => required) ?? false
      const others = waitsFor(model, id)
      element.hidden = !(others.length > 0 || (hasPorts && type?.placeable === true))
      note.hidden = others.length === 0
      const missing =
        open.length > 0
          ? `it is connected to ${listed(open.map((port) => spaced(port.id)))}`
          : `${namesOf(model, others)} is connected`
      setText(note, `It does nothing until ${missing}.`)
      // What runs now has nothing to do with a recording.
      list.hidden = placement.isOff
      if (placement.isOff) connect.hidden = true
      if (element.hidden || placement.isOff) return
      // Everything that can change the ways and the lengths of the pipes.
      const now = [model.equipment, model.connections, model.rooms]
      if (now.every((it, index) => it === asked[index])) return
      asked = now
      void placement.portsOf(id).then((found) => {
        // The building may have changed again in the meantime, and then a newer answer comes.
        if (asked !== now) return
        ports = choicesFor(model, found)
        show()
      })
    },
  }
}

function createChoice(choose: (key: string) => void): Line & {
  update: (port: PortChoices, key: string) => void
} {
  const name = html('span')
  const select = html('select')
  let shown = ''
  select.addEventListener('change', () => {
    choose(select.value)
  })
  return {
    element: html('label', {}, name, select),
    update: (port, key) => {
      setText(name, port.name)
      const now = JSON.stringify(port.choices)
      if (now !== shown) {
        shown = now
        select.replaceChildren(
          ...port.choices.map((it) => html('option', { value: it.key }, it.text)),
        )
        select.disabled = port.choices.every((it) => it.key === '')
      }
      select.value = key
    },
  }
}
