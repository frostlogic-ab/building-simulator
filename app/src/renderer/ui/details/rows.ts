import type { Building } from '../../state/building'

/** What one tab of the panel shows. */
export interface Tab {
  readonly elements: readonly HTMLElement[]
  /** Whether there is anything for it to show. A tab without this always has. */
  readonly isOf?: (building: Building) => boolean
  update(building: Building): void
}

/** A line of a list on the page, which stays there while its values change. */
export interface Line {
  readonly element: HTMLElement
}

/** Keeps one line in `parent` for each item, and makes them again only when the items differ. */
export class Rows<Made extends Line> {
  #lines: Made[] = []
  #shown = ''
  readonly #parent: HTMLElement
  readonly #create: (id: string) => Made

  constructor(parent: HTMLElement, create: (id: string) => Made) {
    this.#parent = parent
    this.#create = create
  }

  update<Item extends { readonly id: string }>(
    items: readonly Item[],
    show: (line: Made, item: Item) => void,
  ): void {
    const key = JSON.stringify(items.map(({ id }) => id))
    if (key !== this.#shown) {
      this.#shown = key
      this.#lines = items.map(({ id }) => this.#create(id))
      this.#parent.replaceChildren(...this.#lines.map(({ element }) => element))
    }
    items.forEach((item, index) => {
      const line = this.#lines[index]
      if (line) show(line, item)
    })
  }
}
