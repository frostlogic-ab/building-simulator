// What `speed.mjs` makes of the numbers of `core/benches/office.rs`. One run looks like this:
//
//   { "winter": { "mean_ms": 0.4, "slowest_minute_ms": 0.5, "domains_ms": { "air flow": 0.04 } } }

/** A step that takes this many times as long as before is worth a warning. */
const SLOWER = 1.2

/** The lowest of each number in several runs. */
export function lowest(runs) {
  const [first] = runs
  if (typeof first === 'number') return Math.min(...runs)
  return Object.fromEntries(
    Object.keys(first).map((name) => [name, lowest(runs.map((it) => it[name]))]),
  )
}

/** A sentence for each moment from which a step takes much longer than before. */
export function compared(before, after) {
  return Object.keys(after).flatMap((moment) => {
    const [was, is] = [before[moment], after[moment]]
    if (!was || is.mean_ms < was.mean_ms * SLOWER) return []
    const more = Object.keys(is.domains_ms)
      .map((name) => [name, is.domains_ms[name] - (was.domains_ms[name] ?? 0)])
      .toSorted(([, a], [, b]) => b - a)
    const [name, extra] = more[0]
    const longer = Math.round((is.mean_ms / was.mean_ms - 1) * 100)
    return `A step of the office in ${moment} takes ${longer}% longer than before: ${ms(is.mean_ms)} and not ${ms(was.mean_ms)}. Most of that is in the ${name}: ${ms(extra)} more.`
  })
}

/** A table with every number before and after. */
export function tableOf(before, after) {
  const rows = Object.entries(after).flatMap(([moment, is]) => {
    const was = before[moment]
    const row = (name, from, to) => `| ${moment} | ${name} | ${ms(from)} | ${ms(to)} |`
    return [
      row('**mean**', was?.mean_ms, is.mean_ms),
      row('slowest minute', was?.slowest_minute_ms, is.slowest_minute_ms),
      ...Object.entries(is.domains_ms).map(([name, it]) => row(name, was?.domains_ms[name], it)),
    ]
  })
  return ['| From | What | Before | Now |', '|---|---|---|---|', ...rows].join('\n')
}

const ms = (it) => (it === undefined ? '-' : `${it.toFixed(3)} ms`)
