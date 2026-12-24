import { html, setText } from '../dom'
import type { Limits } from './week'
import type { Mark } from './words'

export interface Slider {
  readonly element: HTMLElement
  /**
   * Shows what counts now, and between which limits it can be changed. It waits while the user has
   * hold of the slider.
   */
  readonly show: (value: number | undefined, isEnabled: boolean, limits?: Limits) => void
}

/** A slider that calls `changed` when the user lets go of it. */
export function createSlider(
  label: string,
  first: Limits & { step: number },
  format: (value: number) => string,
  changed: (value: number) => Promise<unknown>,
): Slider {
  let { min, max } = first
  const output = html('output')
  const input = html('input', {
    type: 'range',
    min: String(min),
    max: String(max),
    step: String(first.step),
    // Without the value, which `ariaValueText` has.
    'aria-label': label,
  })
  const element = html('label', { class: 'slider' }, html('span', {}, label), output, input)
  let isBeingSent = false

  const write = (value: number) => {
    const text = format(value)
    setText(output, text)
    input.ariaValueText = text
    input.style.setProperty('--filled', `${String(((value - min) / (max - min || 1)) * 100)}%`)
  }
  input.addEventListener('input', () => {
    write(input.valueAsNumber)
  })
  input.addEventListener('change', () => {
    isBeingSent = true
    void changed(input.valueAsNumber).finally(() => {
      isBeingSent = false
    })
  })

  return {
    element,
    show: (value, isEnabled, limits = first) => {
      input.disabled = !isEnabled || value === undefined
      if (isBeingSent || input.matches(':active')) return
      if (value === undefined) {
        setText(output, '–')
        return
      }
      min = limits.min
      max = limits.max
      input.min = String(min)
      input.max = String(max)
      input.value = String(value)
      write(value)
    },
  }
}

/** A coloured mark with a word, which `show` changes. */
export function createMark(): { element: HTMLElement; show: (mark: Mark) => void } {
  const dot = html('i')
  const word = html('span')
  return {
    element: html('span', { class: 'mark-and-word' }, dot, word),
    show: ({ colour, text }) => {
      dot.className = `state-mark ${colour}`
      setText(word, text)
    },
  }
}
