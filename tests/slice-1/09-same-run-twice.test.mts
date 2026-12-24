import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { test } from 'node:test'
import type { AddressList } from '../../app/src/shared/api.ts'
import { Building, oneRoom, program, temporaryFolder } from './building.mts'
import { report, run } from './existing.mts'

const DAYS = 30
/** With the BMS it takes longer, because it reads the devices every 5 simulated seconds. */
const DAYS_WITH_BMS = 2

test('9. The same 30 simulated days give identical data twice', async (t) => {
  const folder = temporaryFolder()
  const core = `"${program('bsim-core')}"`
  // The true value of every point, and also what the sensors report, because their noise is random.
  const listed = await run(`${core} addresses "${oneRoom}" --format json --protocol modbus-tcp`)
  const devices = JSON.parse(listed.stdout) as AddressList[]
  const sensors = devices.flatMap(({ device, points }) =>
    points.filter(({ access }) => access === 'read').map(({ point }) => `${device}/${point}`),
  )
  const all = join(folder, 'all.csv')
  await days(1, all)
  const [header = ''] = readFileSync(all, 'utf8').split('\n', 1)
  const points = header
    .split(',')
    .slice(1)
    .map((title) => title.replace(/ \[.*/, ''))
  const channels = [...points, ...sensors.map((it) => `${it}:measured`)]

  const files = ['first.csv', 'second.csv'].map((name) => join(folder, name))
  const withBms = Promise.all([changesWithBms(), changesWithBms()])
  await Promise.all([
    withBms,
    ...files.map((file) => days(DAYS, file, `--interval 60 --record ${channels.join()}`)),
  ])
  const [first, second] = files.map((file) => readFileSync(file))
  assert.ok(first && second?.equals(first), 'the files differ')

  const rows = first.toString('utf8').trimEnd().split('\n').slice(1)
  assert.equal(rows.length, DAYS * 24 * 60 + 1)
  // The noise is there, so this is more than one steady state, written again and again.
  const last = rows.slice(-60).map((row) => row.slice(row.indexOf(',')))
  assert.ok(new Set(last).size > 50, 'nothing moves')
  const [some, others] = await withBms
  assert.ok(some.length > 100, 'the BMS did nothing')
  assert.deepEqual(some, others)

  const hash = createHash('sha256').update(first).digest('hex').slice(0, 12)
  const values = rows.length * channels.length
  report(
    t,
    'tests/slice-1/09-same-run-twice.test.mts',
    `0 of ${values.toLocaleString('en')} values differ (${(first.length / 1e6).toFixed(1)} MB, SHA-256 ${hash}…)`,
    `with the BMS in step, the same ${String(some.length)} changes at the same times in ${String(DAYS_WITH_BMS)} days`,
  )

  async function days(count: number, out: string, options = ''): Promise<void> {
    const command = `${core} run "${oneRoom}" --batch --days ${String(count)} --out "${out}" ${options}`
    const { code, output } = await run(command)
    assert.equal(code, 0, output)
  }
})

/** The activity list of a building that the BMS runs from Monday, without the ports of the BMS. */
async function changesWithBms(): Promise<unknown[]> {
  const building = await Building.start('2026-01-12T00:00:00')
  try {
    const end = `2026-01-${String(12 + DAYS_WITH_BMS)}T00:00:00`
    await building.send({ type: 'set-mode', mode: { type: 'batch' } })
    await building.untilTime(end)
    const changes = building.activity.filter(({ time }) => time < end)
    return changes.map((it) => ({ ...it, who: it.who.replace(/:\d+$/, '') }))
  } finally {
    await building.stop()
  }
}
