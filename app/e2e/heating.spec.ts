import { join } from 'node:path'
import { expect, test, type ElectronApplication, type Page } from '@playwright/test'
import { sendToCore } from './core-commands'
import { launchApp } from './launch'

// Drawing takes a while on a computer without a graphics card.
test.describe.configure({ mode: 'serial', timeout: 180_000 })

const OFFICE = join(import.meta.dirname, '../../templates/office')

let app: ElectronApplication
let page: Page
const problems: string[] = []

test.beforeAll(async () => {
  test.setTimeout(120_000)
  app = await launchApp({ BSIM_BUILDING: OFFICE })
  page = await app.firstWindow()
  page.on('pageerror', (error) => problems.push(error.message))
  await expect(page.locator('#stage')).toHaveAttribute('data-renderer', /./, { timeout: 100_000 })
  // It is cold, and the open office shall be warmer, so that the radiators need heat all the time.
  await sendToCore(
    page,
    { type: 'change-physically', point: 'outdoor/temperature', value: -15 },
    { type: 'write', point: 'room-unit-1/setpoint', value: 24 },
    { type: 'set-mode', mode: { type: 'fast', speed: 60 } },
  )
})

test.afterAll(async () => {
  await app.close()
})

/** What the 3D view says about its streams: how warm, whether they move, and their colour. */
const streams = () => page.locator('#flows-in-3d')
const equipment = () => page.locator('#equipment-in-3d')

const moving = (name: string) => new RegExp(`${name}: water at \\S+ °C, moving`)
const still = (name: string) => new RegExp(`${name}: water at \\S+ °C, standing still`)

async function celsius(name: string): Promise<number> {
  const text = await streams().innerText()
  const [, value] = new RegExp(`${name}: water at (\\S+) °C`).exec(text) ?? []
  if (!value) throw new Error(`"${name}" is not in "${text}"`)
  return Number(value.replace('−', '-'))
}

/** What the water passes on the district side, from the ground and back to it. */
const DISTRICT = [
  'district heating 1 network',
  'district supply pipe',
  'substation 1 district valve',
  'substation 1 heat exchanger primary',
  'substation 1 control valve',
  'substation 1 heat meter',
  'district return pipe',
]

test('lights up the heating from the ground to the radiators', async () => {
  await page.locator('.systems').getByRole('button', { name: 'Heating' }).click()
  for (const name of DISTRICT) {
    await expect(streams()).toContainText(moving(name), { timeout: 60_000 })
  }
  for (const name of ['pump', 'heat exchanger secondary']) {
    await expect(streams()).toContainText(moving(`substation 1 ${name}`))
  }
  await expect(streams()).toContainText(moving('floor 2 supply riser'), { timeout: 60_000 })
  await expect(streams()).toContainText(moving('radiator 1 radiator'), { timeout: 60_000 })
  await expect(equipment()).toContainText(/substation: [^.]*pump turning/)

  // Hot from the network, and colder on its way back
  await expect.poll(() => celsius('district supply pipe'), { timeout: 60_000 }).toBeGreaterThan(75)
  expect(await celsius('district return pipe')).toBeLessThan(await celsius('district supply pipe'))
  // Once the water in it is warm, a radiator warms the air above it.
  await expect(streams()).toContainText('Warm air rises from radiator 1 radiator.', {
    timeout: 90_000,
  })
})

test('stops the flow on the district side when the valve there shuts', async () => {
  const valve = page.locator('#right').getByRole('switch', { name: 'District heating' })
  await expect(valve).toBeChecked()
  await valve.click()
  await expect(valve).not.toBeChecked()
  for (const name of DISTRICT) {
    await expect(streams()).toContainText(still(name), { timeout: 30_000 })
  }
  await expect(equipment()).toContainText(/substation: [^.]*district valve closed/)
  // The pump goes on, so that the water of the building still moves, and cools down.
  await expect(streams()).toContainText(moving('substation 1 pump'))
  await expect(equipment()).toContainText(/substation: [^.]*pump turning/)

  await valve.click()
  await expect(valve).toBeChecked()
  for (const name of DISTRICT) {
    await expect(streams()).toContainText(moving(name), { timeout: 60_000 })
  }
})

test('shows the substation and a radiator from close by, with how they work', async () => {
  for (const [name, value, text] of [
    [
      'District heating substation',
      'District supply',
      /Heat exchanger.*Primary water in\d+\.\d °C/,
    ],
    ['Radiator 1, open office 2', 'Heating valve', /Radiator.*Water out\d+\.\d °C/],
    ['Weather station', 'Wind speed', /The wind pushes the cups around/],
    ['Room unit, open office 2', 'Room temperature', /People breathe out CO₂/],
  ] as const) {
    await page.locator('.look-at').getByRole('button', { name, exact: true }).click()
    const panel = page.locator('#right')
    await expect(panel.getByRole('heading', { name, exact: true })).toBeVisible()
    await expect(panel).toContainText(value)
    await panel.getByRole('tab', { name: 'How it works' }).click()
    await expect(panel.getByRole('tabpanel')).toContainText(text)
  }
  expect(problems).toEqual([])
})

test('offers to replace a radiator, but not what stands in no room', async () => {
  const actions = page.locator('#right').getByRole('region', { name: 'Place' })
  const replace = actions.getByRole('button', { name: 'Replace', exact: true })
  const remove = actions.getByRole('button', { name: 'Remove from the building' })
  for (const [name, isOffered] of [
    ['Radiator 1, open office 2', true],
    ['Weather station', false],
  ] as const) {
    await page.locator('.look-at').getByRole('button', { name, exact: true }).click()
    await expect(page.locator('#right').getByRole('heading', { name, exact: true })).toBeVisible()
    await expect(remove).toBeVisible()
    await expect(replace).toBeVisible({ visible: isOffered })
  }
})
