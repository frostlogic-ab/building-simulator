import type { Page } from '@playwright/test'

/**
 * Sets the clock of the building to `time`, as another program that is connected to the core can,
 * and stops it there. It can only go forward. `time` is, for example, `2026-01-12T12:00`.
 */
export async function goToTime(page: Page, time: string): Promise<void> {
  await page.evaluate(`(async () => {
    const { port, key } = await window.buildingSimulator.startCore()
    const socket = new WebSocket('ws://127.0.0.1:' + port, ['building-simulator', key])
    const send = (id, mode) =>
      socket.send(JSON.stringify({ id, command: { type: 'set-mode', mode } }))
    await new Promise((resolve, reject) => {
      socket.addEventListener('close', () => reject(new Error('The core has gone')))
      socket.addEventListener('open', () => send(1, { type: 'batch' }))
      socket.addEventListener('message', ({ data }) => {
        const message = JSON.parse(data)
        if (message.type === 'refused') reject(new Error(message.reason))
        if (message.type === 'accepted' && message.id === 2) resolve()
        if (message.type === 'state' && message.time >= ${JSON.stringify(time)}) {
          send(2, { type: 'paused' })
        }
      })
    })
    socket.close()
  })()`)
}
