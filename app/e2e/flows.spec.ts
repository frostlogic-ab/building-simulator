import { expect, test, type ElectronApplication, type Page } from '@playwright/test'
import { sendToCore } from './core-commands'
import { launchApp } from './launch'

// Drawing takes a while on a computer without a graphics card.
test.describe.configure({ mode: 'serial', timeout: 180_000 })

let app: ElectronApplication
let page: Page
const problems: string[] = []

test.beforeAll(async () => {
  test.setTimeout(120_000)
  app = await launchApp()
  page = await app.firstWindow()
  page.on('pageerror', (error) => problems.push(error.message))
  await expect(page.locator('#stage')).toHaveAttribute('data-renderer', /./, { timeout: 100_000 })
  // The BMS would stop the unit for the night. Without it, only the tests decide.
  await page.evaluate(`(async () => {
    await window.buildingSimulator.startBms()
    await window.buildingSimulator.stopBms()
  })()`)
  await sendToCore(page, { type: 'write', point: 'ahu-1/auto', value: true })
})

test.afterAll(async () => {
  await app.close()
})

/** What the 3D view says about its streams: how warm, whether they move, and their colour. */
const streams = () => page.locator('#flows-in-3d')
const legend = () => page.locator('.legend')
const choose = (system: string) =>
  page.locator('.systems').getByRole('button', { name: system }).click()

/** What the browser has made of a property. */
const styleOf = (selector: string, property: string): Promise<string> =>
  page.evaluate(
    `getComputedStyle(document.querySelector('${selector}')).getPropertyValue('${property}')`,
  )

interface Shown {
  celsius: number
  isMoving: boolean
  colour: string
}

async function shown(stream: string): Promise<Shown> {
  const text = await streams().innerText()
  const [, celsius, moves, colour] =
    new RegExp(
      `${stream}: \\w+ at (\\S+) °C, (moving|standing still)(?: at \\S+ m/s)?, (#\\w+)\\.`,
    ).exec(text) ?? []
  if (!celsius || !colour) throw new Error(`"${stream}" is not in "${text}"`)
  return { celsius: Number(celsius.replace('−', '-')), isMoving: moves === 'moving', colour }
}

const part = (colour: string, from: number) => Number.parseInt(colour.slice(from, from + 2), 16)
/** Above zero for a warm colour, and below for a cold one. */
const warmth = (colour: string) => part(colour, 1) - part(colour, 5)

/**
 * How many pixels of the 3D view, between the bars and panels, have about this colour. It is read
 * from the screen, so it is what the user sees.
 */
async function pixelsOf(colour: string): Promise<number> {
  const clip = await page.evaluate<{
    x: number
    y: number
    width: number
    height: number
  }>(`(() => {
    const box = (selector) => document.querySelector(selector).getBoundingClientRect()
    const [x, y] = [box('nav').right, box('header').bottom]
    return { x, y, width: box('#right').left - x, height: box('footer').top - y }
  })()`)
  const image = (await page.screenshot({ clip })).toString('base64')
  const wanted = [part(colour, 5), part(colour, 3), part(colour, 1)]
  return app.evaluate(
    ({ nativeImage }, [data, bgr]) => {
      const pixels = nativeImage.createFromBuffer(Buffer.from(data, 'base64')).toBitmap()
      let count = 0
      for (let i = 0; i < pixels.length; i += 4) {
        if (bgr.every((value, k) => Math.abs((pixels[i + k] ?? 0) - value) < 26)) count++
      }
      return count
    },
    [image, wanted] as const,
  )
}

test('switches between the views, each with its own legend and streams', async () => {
  await sendToCore(page, { type: 'set-mode', mode: { type: 'fast', speed: 60 } })
  await expect(streams()).toContainText('supply air duct: air at 24 °C, moving', {
    timeout: 90_000,
  })
  await expect(streams()).toContainText('heating return pipe: water')
  await expect(legend()).toBeEmpty()

  const scale = legend().locator('.scale')
  const colours = new Set<string>()
  for (const [system, from, to, medium] of [
    ['Ventilation', '−10', '26 °C', 'air'],
    ['Heating', '20', '95 °C', 'water'],
    ['Room temperatures', '0', '26 °C', undefined],
  ] as const) {
    await choose(system)
    await expect(legend()).toHaveText(`${from} to ${to}`)
    await expect(scale).toHaveCSS('background-image', /^linear-gradient\(90deg, rgb/)
    colours.add(await styleOf('.legend .scale', 'background-image'))
    // One system is always seen through the walls.
    await expect(page.getByRole('switch', { name: 'Front wall' })).toBeDisabled()
    for (const other of ['air', 'water']) {
      const text = expect(streams())
      if (other === medium) await text.toContainText(`: ${other} at`)
      else await text.not.toContainText(`: ${other} at`)
    }
  }
  // Each has colours of its own.
  expect(colours.size).toBe(3)

  await choose('Building only')
  await expect(legend()).toBeEmpty()
  await expect(streams()).toBeEmpty()
  await choose('Everything')
  await expect(page.getByRole('switch', { name: 'Front wall' })).toBeEnabled()
})

test('says that nothing moves while time stands still', async () => {
  await expect(streams()).toContainText('supply air duct: air at 24 °C, moving')
  await sendToCore(page, { type: 'set-mode', mode: { type: 'paused' } })
  await expect(streams()).toContainText('Time stands still.')
  await expect(streams()).toContainText('supply air duct: air at 24 °C, standing still')
  await expect(streams()).not.toContainText(', moving')

  // A change of the building moves nothing either, and takes nothing away.
  await choose('Ventilation')
  const { colour } = await shown('supply air duct')
  await expect.poll(() => pixelsOf(colour), { timeout: 30_000 }).toBeGreaterThan(60)
  const orange = await pixelsOf(colour)
  await sendToCore(page, { type: 'resize', equipment: 'ahu-1', sizes: { 'coil-power': 5 } })
  await page.waitForTimeout(1000)
  expect(await pixelsOf(colour)).toBeGreaterThan(orange / 2)
  await sendToCore(page, { type: 'undo' })
  await choose('Everything')

  await sendToCore(page, { type: 'set-mode', mode: { type: 'fast', speed: 60 } })
  await expect(streams()).not.toContainText('Time stands still.')
  await expect(streams()).toContainText('supply air duct: air at 24 °C, moving')
})

test('fills the room with the colour of its temperature, and shows the value on it', async () => {
  await choose('Room temperatures')
  const label = page.locator('#room-labels button')
  await expect(label).toHaveText(/^Open office \d+\.\d °C$/)
  const colour = (await styleOf('#room-labels i', 'background-color')).match(/\d+/g)?.map(Number)
  const [red = 0, , blue = 0] = colour ?? []
  // It is 21 °C or a little more.
  expect(red - blue).toBeGreaterThan(80)
  const yellow = () => pixelsOf('#ab8f58')
  await expect.poll(yellow, { timeout: 30_000 }).toBeGreaterThan(5000)
  await choose('Everything')
  await expect.poll(yellow, { timeout: 30_000 }).toBeLessThan(2500)
})

test('changes the colour of the water, and later of the air, when the heating closes', async () => {
  await choose('Ventilation')
  const air = await shown('supply air duct')
  expect(warmth(air.colour)).toBeGreaterThan(120)
  await expect.poll(() => pixelsOf(air.colour), { timeout: 30_000 }).toBeGreaterThan(60)
  const orange = await pixelsOf(air.colour)

  // Close to the unit, with the air and the water that pass it
  await page.locator('.look-at').getByRole('button', { name: 'Air handling unit' }).click()
  await expect(streams()).toContainText(': water at')
  const [coil, back] = [await shown('ahu 1 coil'), await shown('heating return pipe')]
  expect(air.isMoving && coil.isMoving && back.isMoving).toBe(true)
  expect(warmth(coil.colour)).toBeGreaterThan(120)

  // The core gets the command, and nobody tells the 3D view about it.
  await sendToCore(page, { type: 'set-hand', point: 'ahu-1/heating-valve', value: 0 })
  await expect
    .poll(async () => (await shown('ahu 1 coil')).isMoving, { timeout: 60_000 })
    .toBe(false)
  // The coil takes the temperature of the air that passes it.
  await expect
    .poll(async () => warmth((await shown('ahu 1 coil')).colour), { timeout: 60_000 })
    .toBeLessThan(-40)
  const cold = await shown('ahu 1 coil')
  await expect.poll(() => pixelsOf(cold.colour), { timeout: 30_000 }).toBeGreaterThan(100)
  // In the pipes stands what was in them last: cooler water in the return, and hot in the supply.
  expect((await shown('heating return pipe')).celsius).toBeLessThan(back.celsius)
  expect((await shown('heating supply pipe 2')).celsius).toBeGreaterThan(40)

  await expect
    .poll(async () => warmth((await shown('supply air duct')).colour), { timeout: 60_000 })
    .toBeLessThan(0)
  expect((await shown('supply air duct')).isMoving).toBe(true)
  await choose('Ventilation')
  await expect.poll(() => pixelsOf(air.colour), { timeout: 30_000 }).toBeLessThan(orange / 3)
})

test('shows only the streams of what is selected', async () => {
  await page.locator('.look-at').getByRole('button', { name: 'Heating water' }).click()
  await expect(streams()).toContainText('heating return pipe')
  await expect(streams()).not.toContainText('duct')
  await choose('Ventilation')
  await expect(streams()).toContainText('duct')
  await expect(streams()).not.toContainText('pipe')
})

test('lets nothing move when the unit stops', async () => {
  await sendToCore(page, { type: 'write', point: 'ahu-1/auto', value: false })
  for (const duct of ['outdoor air duct', 'supply air duct', 'extract air duct']) {
    await expect.poll(async () => (await shown(duct)).isMoving, { timeout: 60_000 }).toBe(false)
  }
})

test('has no errors', () => {
  expect(problems).toEqual([])
})
