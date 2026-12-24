import { join } from 'node:path'
import { expect, test } from '@playwright/test'
import { createServer } from 'vite'
import { launchApp } from './launch'

// Drawing takes a while on a computer without a graphics card.
test.describe.configure({ timeout: 120_000 })

test('shows the unit and each of its parts alone', async () => {
  const server = await createServer({
    configFile: join(import.meta.dirname, '../parts-page/vite.config.ts'),
    logLevel: 'error',
    server: { port: 0 },
  })
  await server.listen()
  const address = server.resolvedUrls?.local[0] ?? ''
  const renderer = process.env['BSIM_FORCE_WEBGL'] === '1' ? '?renderer=webgl' : ''
  const app = await launchApp({ ELECTRON_RENDERER_URL: `${address}${renderer}` })
  try {
    const page = await app.firstWindow()
    const problems: string[] = []
    page.on('pageerror', (error) => problems.push(error.message))
    await expect(page.locator('#stage')).toHaveAttribute('data-renderer', /./, { timeout: 60_000 })
    await expect(page.locator('#seen')).toContainText('supply fan turning')

    const part = page.getByRole('combobox', { name: 'Part' })
    const seen: Record<string, string> = {}
    for (const name of await part.locator('option').allInnerTexts()) {
      await part.selectOption(name)
      await expect(part.locator('option:checked')).toHaveText(name)
      // One frame later, the page says what can be seen of the part.
      await page.evaluate(
        'new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)))',
      )
      seen[name] = await page.locator('#seen').innerText()
    }
    expect(seen).toMatchObject({
      casing: '',
      damper: 'open',
      filter: '',
      wheel: 'turning',
      fan: 'turning',
      coil: '',
      valve: 'open',
      gauge: 'above zero',
      pump: 'turning',
      'controller box': 'lamp green: running',
    })
    expect(problems).toEqual([])
  } finally {
    await app.close()
    await server.close()
  }
})
