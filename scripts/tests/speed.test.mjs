import assert from 'node:assert/strict'
import { test } from 'node:test'
import { compared, lowest, tableOf } from '../speed-of-runs.mjs'

const run = (mean, air = 0.1, water = 0.2) => ({
  winter: {
    mean_ms: mean,
    slowest_minute_ms: mean * 1.1,
    domains_ms: { 'air flow': air, 'water flow': water },
  },
})

test('the lowest of each number counts, because other programs only make a run longer', () => {
  const { winter } = lowest([run(0.5, 0.3), run(0.4, 0.2), run(0.9, 0.1)])
  assert.equal(winter.mean_ms, 0.4)
  assert.equal(winter.domains_ms['air flow'], 0.1)
})

test('there is a warning from 20% on, and it says where the time goes', () => {
  assert.deepEqual(compared(run(1), run(1.19)), [])
  assert.deepEqual(compared(run(1), run(0.5)), [])
  const [warning, ...others] = compared(run(1), run(1.25, 0.1, 0.45))
  assert.deepEqual(others, [])
  assert.match(warning, /office in winter takes 25% longer/)
  assert.match(warning, /1\.250 ms and not 1\.000 ms/)
  assert.match(warning, /in the water flow: 0\.250 ms more/)
})

test('a moment and a domain that were not there before are only shown', () => {
  const after = { ...run(1), summer: run(5).winter }
  after.winter.domains_ms['new one'] = 0.01
  assert.deepEqual(compared(run(1), after), [])
  const table = tableOf(run(1), after)
  assert.match(table, /\| winter \| new one \| - \| 0\.010 ms \|/)
  assert.match(table, /\| summer \| \*\*mean\*\* \| - \| 5\.000 ms \|/)
})
