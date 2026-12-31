type Attributes = Record<string, string>
type Child = Node | string

function fill<Made extends Element>(made: Made, attributes: Attributes, children: Child[]): Made {
  for (const [name, value] of Object.entries(attributes)) made.setAttribute(name, value)
  made.append(...children)
  return made
}

export function html<Tag extends keyof HTMLElementTagNameMap>(
  tag: Tag,
  attributes: Attributes = {},
  ...children: Child[]
): HTMLElementTagNameMap[Tag] {
  return fill(document.createElement(tag), attributes, children)
}

export function svg<Tag extends keyof SVGElementTagNameMap>(
  tag: Tag,
  attributes: Attributes = {},
  ...children: Child[]
): SVGElementTagNameMap[Tag] {
  return fill(document.createElementNS('http://www.w3.org/2000/svg', tag), attributes, children)
}

/** An icon drawn with lines in a square of 16 by 16. Its button has the name. */
export function icon(path: string): SVGSVGElement {
  return svg(
    'svg',
    { class: 'icon', viewBox: '0 0 16 16', 'aria-hidden': 'true' },
    svg('path', { d: path }),
  )
}

/** Panels call this for every state, 20 times a second, so it leaves the page alone if it can. */
export function setText(element: Element, text: string): void {
  if (element.textContent !== text) element.textContent = text
}

/**
 * Says when it is time to write a text again that changes in every frame: four times a second. A long
 * text costs much time in each frame, and nobody can follow it any faster.
 */
export class Pace {
  private waited = Infinity

  /** Whether it is time, when so many seconds have passed since the last call. */
  isDue(seconds: number): boolean {
    this.waited += seconds
    if (seconds > 0 && this.waited < 0.25) return false
    this.waited = 0
    return true
  }
}

/** For a button that stays pressed. The same goes for it as for `setText`. */
export function setPressed(button: HTMLButtonElement, pressed: boolean): void {
  const value = String(pressed)
  if (button.getAttribute('aria-pressed') !== value) button.setAttribute('aria-pressed', value)
}
