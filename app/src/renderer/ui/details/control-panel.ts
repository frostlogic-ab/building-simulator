import type { Building } from '../../state/building'
import type { Changes } from '../changes'
import { html, setPressed, setText } from '../dom'
import { Asked } from './asked'
import type { Action, Control, Day, HandOrAuto, Slider, Switch } from './controls'

/** How long a slider or a date waits for more from the keyboard before it sends, in milliseconds. */
const PAUSE = 500

/** A control on the page. It stays there while what it controls changes. */
interface Shown<Kind extends Control> {
  readonly element: HTMLElement
  update(control: Kind, building: Building): void
}

/** The controls of a room, a piece of equipment or the building, one below the other. */
export function createControls(
  changes: Changes,
  title?: string,
): { element: HTMLElement; update: (building: Building, controls: readonly Control[]) => void } {
  // Turns all of them off at once.
  const list = html('fieldset')
  const element = html('section', { class: 'controls' })
  if (title === undefined) element.setAttribute('aria-label', 'Controls')
  else element.append(html('h3', {}, title))
  element.append(list)
  const shown = new Map<string, Shown<Control>>()

  return {
    element,
    update: (building, controls) => {
      element.hidden = controls.length === 0
      list.disabled = changes.areOff
      const ids = new Set(controls.map(({ id }) => id))
      for (const [id, { element: old }] of shown) {
        if (ids.has(id)) continue
        old.remove()
        shown.delete(id)
      }
      controls.forEach((control, index) => {
        let it = shown.get(control.id)
        if (!it) {
          it = create(control, changes)
          shown.set(control.id, it)
        }
        // One that is in its place stays there, because moving it would take the focus from it.
        const inPlace = list.children[index] ?? null
        if (inPlace !== it.element) list.insertBefore(it.element, inPlace)
        it.update(control, building)
      })
    },
  }
}

/** The id says which control it is, so its kind never changes. */
function create(control: Control, changes: Changes): Shown<Control> {
  switch (control.kind) {
    case 'switch':
      return createSwitch(control, changes)
    case 'slider':
      return createSlider(control, changes)
    case 'hand':
      return createHandOrAuto(control, changes)
    case 'day':
      return createDay(control, changes)
    case 'action':
      return createAction(control, changes)
  }
}

function createSwitch(first: Switch, changes: Changes): Shown<Switch> {
  let control = first
  const asked = new Asked<boolean>()
  const [name, note] = [html('span'), html('small')]
  const input = html('input', { type: 'checkbox', role: 'switch' })
  const show = (building: Building) => {
    input.checked = asked.shown(control.isOn, building)
  }
  input.addEventListener('change', () => {
    const isOn = input.checked
    const answer = changes.make(control.command(isOn), control.hint?.(isOn))
    void asked
      .ask(isOn, answer, () => changes.building)
      .then(() => {
        if (changes.building) show(changes.building)
      })
  })
  const element = html(
    'label',
    { class: 'switch' },
    html('span', {}, name, note),
    input,
    html('i', { 'aria-hidden': 'true' }),
  )
  return {
    element,
    update: (now, building) => {
      control = now
      setText(name, now.name)
      setText(note, now.note ?? '')
      note.className = now.mark ?? ''
      input.setAttribute('aria-label', now.name)
      show(building)
    },
  }
}

/** It sends one change when it is let go, so that one drag is one entry in the activity list. */
function createSlider(first: Slider, changes: Changes): Shown<Slider> {
  let control = first
  const asked = new Asked<number>()
  const [name, value] = [html('span'), html('output')]
  const input = html('input', { type: 'range' })
  /** The user has moved it, and it has not been sent yet. */
  let isMoved = false
  let isHeld = false
  let isByKeyboard = false
  let timer: ReturnType<typeof setTimeout> | undefined

  const showValue = (number: number) => {
    const { min, max, format } = control
    const text = format(number)
    setText(value, text)
    input.setAttribute('aria-valuetext', text)
    const share = Math.min(1, Math.max(0, (number - min) / (max - min)))
    input.style.setProperty('--share', `${String(share * 100)}%`)
  }
  const show = (building: Building) => {
    if (isMoved || isHeld) return
    const number = asked.shown(control.value, building)
    // It can be between two steps, when someone else has set it. Then only the thumb is rounded.
    input.valueAsNumber = number
    showValue(number)
  }
  function send(): void {
    clearTimeout(timer)
    if (!isMoved) return
    isMoved = false
    const number = input.valueAsNumber
    const { building } = changes
    if (building && number === asked.shown(control.value, building)) return
    const answer = changes.make(control.command(number), control.hint?.(number))
    void asked
      .ask(number, answer, () => changes.building)
      .then(() => {
        if (changes.building) show(changes.building)
      })
  }
  input.addEventListener('pointerdown', () => {
    isHeld = true
    isByKeyboard = false
  })
  const letGo = () => {
    isHeld = false
  }
  for (const event of ['pointerup', 'pointercancel', 'lostpointercapture', 'blur']) {
    input.addEventListener(event, letGo)
  }
  input.addEventListener('input', () => {
    isMoved = true
    clearTimeout(timer)
    showValue(input.valueAsNumber)
  })
  // Once after a drag, but after every key.
  input.addEventListener('change', () => {
    if (isByKeyboard) timer = setTimeout(send, PAUSE)
    else {
      letGo()
      send()
    }
  })
  input.addEventListener('keydown', () => {
    isByKeyboard = true
  })
  input.addEventListener('blur', send)

  return {
    element: html('label', { class: 'slider' }, name, value, input),
    update: (now, building) => {
      control = now
      setText(name, now.name)
      input.setAttribute('aria-label', now.name)
      for (const limit of ['min', 'max', 'step'] as const) {
        const text = String(now[limit])
        if (input[limit] !== text) input[limit] = text
      }
      show(building)
    },
  }
}

function createHandOrAuto(first: HandOrAuto, changes: Changes): Shown<HandOrAuto> {
  let control = first
  const asked = new Asked<boolean>()
  const buttons = [false, true].map((isHand) => {
    const [auto, hand] = first.choices ?? ['Auto', 'Hand']
    const button = html('button', { type: 'button' }, isHand ? hand : auto)
    button.addEventListener('click', () => {
      const { building } = changes
      if (!building || asked.shown(control.isHand, building) === isHand) return
      const answer = changes.make(control.command(isHand), control.hint?.(isHand))
      const asking = asked.ask(isHand, answer, () => changes.building)
      show(building)
      void asking.then(() => {
        if (changes.building) show(changes.building)
      })
    })
    return { isHand, button }
  })
  const show = (building: Building) => {
    const now = asked.shown(control.isHand, building)
    for (const { isHand, button } of buttons) setPressed(button, isHand === now)
  }
  const name = html('span')
  const group = html(
    'div',
    { class: 'choice', role: 'group' },
    ...buttons.map(({ button }) => button),
  )
  return {
    element: html('div', { class: 'hand-or-auto' }, name, group),
    update: (now, building) => {
      control = now
      setText(name, now.name)
      group.setAttribute('aria-label', now.name)
      show(building)
    },
  }
}

function createDay(first: Day, changes: Changes): Shown<Day> {
  let control = first
  const asked = new Asked<string>()
  const [name, note] = [html('span'), html('small')]
  const input = html('input', { type: 'date' })
  /** The user has changed it, and it has not been sent yet. */
  let isChanged = false
  let timer: ReturnType<typeof setTimeout> | undefined

  const show = (building: Building) => {
    // Setting the value would take away what the user is typing.
    if (isChanged) return
    const day = asked.shown(control.value, building)
    if (input.value !== day) input.value = day
  }
  const send = () => {
    clearTimeout(timer)
    const { building } = changes
    if (!isChanged || !building) return
    isChanged = false
    const day = input.value
    // It is empty while a part of it is missing.
    if (input.validity.valid && day !== '' && day !== asked.shown(control.value, building)) {
      const answer = changes.make(control.command(day), control.hint?.(day))
      void asked
        .ask(day, answer, () => changes.building)
        .then(() => {
          if (changes.building) show(changes.building)
        })
    }
    show(building)
  }
  input.addEventListener('input', () => {
    isChanged = true
    clearTimeout(timer)
    // A year that is typed is another valid date after each digit, but none within the limits.
    if (input.validity.valid && input.value !== '') timer = setTimeout(send, PAUSE)
  })
  input.addEventListener('blur', send)

  return {
    element: html('label', { class: 'day' }, html('span', {}, name, note), input),
    update: (now, building) => {
      control = now
      setText(name, now.name)
      setText(note, now.note)
      input.setAttribute('aria-label', now.name)
      if (input.min !== now.first) input.min = now.first
      if (input.max !== now.last) input.max = now.last
      show(building)
    },
  }
}

function createAction(first: Action, changes: Changes): Shown<Action> {
  let control = first
  const element = html('button', { type: 'button', class: 'wide' })
  element.addEventListener('click', () => {
    void changes.make(control.command(undefined), control.hint?.(undefined))
  })
  return {
    element,
    update: (now) => {
      control = now
      setText(element, now.name)
    },
  }
}
