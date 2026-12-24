import assert from 'node:assert/strict'
import { test } from 'node:test'
import { Building } from './building.mts'
import { cargoTest, report } from './existing.mts'

const ROOM = 'room-unit-1/room-temperature'

// Nobody can wait for a working day in real time. So the room is looked at for the first ten minutes
// of one, after a night without heating. Beside that, the BMS must decide the same at 1× as at 600×,
// where whole days are tested.
test('3. The BMS holds the room at 21 ± 0.5 °C in working hours, at 1×', async (t) => {
  await Promise.all([
    cargoTest(t, 'bsim-bms', 'with_core', 'ten_minutes_at_1x_give_the_same_setpoints_as_at_600x'),
    tenMinutesAtWork().then((measured) => {
      report(t, 'tests/slice-1/03-room-at-1x.test.mts', measured)
    }),
  ])
})

async function tenMinutesAtWork(): Promise<string> {
  const building = await Building.start('2026-01-11T18:00:00')
  try {
    await building.send({ type: 'set-mode', mode: { type: 'fast', speed: 600 } })
    await building.untilTime('2026-01-12T07:00:00')
    await building.send({ type: 'set-mode', mode: { type: 'live' } })
    // The state before it can be half a simulated minute old.
    await building.until('1×', ({ mode }) => mode.type === 'live')
    const begun = { real: performance.now(), time: Date.parse(building.time) }
    let [coldest, warmest, looks] = [Infinity, -Infinity, 0]
    const minutes = () => (Date.parse(building.time) - begun.time) / 60_000
    await building.until(
      'ten minutes at 1×',
      () => {
        const room = building.number(ROOM)
        assert.ok(Math.abs(room - 21) <= 0.5, `${String(room)} °C at ${building.time}`)
        coldest = Math.min(coldest, room)
        warmest = Math.max(warmest, room)
        looks += 1
        return minutes() >= 10
      },
      700,
    )
    const speed = (minutes() * 60_000) / (performance.now() - begun.real)
    assert.ok(Math.abs(speed - 1) < 0.02, `it ran at ${String(speed)}×`)
    assert.ok(looks > 1000)
    return `room ${coldest.toFixed(2)} to ${warmest.toFixed(2)} °C from 07:00 to 07:10, at ${speed.toFixed(2)}×`
  } finally {
    await building.stop()
  }
}
