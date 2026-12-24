import type { BmsAddress } from '../../../preload/api'
import { SUBPROTOCOL, type ServerMessage } from '../../../shared/bms-api'
import type { BmsFeed } from './feed'

/** Connects `feed` to the BMS that `start` starts, until that BMS ends. */
export async function connectBms(
  feed: BmsFeed,
  start: () => Promise<BmsAddress | 'absent' | null>,
): Promise<void> {
  const isNewest = feed.starting()
  const address = await start()
  if (!isNewest()) return
  if (!address || address === 'absent') {
    feed.ended(address ?? 'failed')
    return
  }
  const url = `ws://127.0.0.1:${String(address.port)}`
  const socket = new WebSocket(url, [SUBPROTOCOL, address.key])
  socket.addEventListener('open', () => {
    if (!isNewest()) return
    feed.connected((message) => {
      socket.send(JSON.stringify(message))
    })
  })
  socket.addEventListener('message', ({ data }) => {
    if (isNewest()) feed.receive(JSON.parse(data as string) as ServerMessage)
  })
  // Also comes when the connection could not be made.
  socket.addEventListener('close', () => {
    if (isNewest()) feed.ended('stopped')
  })
}
