import { join } from 'node:path'
import { expect, test, type ElectronApplication, type Page } from '@playwright/test'
import { launchApp } from './launch'

// One building for all, with 40 room units behind a gateway.
test.describe.configure({ mode: 'serial', timeout: 90_000 })

let app: ElectronApplication
let page: Page

test.beforeAll(async () => {
  const building = join(import.meta.dirname, '../../buildings/modbus-gateway')
  app = await launchApp({ BSIM_BUILDING: building })
  page = await app.firstWindow()
  await expect(page.getByRole('button', { name: 'Pause' })).toBeEnabled({ timeout: 60_000 })
})

test.afterAll(async () => {
  await app.close()
})

const panel = () => page.getByRole('complementary', { name: 'Details' })
const bms = () => page.getByRole('region', { name: 'Building management system' })

async function openNetwork(equipment: string): Promise<void> {
  await page.locator('.look-at').getByRole('button', { name: equipment, exact: true }).click()
  await panel().getByRole('tab', { name: 'Network' }).click()
}

test('a gateway shows its port and the devices behind it', async () => {
  await openNetwork('Modbus gateway')
  await expect(panel().locator('.contact')).toHaveText('Answers')
  await expect(panel().locator('.address code').first()).toHaveText(/^127\.0\.0\.1:\d+$/)
  await expect(panel().locator('.registers tbody tr')).toHaveCount(40)
  await expect(panel().getByRole('row', { name: /^40 .*Answers$/ })).toBeVisible()
})

test('a device behind it shows the same port, and its unit number', async () => {
  const port = await panel().locator('.address code').first().textContent()
  await openNetwork('Room unit 3')
  await expect(panel().locator('.address code').first()).toHaveText(`Unit 3 at ${port ?? ''}`)
  await expect(panel().getByRole('row', { name: /^30001 .*°C$/ })).toBeVisible()
})

test('the BMS of the app reaches each of them, also at another port', async () => {
  await page.getByRole('button', { name: 'BMS', exact: true }).click()
  await bms().getByRole('tab', { name: 'Devices' }).click()
  const unit = (number: number) =>
    bms().getByRole('row', {
      name: new RegExp(`Modbus TCP 127\\.0\\.0\\.1:\\d+ unit ${String(number)} .*Online`),
    })
  await expect(unit(1)).toBeVisible({ timeout: 20_000 })
  await expect(unit(40)).toBeVisible({ timeout: 20_000 })
})
