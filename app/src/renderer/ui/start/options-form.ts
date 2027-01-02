import type { Chosen, TemplateOption, TemplateOptionKind } from '../../../shared/api'
import type { ChosenOptions, Template } from '../../../shared/start-api'
import { html, setText } from '../dom'
import { chosenIn, defaultsOf, LONGEST_TEXT, problemWith, timesIn, type Values } from './options'

/**
 * Asks what a copy of `template` should be like. Everything has a default, so that `start` can be
 * pressed at once. `start` ends when it is clear that no other building opens.
 */
export function createOptionsForm(
  template: Template,
  copiesIn: string,
  start: (options: ChosenOptions) => Promise<void>,
): { form: HTMLFormElement; button: HTMLButtonElement } {
  const { options } = template
  let values: Values = defaultsOf(options)
  const button = html('button', { type: 'submit', class: 'main-action' }, 'Start building')
  const checks: (() => boolean)[] = []

  const fields = options.map((option) => {
    const problem = html('small', { class: 'wrong', id: `option-${option.id}-problem` })
    const check = () => {
      const text = problemWith(option.kind, values[option.id] ?? option.kind.default)
      setText(problem, text)
      return text === ''
    }
    checks.push(check)
    const controls = createControls(option, (value) => {
      values = { ...values, [option.id]: value }
      check()
      button.disabled = !checks.every((it) => it())
    })
    for (const it of controls) it.setAttribute('aria-describedby', problem.id)
    const about = option.description ? [html('small', {}, option.description)] : []
    const [only, ...more] = controls
    const isGroup = more.length > 0
    const id = `option-${option.id}`
    // A click on the name of a single control goes to the control, and turns a switch on or off.
    const name = isGroup
      ? html('span', { id }, option.name)
      : html('label', { for: id }, option.name)
    if (!isGroup) only?.setAttribute('id', id)
    return html(
      'div',
      { class: 'field', ...(isGroup ? { role: 'group', 'aria-labelledby': id } : {}) },
      html('div', {}, name, ...about),
      html('div', { class: 'controls' }, ...inPlace(option.kind, controls)),
      problem,
    )
  })

  const form = html(
    'form',
    { class: 'options', 'aria-label': `Options for ${template.name}` },
    ...fields,
    html('p', { class: 'muted' }, 'You get a copy of your own, in ', html('code', {}, copiesIn)),
    html('div', { class: 'buttons' }, button),
  )
  form.noValidate = true
  form.addEventListener('submit', (event) => {
    event.preventDefault()
    if (button.disabled) return
    button.disabled = true
    setText(button, 'Starting…')
    void start(chosenIn(options, values)).finally(() => {
      button.disabled = false
      setText(button, 'Start building')
    })
  })
  return { form, button }
}

/** A switch is drawn by what is around it. All other controls look as they are. */
const inPlace = ({ type }: TemplateOptionKind, controls: readonly HTMLElement[]): HTMLElement[] =>
  type === 'switch'
    ? [html('label', { class: 'switch' }, ...controls, html('i', { 'aria-hidden': 'true' }))]
    : [...controls]

/** The controls for one option. `set` hears each change. */
function createControls(
  { kind }: TemplateOption,
  set: (value: Chosen) => void,
): (HTMLInputElement | HTMLSelectElement)[] {
  switch (kind.type) {
    case 'switch': {
      const input = html('input', { type: 'checkbox', role: 'switch' })
      input.checked = kind.default
      input.addEventListener('change', () => {
        set(input.checked)
      })
      return [input]
    }
    case 'text': {
      const input = html('input', { type: 'text', maxlength: String(LONGEST_TEXT) })
      input.value = kind.default
      input.addEventListener('input', () => {
        set(input.value)
      })
      return [input]
    }
    case 'people': {
      const { min, max } = kind
      const input = html('input', { type: 'number', min: String(min), max: String(max), step: '1' })
      input.value = String(kind.default)
      input.addEventListener('input', () => {
        // Without a number it is NaN, which is wrong too.
        set(input.valueAsNumber)
      })
      return [input]
    }
    case 'choice': {
      const choices = kind.choices.map(({ id, name }) => [id, name] as const)
      return [createSelect(choices, kind.default, set)]
    }
    case 'hours':
      return createHours(kind, set)
  }
}

function createHours(
  { within, default: preset }: Extract<TemplateOptionKind, { type: 'hours' }>,
  set: (value: Chosen) => void,
): HTMLSelectElement[] {
  const times = timesIn(within, preset).map((it) => [it, it] as const)
  let hours = preset
  const createEnd = (part: 'start' | 'end', name: string) => {
    const select = createSelect(times, preset[part], (time) => {
      hours = { ...hours, [part]: time }
      set(hours)
    })
    select.setAttribute('aria-label', name)
    return select
  }
  return [createEnd('start', 'From'), createEnd('end', 'To')]
}

function createSelect(
  choices: readonly (readonly [id: string, name: string])[],
  chosen: string,
  set: (id: string) => void,
): HTMLSelectElement {
  const options = choices.map(([value, name]) => html('option', { value }, name))
  const select = html('select', {}, ...options)
  select.value = chosen
  select.addEventListener('change', () => {
    set(select.value)
  })
  return select
}
