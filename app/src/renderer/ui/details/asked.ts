import type { Building } from '../../state/building'
import type { Outcome } from '../../state/commands'

interface Latest<Value> {
  readonly value: Value
  /** The newest moment of the building when the core accepted it. */
  readonly until?: Building | undefined
  readonly isAnswered?: true
}

/**
 * What a control shows while the core has not answered: what the user asked for. When the core
 * refuses it, the control goes back to what the building has.
 */
export class Asked<Value> {
  #latest: Latest<Value> | undefined

  /** `actual` is what `building` has. */
  shown(actual: Value, building: Building): Value {
    const latest = this.#latest
    if (!latest) return actual
    // The state after the answer is the first that has the change for sure.
    if (latest.isAnswered && latest.until !== building) {
      this.#latest = undefined
      return actual
    }
    return latest.value
  }

  /** Shows `value` until `answer` is there. `newest` gives the building at that time. */
  async ask(
    value: Value,
    answer: Promise<Outcome>,
    newest: () => Building | undefined,
  ): Promise<Outcome> {
    const mine: Latest<Value> = { value }
    this.#latest = mine
    const outcome = await answer
    // Something else may have been asked for in the meantime.
    if (this.#latest === mine) {
      if (outcome.accepted) this.#latest = { value, until: newest(), isAnswered: true }
      else this.#latest = undefined
    }
    return outcome
  }
}
