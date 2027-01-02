import type { Chosen, Hours, TemplateOption, TemplateOptionKind } from '../../../shared/api'
import type { ChosenOptions } from '../../../shared/start-api'

/** What the fields of the options say now, by the ids of the options. */
export type Values = Readonly<Record<string, Chosen>>

/** The core allows no longer text. */
export const LONGEST_TEXT = 100

/** In minutes: how far apart the hours are that can be chosen. */
const STEP = 30

export const defaultsOf = (options: readonly TemplateOption[]): Values =>
  Object.fromEntries(options.map(({ id, kind }) => [id, kind.default]))

/** Only what is not at its default, because the core changes nothing for the rest. */
export function chosenIn(options: readonly TemplateOption[], values: Values): ChosenOptions {
  return Object.fromEntries(
    options.flatMap(({ id, kind }) => {
      const value = values[id]
      return value === undefined || isSame(value, kind.default) ? [] : [[id, value]]
    }),
  )
}

function isSame(a: Chosen, b: Chosen): boolean {
  if (typeof a !== 'object' || typeof b !== 'object') return a === b
  return a.start === b.start && a.end === b.end
}

/** Why this cannot be chosen, for the user. Empty when it can. */
export function problemWith(kind: TemplateOptionKind, value: Chosen): string {
  switch (kind.type) {
    case 'text':
      return typeof value === 'string' && value.trim() ? '' : 'Write something here.'
    case 'people': {
      const isRight =
        typeof value === 'number' &&
        Number.isInteger(value) &&
        value >= kind.min &&
        value <= kind.max
      return isRight ? '' : `From ${String(kind.min)} to ${String(kind.max)}.`
    }
    case 'hours':
      return typeof value === 'object' && value.start < value.end
        ? ''
        : 'The end must be after the start.'
    case 'choice':
    case 'switch':
      return ''
  }
}

/** The times that can be chosen: every half hour, and the defaults. */
export function timesIn(within: Hours, preset: Hours): string[] {
  const [first, last] = [minutesOf(within.start), minutesOf(within.end)]
  const times = new Set([within.start, within.end, preset.start, preset.end])
  for (let at = Math.ceil(first / STEP) * STEP; at <= last; at += STEP) times.add(clockAt(at))
  return [...times].sort()
}

const minutesOf = (time: string) => Number(time.slice(0, 2)) * 60 + Number(time.slice(3, 5))

const clockAt = (minutes: number) =>
  [Math.floor(minutes / 60), minutes % 60].map((it) => String(it).padStart(2, '0')).join(':')
