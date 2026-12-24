import assert from 'node:assert/strict'
import { test } from 'node:test'
import { Building } from './building.mts'
import { OutsideClient } from './client.mts'
import { report } from './existing.mts'

const WATER = 'ahu-1/coil-return-water'
const FANS = ['ahu-1/supply-fan', 'ahu-1/extract-fan']
const ROUNDS = 20

test('6. Frost protection stops the unit, whatever the network says', async (t) => {
  // At work, with −10 °C outdoors.
  const building = await Building.start('2026-01-12T08:00:00')
  let client: OutsideClient | undefined
  try {
    client = await OutsideClient.start(building.addresses)
    await building.send({ type: 'set-mode', mode: { type: 'fast', speed: 600 } })
    await building.untilTime('2026-01-12T09:00:00')
    assert.ok(building.isOn('ahu-1/running'))
    assert.equal(building.number('outdoor/temperature'), -10)

    await building.send(
      { type: 'change-physically', point: 'shut-off-valve-1/open', value: false },
      { type: 'set-hand', point: 'ahu-1/wheel', value: 0 },
    )
    const stopped = Date.parse(building.time)
    let coldest = Infinity
    await building.until('frost protection stops the unit', () => {
      coldest = Math.min(coldest, building.number(WATER))
      return building.isOn('ahu-1/frost-alarm') && FANS.every((fan) => building.number(fan) === 0)
    })
    const minutes = (Date.parse(building.time) - stopped) / 60_000

    // Everything that the network can ask for, over and over, while hours pass.
    const from = building.time
    const listed = building.activity.length
    let running = 0
    let done = false
    const watch = building.until('the client is done', () => {
      coldest = Math.min(coldest, building.number(WATER))
      if (building.isOn('ahu-1/running') || FANS.some((fan) => building.number(fan) > 0)) running++
      return done
    })
    let writes = 0
    const order = async (point: string, value: number) => {
      await client?.write('ahu-1', point, value)
      writes += 1
    }
    for (let round = 0; round < ROUNDS; round++) {
      await order('auto', 0)
      await order('auto', 1)
      await order('fan-speed-setpoint', round % 2 ? 100 : 60)
      await order('supply-air-setpoint', round % 2 ? 40 : 10)
      await order('alarm-acknowledge', 1)
      const next = new Date(Date.parse(`${building.time}Z`) + 6 * 60_000).toISOString()
      await building.untilTime(next.slice(0, 19))
    }
    const hours = (Date.parse(building.time) - Date.parse(from)) / 3_600_000
    done = true
    await watch
    assert.equal(running, 0, 'it ran again')
    // That was seen 20 times a second. The activity list also has what happens in between.
    const moved = building.activity
      .slice(listed)
      .filter((it) => 'point' in it && FANS.includes(it.point))
    assert.deepEqual(moved, [])
    assert.ok(coldest > 0, `the water in the coil was at ${String(coldest)} °C`)
    // The core has taken all of these writes.
    const asked = building.activity.filter(({ who }) => who.startsWith('127.0.0.1:'))
    assert.ok(asked.length >= ROUNDS * 4, `${String(asked.length)} writes`)

    // The same client can start it once there is heat again, so it was heard all the time.
    await building.send({ type: 'change-physically', point: 'shut-off-valve-1/open', value: true })
    await building.until('the water is warm', () => building.number(WATER) > 30)
    await order('alarm-acknowledge', 1)
    await building.until('the unit runs again', () => building.isOn('ahu-1/running'))

    report(
      t,
      'tests/slice-1/06-frost-protection.test.mts',
      `stopped after about ${minutes.toFixed(0)} min, and stayed so for ${hours.toFixed(1)} h and ${String(writes - 1)} writes`,
      `coldest water ${coldest.toFixed(1)} °C`,
    )
  } finally {
    client?.stop()
    await building.stop()
  }
})
