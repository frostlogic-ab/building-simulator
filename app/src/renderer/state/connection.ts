import type { CoreAddress } from '../../preload/api'
import { SUBPROTOCOL, type ServerMessage } from '../../shared/api'
import type { Store } from './store'

/** Connects `store` to the core that `start` starts, until that core ends. */
export async function connect(
  store: Store,
  start: () => Promise<CoreAddress | null>,
): Promise<void> {
  store.setStatus('starting')
  const address = await start()
  if (!address) {
    store.setStatus('failed')
    return
  }
  const url = `ws://127.0.0.1:${String(address.port)}`
  const socket = new WebSocket(url, [SUBPROTOCOL, address.key])
  socket.addEventListener('open', () => {
    store.commands.connected((message) => {
      socket.send(JSON.stringify(message))
    })
  })
  socket.addEventListener('message', ({ data }) => {
    store.receive(JSON.parse(data as string) as ServerMessage, performance.now())
  })
  // Also comes when the connection could not be made.
  socket.addEventListener('close', () => {
    store.commands.disconnected()
    store.setStatus('stopped')
  })
}
