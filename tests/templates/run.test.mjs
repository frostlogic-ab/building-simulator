// Tests of run.mjs, with templates that are made here from `buildings/one-room` and what is in
// `fixtures/`: one that is as it should be, and one with a deliberate fault.
//
//   node --test tests/templates/run.test.mjs

import assert from 'node:assert/strict'
import { execFile } from 'node:child_process'
import { cpSync, mkdirSync, mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { after, before, describe, test } from 'node:test'
import { promisify } from 'node:util'
import { TOLERANCE_K, differenceOf, problemsIn, startsOf } from './run.mjs'

const root = join(import.meta.dirname, '../..')
/** Long enough to build the core and the BMS too. */
const TIME = { timeout: 15 * 60_000 }

let temporary
/** Where the templates of the fixtures are, ready to be copied to a folder of templates. */
let made

before(async () => {
  temporary = mkdtempSync(join(tmpdir(), 'bsim-test-of-templates-'))
  made = join(temporary, 'made')
  const make = async (name) => {
    const folder = join(made, name)
    cpSync(join(root, 'buildings/one-room'), folder, { recursive: true })
    rmSync(join(folder, 'bms/data'), { recursive: true, force: true })
    cpSync(join(import.meta.dirname, 'fixtures', name), folder, { recursive: true })
    // Made here, so that the fixtures need no change when the format of moments does.
    const makeMoments = ['make-moments', folder, '--days', '1']
    const cargo = ['run', '--release', '--quiet', '--package=bsim-core', '--', ...makeMoments]
    await promisify(execFile)('cargo', cargo, { cwd: root })
  }
  await Promise.all(['warm-room', 'cold-room'].map(make))
}, TIME)

after(() => rmSync(temporary, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 }))

/** Runs the script for a day of each template in `folder`, as anyone would. */
function run(folder) {
  const args = [join(import.meta.dirname, 'run.mjs'), '--days', '1', '--templates', folder]
  // On GitHub it writes the problems in another form.
  const env = { ...process.env, GITHUB_ACTIONS: '' }
  return new Promise((done) => {
    execFile(process.execPath, args, { env }, (error, stdout, stderr) => {
      const problems = stderr.split('\n').filter((it) => it.startsWith('WRONG: '))
      done({ code: error ? error.code : 0, stdout, stderr, problems })
    })
  })
}

describe('a folder with templates', { concurrency: true }, () => {
  test('one that is as it should be passes, with a report', TIME, async () => {
    const folder = join(temporary, 'one')
    cpSync(join(made, 'warm-room'), join(folder, 'warm-room'), { recursive: true })
    const { code, stdout, stderr } = await run(folder)
    assert.equal(code, 0, stderr)
    assert.match(stdout, /^warm-room, start$/m)
    assert.match(stdout, /Energy balance: \d+\.\d kWh in, .* Missing: -?0\.\d+% \(at most 0\.5%\)/)
    assert.match(stdout, /Time per step: \d+\.\d+ ms .* for 172800 steps/)
    const row =
      /Open office +([\d.]+) °C, Tuesday 2026-01-13 \d\d:00 +([\d.]+) °C, .* 18\.3 to 23 °C/
    const [, coldest, warmest] = row.exec(stdout) ?? assert.fail(stdout)
    assert.ok(Number(coldest) < Number(warmest), `${coldest} to ${warmest} °C`)
  })

  // The script is the same as above. Only the folders are new.
  test(
    'new folders are tested too, and a fault is told with room, time and value',
    TIME,
    async () => {
      const folder = join(temporary, 'more')
      cpSync(made, folder, { recursive: true })
      mkdirSync(join(folder, 'empty'))
      const { code, stdout, stderr, problems } = await run(folder)
      assert.equal(code, 1, stderr)
      assert.match(stdout, /^warm-room, start$/m)
      assert.match(stdout, /^cold-room, start$/m)

      assert.equal(problems.length, 2, stderr)
      assert.match(problems[0], /^WRONG: empty: it has no template\.json$/)
      const fault =
        /^WRONG: cold-room, start: Open office \(room-1\) is outside 18\.3 to 23 °C for \d+ hours, the first from Tuesday 2026-01-13 (\d\d):00 with ([\d.]+) °C, the worst from Tuesday 2026-01-13 23:00 with ([\d.]+) °C$/
      const [, hour, first, worst] = fault.exec(problems[1]) ?? assert.fail(problems[1])
      // It was warm at the start, and cools all day. The other room is as cold only at night.
      assert.ok(Number(hour) > 0, `from ${hour}:00`)
      assert.ok(Number(first) >= 18 && Number(first) <= 18.3, `${first} °C`)
      assert.ok(Number(worst) < Number(first), `${worst} °C`)
    },
  )
})

describe('the report of a run', () => {
  const report = (hours, wrong = []) => ({
    energy: { wrong },
    rooms: [
      {
        id: 'shop',
        name: 'Shop',
        hours: hours.map((mean_c, hour) => ({ from: `2026-07-20T0${hour}:00:00`, mean_c })),
      },
    ],
  })
  const limits = { shop: { min_c: 18, max_c: 25 } }

  test('has no problem at the limits', () => {
    assert.deepEqual(problemsIn(report([18, 21, 25]), limits), [])
  })

  test('has a problem when the heat does not add up', () => {
    const [problem] = problemsIn(report([20], ['coil: 5 kJ went missing']), limits)
    assert.equal(problem, 'the heat does not add up in coil: 5 kJ went missing')
  })

  test('has a problem when a building with cables got no electricity', () => {
    const withElectricity = (electricity_kwh) => {
      const it = report([20])
      return { ...it, energy: { ...it.energy, electricity_kwh } }
    }
    assert.deepEqual(problemsIn(withElectricity(12), limits, true), [])
    assert.deepEqual(problemsIn(withElectricity(null), limits, false), [])
    for (const none of [0, null, undefined]) {
      const [problem] = problemsIn(withElectricity(none), limits, true)
      assert.equal(problem, 'it has cables, but no electricity came in from a supply')
    }
  })

  test('has a problem when a room is too warm, or has no temperature', () => {
    assert.deepEqual(problemsIn(report([20, 25.4, 26.1, 21]), limits), [
      'Shop (shop) is outside 18 to 25 °C for 2 hours, the first from Monday 2026-07-20 01:00 ' +
        'with 25.4 °C, the worst from Monday 2026-07-20 02:00 with 26.1 °C',
    ])
    assert.match(problemsIn(report([20, null]), limits)[0], /for 1 hour, .* with no number/)
  })

  test('has a problem when nobody has said what is normal', () => {
    for (const none of [undefined, {}]) {
      assert.match(problemsIn(report([20]), none)[0], /Shop \(shop\) has no normal_temperatures/)
    }
  })
})

describe('the same run over other protocols', () => {
  const report = (...means) => ({
    rooms: [
      {
        id: 'shop',
        name: 'Shop',
        hours: means.map((mean_c, hour) => ({ from: `2026-07-20T0${hour}:00:00`, mean_c })),
      },
    ],
  })

  test('is as warm within the tolerance', () => {
    const { largest, problems } = differenceOf(report(20, 21), report(20, 21 + TOLERANCE_K / 2))
    assert.deepEqual(problems, [])
    assert.ok(Math.abs(largest - TOLERANCE_K / 2) < 1e-9, `${largest} K`)
  })

  test('is a problem when a room is warmer or colder in one hour', () => {
    const { problems } = differenceOf(report(20, 21, 22), report(20, 21.5, 21.8))
    assert.deepEqual(problems, [
      'Shop (shop) is 0.50 K from what it is over modbus-tcp in the hour from ' +
        'Monday 2026-07-20 01:00, and at most 0.1 K is allowed',
    ])
  })

  test('is a problem when an hour or a room or a number is missing', () => {
    const whole = report(20, 21)
    for (const other of [report(20), report(20, 21, 22), report(20, null), { rooms: [] }]) {
      assert.equal(differenceOf(whole, other).problems.length, 1)
      assert.equal(differenceOf(whole, other).largest, Infinity)
    }
  })
})

test('a template is tested from each of its saved moments', () => {
  const choice = (id) => ({ id, moment: `moments/${id}.json` })
  const season = { id: 'season', kind: { choice: { choices: [choice('cold'), choice('hot')] } } }
  const name = { id: 'name', kind: { text: { default: 'Shop' } } }
  assert.deepEqual(startsOf({ options: [name, season] }), [
    { name: 'cold', moment: 'moments/cold.json', options: { season: 'cold' } },
    { name: 'hot', moment: 'moments/hot.json', options: { season: 'hot' } },
  ])
  assert.deepEqual(startsOf({ options: [name] }), [])
})
