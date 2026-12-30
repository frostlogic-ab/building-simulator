import type { Page } from '@playwright/test'
import type { Command, PointId, PointValues, State } from '../src/shared/api'

/**
 * Sends commands to the core of the app in `page`, one after the other, as another program that is
 * connected to the core can. It fails when the core refuses one.
 */
export async function sendToCore(page: Page, ...commands: Command[]): Promise<void> {
  await page.evaluate(`(async () => {
    const commands = ${JSON.stringify(commands)}
    const { port, key } = await window.buildingSimulator.startCore()
    const socket = new WebSocket('ws://127.0.0.1:' + port, ['building-simulator', key])
    await new Promise((resolve, reject) => {
      const send = (id) => {
        if (id === commands.length) resolve()
        else socket.send(JSON.stringify({ id, command: commands[id] }))
      }
      socket.addEventListener('close', () => reject(new Error('The core has gone')))
      socket.addEventListener('open', () => send(0))
      socket.addEventListener('message', ({ data }) => {
        const message = JSON.parse(data)
        if (message.type === 'refused') reject(new Error(message.reason))
        if (message.type === 'accepted') send(message.id + 1)
      })
    })
    socket.close()
  })()`)
}

/** Everything that the core of the app in `page` knows of the building now, asked for past the app itself. */
export function stateOfCore(page: Page): Promise<State> {
  return page.evaluate<State>(`(async () => {
    const { port, key } = await window.buildingSimulator.startCore()
    const socket = new WebSocket('ws://127.0.0.1:' + port, ['building-simulator', key])
    // The first state that the core sends has every point.
    const state = await new Promise((resolve, reject) => {
      socket.addEventListener('close', () => reject(new Error('The core has gone')))
      socket.addEventListener('message', ({ data }) => {
        const message = JSON.parse(data)
        if (message.type === 'state') resolve(message)
      })
    })
    socket.close()
    return state
  })()`)
}

/** The values of a point in the core of the app in `page`, asked for past the app itself. */
export async function readFromCore(page: Page, point: PointId): Promise<PointValues | undefined> {
  return (await stateOfCore(page)).points[point]
}
