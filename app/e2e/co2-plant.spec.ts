import { cp, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { expect, test, type ElectronApplication, type Locator, type Page } from '@playwright/test'
import { readFromCore, sendToCore, stateOfCore } from './core-commands'
import { launchApp } from './launch'
import { untilSharp } from './resolution'

// Drawing takes a while on a computer without a graphics card.
test.describe.configure({ mode: 'serial', timeout: 360_000 })

const SUPERMARKET = join(import.meta.dirname, '../../templates/supermarket')
/** Carbon dioxide has no liquid above this, in bar on a gauge. */
const CRITICAL = 72.76
/** What the legend calls the states of the refrigerant, in small letters. */
const STATES = ['hot gas', 'above critical', 'liquid', 'mixture', 'cold gas']
const [RACK, COOLER] = ['CR-1 Compressor rack', 'GC-1 Roof cooler']

let folder: string
let app: ElectronApplication
let page: Page
const problems: string[] = []

test.beforeAll(async () => {
  test.setTimeout(150_000)
  folder = await mkdtemp(join(tmpdir(), 'bsim-co2-'))
  await cp(SUPERMARKET, folder, { recursive: true })
  const file = join(folder, 'building.json')
  const building = JSON.parse(await readFile(file, 'utf8')) as Record<string, unknown>
  // A summer day at noon, so that it can become a hot one.
  await writeFile(file, JSON.stringify({ ...building, start: '2026-07-20T12:00:00' }))
  app = await launchApp({ BSIM_BUILDING: folder })
  page = await app.firstWindow()
  page.on('pageerror', (error) => problems.push(error.message))
  page.on('console', (message) => {
    if (message.type() === 'error') problems.push(message.text())
  })
  await app.evaluate(({ BrowserWindow }) => {
    BrowserWindow.getAllWindows()[0]?.setContentSize(1440, 900)
  })
  await expect(page.locator('#stage')).toHaveAttribute('data-renderer', /./, { timeout: 100_000 })
})

test.afterAll(async () => {
  await app.close()
  await rm(folder, { recursive: true, force: true })
})

const panel = () => page.locator('#right')
const diagram = () => panel().locator('.ph-diagram')
const coolerLine = () => diagram().locator('.cycle [data-part="gc-1/coil"]')
const corner = (id: string) => diagram().locator(`[data-corner="cr-1/${id}"] td`)
const label = (name: string) =>
  page
    .locator('#sensor-labels li')
    .filter({ has: page.getByText(name, { exact: true }) })
    .locator('b')
const value = (name: string) =>
  panel()
    .locator('.values > div')
    .filter({ has: page.getByText(name, { exact: true }) })
    .locator('dd')
const numberIn = async (text: Locator) =>
  Number((await text.first().innerText()).replace('−', '-').match(/-?[\d.]+/)?.[0])
const picture = async (name: string) => {
  await untilSharp(page)
  await page.screenshot({ path: test.info().outputPath(`${name}.png`) })
}
const run = (speed: number) => sendToCore(page, { type: 'set-mode', mode: { type: 'fast', speed } })
const pause = () => sendToCore(page, { type: 'set-mode', mode: { type: 'paused' } })
const truth = async (point: string) => Number((await readFromCore(page, point))?.true_value)

const attributes = async (all: Locator, name: string) =>
  Promise.all((await all.all()).map((it) => it.getAttribute(name)))

async function choose(name: string) {
  await page.locator('.look-at').getByRole('button', { name, exact: true }).dispatchEvent('click')
  await expect(panel().getByRole('heading', { name, exact: true })).toBeVisible()
}

interface Flow {
  name: string
  state: string
  moves: boolean
  colour: string
}

/** What is said of the refrigerant in the picture, for those who cannot see it. */
async function flows(): Promise<Flow[]> {
  const text = (await page.locator('#flows-in-3d').textContent()) ?? ''
  const sentence = new RegExp(
    `([^:#]+): (${STATES.join('|')}) at [^,]+, (moving|standing still), (#[0-9a-f]{6})\\.`,
    'g',
  )
  return [...text.matchAll(sentence)].map(([, name = '', state = '', moves, colour = '']) => ({
    name: name.trim(),
    state,
    moves: moves === 'moving',
    colour,
  }))
}
const flow = async (name: string) => (await flows()).find((it) => it.name === name)

/** Whether both temperature levels are cooled, and the gas leaves the roof as it does in this weather. */
async function isSettled(isAbove: boolean): Promise<boolean> {
  const { points, refrigerant_circuits: circuits = [] } = await stateOfCore(page)
  const number = (point: string) => Number(points[point]?.true_value)
  const cooled = circuits
    .flatMap(({ places }) => places)
    .find(({ at }) => at.type === 'between' && at.equipment === 'cr-1' && at.place === 'cooled-gas')
  const [pressure, outdoors] = [number('cr-1/high-pressure'), number('outdoor/temperature')]
  const isThere = isAbove
    ? cooled?.phase === 'supercritical' && pressure > CRITICAL + 5 && outdoors > 31.9
    : cooled?.phase === 'liquid' && pressure < CRITICAL - 5 && outdoors < 12
  const states = await attributes(coolerLine(), 'data-state')
  const wanted = isAbove ? 'supercritical' : 'liquid'
  // After the start of a building, the pressures are right before the compressors have warmed the gas.
  const isHot = (await flow('hot gas pipe'))?.state !== 'cold gas'
  return isThere && isHot && states.length === 2 && states.every((it) => it === wanted)
}

/**
 * Lets the plant follow the weather until it has settled, and stops the clock there. Its compressors start
 * and stop, and after the start of a building the cooler still has gas in it. So it looks again when the
 * clock stands still, and goes on if that was only for a moment.
 */
async function until(isAbove: boolean) {
  await expect(async () => {
    await run(120)
    await expect.poll(() => isSettled(isAbove), { timeout: 100_000, intervals: [250] }).toBe(true)
    await pause()
    await page.waitForTimeout(300)
    expect(await isSettled(isAbove)).toBe(true)
  }).toPass({ timeout: 240_000, intervals: [0] })
}

test('turns the gas to liquid on the roof in cool weather', async () => {
  await sendToCore(page, { type: 'change-physically', point: 'outdoor/temperature', value: 10 })
  await choose(RACK)
  await expect(diagram().getByRole('heading', { name: 'CO₂ in the circuit' })).toBeVisible()
  await expect(diagram().locator('.cycle-states li')).toHaveText([/^Chilled: /, /^Frozen: /])
  await until(false)
  expect(await numberIn(corner('discharge').nth(0))).toBeLessThan(CRITICAL)
  await expect
    .poll(() => flow('hot gas pipe'))
    .toMatchObject({ state: 'hot gas', colour: '#ff5136' })
  await expect.poll(() => flow('cooled gas pipe')).toMatchObject({ state: 'liquid' })
  await picture('cool')
})

test('passes the critical point at 32 °C outdoors, in the diagram and in the colours', async () => {
  // As a person does it, at the cooler on the roof.
  await choose(COOLER)
  await expect(value('State')).toHaveText('turns to liquid')
  await panel().getByRole('slider', { name: 'Outdoor temperature' }).fill('32')
  await choose(RACK)
  await until(true)

  // The hot side is above the line of the critical point, and the cold sides are below it.
  const line = await diagram().locator('.zones line').boundingBox()
  const corners = diagram().locator('.corners circle')
  const boxes = await Promise.all((await corners.all()).map((it) => it.boundingBox()))
  const heights = boxes.map((box) => (box ? box.y + box.height / 2 : NaN))
  const critical = line?.y ?? NaN
  for (const height of heights.slice(1, 3)) expect(height).toBeLessThan(critical)
  for (const height of [heights[0], ...heights.slice(3)]) {
    expect(height).toBeGreaterThan(critical)
  }
  expect(await numberIn(corner('discharge').nth(0))).toBeGreaterThan(CRITICAL)

  const above = { state: 'above critical', colour: '#e678b4' }
  for (const name of ['hot gas pipe', 'cooled gas pipe']) {
    await expect.poll(() => flow(name)).toMatchObject(above)
  }
  await expect(page.locator('.legend')).toContainText('Above critical')
  await picture('hot')

  await choose(COOLER)
  await expect(value('State')).toHaveText('cools as dense gas')
  await picture('cooler')
  await panel().getByRole('tab', { name: 'How it works' }).click()
  await expect(panel()).toContainText('The heat of the food leaves here')
})

test('has the values of the labels on the plant at the corners of the diagram', async () => {
  await choose(RACK)
  const pairs = [
    [corner('chilled-gas').nth(0), 'Chilled pressure'],
    [corner('chilled-gas').nth(1), 'Chilled gas'],
    [corner('discharge').nth(0), 'High pressure'],
    [corner('discharge').nth(1), 'Hot gas'],
    [corner('before-high-pressure-valve').nth(1), 'Cooled gas'],
    [corner('in-receiver').nth(0), 'Receiver pressure'],
    [corner('liquid').nth(1), 'Liquid'],
    [corner('frozen-gas').nth(0), 'Frozen pressure'],
    [corner('frozen-gas').nth(1), 'Frozen gas'],
  ] as const
  // The clock stands still. Both then get to the same value, each in its own time.
  for (const [value, name] of pairs) {
    await expect(label(name)).toHaveText(/\d/)
    await expect(async () => {
      expect(await value.textContent()).toBe(await label(name).textContent())
    }).toPass({ timeout: 10_000 })
  }
})

test('shows which compressors run, and how fast', async () => {
  const state = await stateOfCore(page)
  for (const name of ['chilled-1', 'chilled-4', 'frozen-1', 'frozen-3']) {
    const speed = Math.round(Number(state.points[`cr-1/${name}`]?.true_value))
    const said = speed > 0 ? `running at ${String(speed)} %` : 'standing still'
    await expect(page.locator('#equipment-in-3d')).toContainText(
      `${name.replace('-', ' ')} ${said}`,
    )
  }
})

test('stops all flow when the plant is stopped, and the cabinets get warm', async () => {
  const cabinet = 'MC-1 Dairy cabinet'
  const row = (name: string) =>
    panel()
      .getByRole('row')
      .filter({ has: page.getByText(name, { exact: true }) })
      .locator('td')
      .nth(1)
  /** What the panel shows of the cabinet while the clock stands still. It is what was calculated. */
  async function temperatures() {
    await choose(cabinet)
    const found = { air: NaN, goods: NaN }
    // The air is in the table with the other values of the control, and the goods are below it.
    for (const [key, shown] of [
      ['air', row('Air')],
      ['goods', value('Goods')],
    ] as const) {
      const calculated = await truth(`mc-1/${key}`)
      await expect.poll(() => numberIn(shown)).toBeCloseTo(calculated, 0)
      expect(Math.abs((await numberIn(shown)) - calculated)).toBeLessThan(0.06)
      found[key] = calculated
    }
    return found
  }
  const before = await temperatures()
  /** All that moves. While time stands still nothing does, which would say nothing of the plant. */
  async function moving(): Promise<string[]> {
    const text = (await page.locator('#flows-in-3d').textContent()) ?? ''
    if (text.startsWith('Time stands still')) return ['time stands still']
    return (await flows()).filter((it) => it.moves).map(({ name }) => name)
  }

  await choose(RACK)
  await run(1)
  await expect.poll(moving).toContain('hot gas pipe')
  await panel().getByRole('switch', { name: 'Rack running' }).uncheck()
  await run(120)
  // What the compressors moved stands still at once, and the diagram has no cycle any more.
  await expect(diagram().locator('.cycle [data-part]')).toHaveCount(0, { timeout: 60_000 })
  await expect(diagram().locator('.corners .resting')).toHaveCount(8)
  const ofPlant = /^(cr 1|gc 1|hot gas|cooled gas)/
  await expect
    .poll(async () => (await moving()).filter((name) => ofPlant.test(name)), { timeout: 60_000 })
    .toEqual([])

  // In the pipes to the cabinets the pressures even out first. Then nothing moves in the whole store
  // but what is in the small cabinets with a compressor of their own.
  await page.keyboard.press('Escape')
  await page
    .locator('.systems')
    .getByRole('button', { name: /^Refrigeration/ })
    .click()
  await expect.poll(async () => (await flows()).length).toBeGreaterThan(80)
  await expect
    .poll(async () => (await moving()).filter((name) => !name.startsWith('pc ')), {
      timeout: 100_000,
      intervals: [200],
    })
    .toEqual([])
  await pause()
  await picture('stopped')

  const after = await temperatures()
  expect(after.air).toBeGreaterThan(before.air + 0.5)
  // The food is heavy, so it takes hours.
  expect(after.goods).toBeGreaterThan(before.goods)
  expect(after.goods - before.goods).toBeLessThan((after.air - before.air) / 2)
})

test('has no errors', () => {
  expect(problems).toEqual([])
})
