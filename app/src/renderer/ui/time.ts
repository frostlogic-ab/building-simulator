import type { ClockMode, Command } from '../../shared/api'
import type { Building } from '../state/building'
import type { Outcome } from '../state/commands'
import { formatNumber } from './format'
import { holdsTime } from './programs'

/** Simulated seconds for each real second. */
export const SPEEDS = [1, 60, 600] as const

const PACE: Partial<Record<number, string>> = {
  1: 'Real time',
  60: 'One hour takes a minute',
  600: 'A night takes about a minute',
}

/** The measured speed moves a little all the time. Within this share, it is the chosen one. */
const STEADY = 0.02
/** Below this share of the chosen speed, the bar says that it is slower. */
const SLOWER = 0.9

/** What the time bar says about one moment. */
export interface TimeInWords {
  /** Hours and minutes. */
  readonly clock: string
  /** With the colon before it. Empty when time runs too fast to read them. */
  readonly seconds: string
  readonly date: string
  readonly paused: boolean
  /** The speed that was asked for. `undefined` when time stands still. */
  readonly chosen: number | undefined
  /** The speed that the core has measured. */
  readonly trueSpeed: string
  /** Whether the building goes clearly slower than was asked for. */
  readonly slower: boolean
  readonly pace: string
  /** Whether to say that software from outside is not waited for. */
  readonly tooFastForOthers: boolean
}

export function timeInWords(building: Building): TimeInWords {
  const { time, mode, true_speed: measured, held_by: heldBy, programs } = building
  const paused = mode.type === 'paused' || mode.type === 'step'
  const chosen = speedOf(mode)
  const slower = chosen !== undefined && measured !== null && measured < chosen * SLOWER
  const waiting = programs.some((program) => holdsTime(program, heldBy))

  let pace = (chosen !== undefined && PACE[chosen]) || ''
  if (paused) pace = 'Paused'
  else if (waiting) pace = 'Waiting for your program'
  else if (slower) pace = `Slower than ${formatSpeed(chosen)}`

  // The time has no time zone. Reading it as UTC keeps that of this computer out of it.
  const [weekday, day, month] = new Date(`${time}Z`).toUTCString().split(/,? /)
  return {
    clock: time.slice(11, 16),
    seconds: paused || chosen === 1 ? time.slice(16, 19) : '',
    date: `${weekday ?? ''} ${String(Number(day))} ${month ?? ''}`,
    paused,
    chosen,
    trueSpeed: measured === null ? '–' : formatSpeed(settled(measured, chosen)),
    slower,
    pace,
    tooFastForOthers: !paused && chosen !== 1,
  }
}

function speedOf(mode: ClockMode): number | undefined {
  if (mode.type === 'live') return 1
  return mode.type === 'fast' ? mode.speed : undefined
}

const settled = (measured: number, chosen = 0): number =>
  Math.abs(measured - chosen) <= chosen * STEADY ? chosen : measured

function formatSpeed(speed: number): string {
  return `${formatNumber(speed, Number.isInteger(speed) || speed >= 10 ? 0 : 1)}×`
}

/** Sets how fast time goes, and remembers it over a pause. */
export class TimeControl {
  readonly #send: (command: Command) => Promise<Outcome>
  readonly #refused: (reason: string) => void
  #mode: ClockMode | undefined
  #beforePause: ClockMode = { type: 'live' }

  constructor(send: (command: Command) => Promise<Outcome>, refused: (reason: string) => void) {
    this.#send = send
    this.#refused = refused
  }

  /** Takes in the mode that the core is in. Anyone may have set it. */
  follow(mode: ClockMode): void {
    this.#mode = mode
    if (!this.#paused) this.#beforePause = mode
  }

  setSpeed(speed: number): void {
    this.#set(speed === 1 ? { type: 'live' } : { type: 'fast', speed })
  }

  togglePause(): void {
    this.#set(this.#paused ? this.#beforePause : { type: 'paused' })
  }

  get #paused(): boolean {
    return this.#mode?.type === 'paused' || this.#mode?.type === 'step'
  }

  #set(mode: ClockMode): void {
    void this.#send({ type: 'set-mode', mode }).then((outcome) => {
      if (!outcome.accepted) this.#refused(outcome.reason)
    })
  }
}
