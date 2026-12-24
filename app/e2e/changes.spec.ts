import { once } from 'node:events'
import { connect } from 'node:net'
import { expect, test, type ElectronApplication, type Locator, type Page } from '@playwright/test'
import { readFromCore, sendToCore } from './core-commands'
import { launchApp } from './launch'

// Drawing takes a while on a computer without a graphics card.
test.describe.configure({ mode: 'serial', timeout: 120_000 })

let app: ElectronApplication
let page: Page
const problems: string[] = []

// Below the ports that the system gives to those who ask for any. The air handling unit has the
// first one, and the room unit the next.
const port = 20_000 + Math.floor(Math.random() * 10_000)

test.beforeAll(async () => {
  test.setTimeout(120_000)
  app = await launchApp({ BSIM_MODBUS_PORT: String(port) })
  page = await app.firstWindow()
  page.on('pageerror', (error) => problems.push(error.message))
  await expect(page.locator('#stage')).toHaveAttribute('data-renderer', /./, { timeout: 100_000 })
})

test.afterAll(async () => {
  await app.close()
})

const panel = () => page.getByRole('complementary', { name: 'Details' })
const message = () => page.locator('.message')
const undo = () => page.getByRole('button', { name: 'Undo' })
const toggle = (name: string) => panel().getByRole('switch', { name, exact: true })
const slider = (name: string) => panel().getByRole('slider', { name, exact: true })
const mode = (name: 'Auto' | 'Hand') =>
  panel().getByRole('group', { name: 'Fan control' }).getByRole('button', { name })

async function open(name: string): Promise<void> {
  const button = page.locator('.look-at').getByRole('button', { name, exact: true })
  await button.click()
  await expect(button).toHaveAttribute('aria-pressed', 'true')
}

/**
 * The whole activity list, the newest first: who, what, and the old and new value. A control shows a
 * change before the core has listed it, so poll this to see one.
 */
async function activity(): Promise<string[]> {
  await open('Whole building')
  const more = panel().getByRole('button', { name: 'Show more changes' })
  if (await more.isVisible()) await more.click()
  const items = await panel().locator('.activity li').all()
  return Promise.all(
    items.map(async (item) => {
      const [time, what, change, who] = await item.locator('span, b, small').allTextContents()
      expect(time).toMatch(/^\d\d:\d\d$/)
      return [who, what, change].join(' | ')
    }),
  )
}

/** Drags the thumb of a slider to `value` with the mouse, and waits until it is there. */
async function drag(input: Locator, value: number): Promise<void> {
  await dragOnce(input, value)
  await expect(input).toHaveValue(String(value))
}

/** The same without waiting: the core can refuse the value before a test has seen it. */
async function dragOnce(input: Locator, value: number): Promise<void> {
  await input.scrollIntoViewIfNeeded()
  const box = await input.boundingBox()
  if (!box) throw new Error('The slider cannot be seen')
  const now = Number(await input.inputValue())
  const min = Number(await input.getAttribute('min'))
  const max = Number(await input.getAttribute('max'))
  const thumb = 14
  const at = (number: number) =>
    box.x + thumb / 2 + ((number - min) / (max - min)) * (box.width - thumb)
  const y = box.y + box.height / 2
  await page.mouse.move(at(now), y)
  await page.mouse.down()
  await page.mouse.move(at(value), y, { steps: 25 })
  await page.mouse.up()
}

test('lists what the BMS changes', async () => {
  // It is night, so the BMS stops the unit.
  await expect
    .poll(async () => (await activity()).join('\n'), { timeout: 30_000 })
    .toContain('BMS | AHU-1 auto | On → Off')
  // From here on, only the test decides.
  await page.evaluate(`window.buildingSimulator.stopBms()`)
  await expect(undo()).toBeDisabled()
})

test('shuts the heating, and shows it in 3D within a second at 1x', async () => {
  await expect(page.getByRole('button', { name: '1×', exact: true })).toHaveAttribute(
    'aria-pressed',
    'true',
  )
  const seen = page.locator('#equipment-in-3d')
  await expect(seen).toContainText('Heating shut-off valve: valve open')
  // The time from the click to the frame that shows the shut valve, both taken in the page.
  await page.evaluate(`(() => {
    const seen = document.querySelector('#equipment-in-3d')
    const times = (window.times = {})
    addEventListener('click', () => { times.click ??= performance.now() }, { capture: true })
    new MutationObserver(() => {
      if (/Heating shut-off valve: valve closed/.test(seen.textContent)) times.seen ??= performance.now()
    }).observe(seen, { childList: true, characterData: true, subtree: true })
  })()`)
  await toggle('Heating water').click()
  await expect(seen).toContainText('Heating shut-off valve: valve closed')
  const took = await page.evaluate<number>('window.times.seen - window.times.click')
  // tests/slice-1/ shows this.
  test.info().annotations.push({
    type: 'measured',
    description: `${took.toFixed(0)} ms from the click to the picture with the shut valve`,
  })
  console.log(`From the click to the 3D view: ${took.toFixed(0)} ms`)
  expect(took).toBeGreaterThan(0)
  expect(took).toBeLessThan(1000)

  await expect(toggle('Heating water')).not.toBeChecked()
  await expect(message()).toContainText('Heating is closed. The rooms cool over hours.')
  await expect(message().getByRole('button', { name: 'Watch at 600×' })).toBeVisible()
})

test('undoes that with the button', async () => {
  await undo().click()
  await expect(toggle('Heating water')).toBeChecked()
  await expect(message()).toHaveText('Undone: Heating shut-off valve, Shut → Open')
  await expect(undo()).toBeDisabled()
  await expect
    .poll(async () => (await activity()).slice(0, 2))
    .toEqual([
      'You | Heating shut-off valve | Shut → Open, undo',
      'You | Heating shut-off valve | Open → Shut',
    ])
})

test('makes one entry of a drag that resizes the fan, and undoes it with the keyboard', async () => {
  const before = await activity()
  await open('Air handling unit')
  await drag(slider('Fan size'), 140)
  await expect(message()).toContainText('A larger fan moves more air')
  const after = ['You | AHU-1 fan size | 100 % → 140 %', ...before]
  await expect.poll(activity).toEqual(after)

  await open('Air handling unit')
  await expect(slider('Fan size')).toHaveValue('140')
  await page.keyboard.press('ControlOrMeta+z')
  await expect(slider('Fan size')).toHaveValue('100')
  await expect.poll(activity).toEqual(['You | AHU-1 fan size | 140 % → 100 %, undo', ...after])
})

test('sets the fans to 30% in Hand, and undoes each step', async () => {
  await open('Air handling unit')
  await toggle('Unit running').click()
  await expect(toggle('Unit running')).toBeChecked()
  await sendToCore(page, { type: 'set-mode', mode: { type: 'fast', speed: 60 } })
  const row = panel().getByRole('row', { name: /^Supply fan/ })
  await expect(row).toContainText(/100 %.*100 %/, { timeout: 30_000 })
  const before = await activity()

  await open('Air handling unit')
  await expect(slider('Fan speed')).toBeHidden()
  await mode('Hand').click()
  await expect(mode('Hand')).toHaveAttribute('aria-pressed', 'true')
  await drag(slider('Fan speed'), 30)
  // Commanded, true and measured: the fan has slowed down.
  await expect(row.getByRole('cell')).toHaveText(['30 %', '30 %', '30 %'], { timeout: 30_000 })
  const after = [
    'You | AHU-1 fan speed | 100 % → 30 %, in Hand',
    'You | AHU-1 fan speed | 100 % → 100 %, in Hand',
    ...before,
  ]
  await expect.poll(activity).toEqual(after)

  await open('Air handling unit')
  await undo().click()
  await expect(slider('Fan speed')).toHaveValue('100')
  await undo().click()
  await expect(mode('Auto')).toHaveAttribute('aria-pressed', 'true')
  await expect(slider('Fan speed')).toBeHidden()
  await expect
    .poll(activity)
    .toEqual([
      'You | AHU-1 fan speed | 100 % → 100 %, back in Auto, undo',
      'You | AHU-1 fan speed | 30 % → 100 %, in Hand, undo',
      ...after,
    ])
  await sendToCore(page, { type: 'set-mode', mode: { type: 'live' } })
})

test('waits with the keys of a slider until the user pauses', async () => {
  const before = await activity()
  await open('Air handling unit')
  await slider('Heating coil size').focus()
  for (let i = 0; i < 6; i++) await page.keyboard.press('ArrowRight')
  await expect(slider('Heating coil size')).toHaveValue('130')
  await expect(message()).toContainText('A larger coil gives more heat')
  await expect.poll(activity).toEqual(['You | AHU-1 heating coil size | 100 % → 130 %', ...before])
})

/** Writes one holding register over Modbus TCP, and gives the address that it was sent from. */
async function writeRegister(address: number, value: number): Promise<string> {
  const socket = connect(port, '127.0.0.1')
  await once(socket, 'connect')
  const from = `${socket.localAddress ?? ''}:${String(socket.localPort)}`
  const request = Buffer.alloc(12)
  // Transaction 1, protocol 0, 6 more bytes. Then unit 1 and function 6, write a single register.
  for (const [i, word] of [1, 0, 6, 0x0106, address, value].entries()) {
    request.writeUInt16BE(word, i * 2)
  }
  socket.write(request)
  const [answer] = (await once(socket, 'data')) as [Buffer]
  // It repeats what was written.
  expect(answer).toEqual(request)
  socket.destroy()
  return from
}

test('moves the slider when another program writes over Modbus, and lists its address', async () => {
  await open('Air handling unit')
  const setpoint = slider('Supply air setpoint')
  await expect(setpoint).toHaveValue('24')
  // The address list of the unit: address 1, in tenths of a degree.
  const from = await writeRegister(1, 195)
  await expect(setpoint).toHaveValue('19.5')
  await expect(setpoint).toHaveAttribute('aria-valuetext', '19.5 °C')
  await expect
    .poll(async () => (await activity())[0])
    .toBe(`${from} | AHU-1 supply air setpoint | 24.0 °C → 19.5 °C`)
})

test('changes the number of people in the core, and undoes it', async () => {
  const peopleInCore = async () => (await readFromCore(page, 'room-1/people'))?.true_value
  const co2InCore = async () => Number((await readFromCore(page, 'room-unit-1/co2'))?.true_value)
  expect(await peopleInCore()).toBe(0)
  const before = await co2InCore()

  await open('Open office')
  await drag(slider('People'), 7)
  await expect(message()).toContainText('More people give more heat and more CO₂')
  await expect(slider('People')).toHaveAttribute('aria-valuetext', '7 people')
  expect(await peopleInCore()).toBe(7)
  await sendToCore(page, { type: 'set-mode', mode: { type: 'fast', speed: 60 } })
  await expect.poll(co2InCore, { timeout: 30_000 }).toBeGreaterThan(before + 10)
  await sendToCore(page, { type: 'set-mode', mode: { type: 'live' } })
  await expect
    .poll(async () => (await activity())[0])
    .toBe('You | Open office people | 0 people → 7 people')

  await open('Open office')
  await undo().click()
  await expect(slider('People')).toHaveValue('0')
  expect(await peopleInCore()).toBe(0)
})

test('changes the setpoints, the wheel and the weather', async () => {
  await open('Air handling unit')
  await toggle('Heat recovery wheel').click()
  await expect(message()).toContainText('The wheel stops')
  await expect(toggle('Heat recovery wheel')).not.toBeChecked()
  await toggle('Heating shut-off valve').click()
  await expect(toggle('Heating shut-off valve')).not.toBeChecked()

  await open('Open office')
  await drag(slider('Setpoint'), 19)
  await open('Whole building')
  await expect(toggle('Heating water')).not.toBeChecked()
  await drag(slider('Outdoor temperature'), -20)
  await expect
    .poll(async () => (await activity()).slice(0, 4))
    .toEqual([
      'You | Outdoor temperature | −10.0 °C → −20.0 °C',
      'You | Room unit 1 setpoint | 21.0 °C → 19.0 °C',
      'You | Heating shut-off valve | Open → Shut',
      expect.stringMatching(/^You \| AHU-1 wheel \| \d+ % → 0 %, in Hand$/),
    ])
})

test('restarts the unit after frost protection has stopped it', async () => {
  // Without heating and without the wheel, the outdoor air cools the coil.
  const acknowledge = panel().getByRole('button', { name: /^Acknowledge frost protection/ })
  await open('Air handling unit')
  await expect(acknowledge).toBeHidden()
  await sendToCore(page, { type: 'set-mode', mode: { type: 'fast', speed: 60 } })
  await expect(acknowledge).toBeVisible({ timeout: 60_000 })
  await expect(panel().locator('.status')).toHaveText('Frost protection')

  await toggle('Heating shut-off valve').click()
  await acknowledge.click()
  await expect(message()).toContainText('Acknowledged.')
  await expect(acknowledge).toBeHidden({ timeout: 60_000 })
  await expect(panel().locator('.status')).toHaveText(/^Running/, { timeout: 60_000 })
  const list = (await activity()).join('\n')
  expect(list).toContain('You | AHU-1 alarm acknowledge | Off → On')
  expect(list).toMatch(/The device itself \| AHU-1 supply fan \| .* by its protection/)
})

test('goes back with the reason when the building does not take a change', async () => {
  await sendToCore(page, { type: 'set-mode', mode: { type: 'live' } })
  await open('Air handling unit')
  // A page cannot ask for anything wrong, so the core has to be told to refuse.
  await page.evaluate(`(() => {
    const send = WebSocket.prototype.send
    WebSocket.prototype.send = function (text) {
      WebSocket.prototype.send = send
      const message = JSON.parse(text)
      message.command.value = 99
      send.call(this, JSON.stringify(message))
    }
  })()`)
  const setpoint = slider('Supply air setpoint')
  await dragOnce(setpoint, 22)
  await expect(message()).toHaveText('Nothing was changed: 99 °C is outside the range 10 to 40 °C.')
  await expect(setpoint).toHaveValue('19.5')
})

test('has no errors', () => {
  expect(problems).toEqual([])
})
