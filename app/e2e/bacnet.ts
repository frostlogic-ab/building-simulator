import { createSocket } from 'node:dgram'
import { once } from 'node:events'

/** The setpoint of a room unit: the first analog value. */
const SETPOINT = (2 << 22) | 1

/** Another program that speaks BACnet/IP, with just enough of it to write a setpoint. */
export interface BacnetClient {
  /** As the core names it. */
  readonly address: string
  /** Writes with a priority from 1 to 16. `null` releases that priority. */
  write(device: number, priority: number, value: number | null): Promise<void>
  close(): void
}

/** `port` is that of the router in front of the devices. */
export async function bacnetClient(port: number): Promise<BacnetClient> {
  const socket = createSocket('udp4')
  socket.bind(0, '127.0.0.1')
  await once(socket, 'listening')
  let request = 0
  return {
    address: `127.0.0.1:${String(socket.address().port)}`,
    write: async (device, priority, value) => {
      request += 1
      const real = Buffer.from([0x44, 0, 0, 0, 0])
      real.writeFloatBE(value ?? 0, 1)
      const object = Buffer.alloc(4)
      object.writeUInt32BE(SETPOINT)
      const message = Buffer.concat([
        // To one device on network 2, behind the router. It expects an answer.
        Buffer.from([0x01, 0x24, 0, 2, 3, device >> 16, (device >> 8) & 0xff, device & 0xff, 0xff]),
        // WriteProperty of the present value.
        Buffer.from([0x00, 0x05, request, 0x0f, 0x0c, ...object, 0x19, 85]),
        Buffer.from([0x3e, ...(value === null ? [0x00] : real), 0x3f, 0x49, priority]),
      ])
      const length = message.length + 4
      const answered = once(socket, 'message', { signal: AbortSignal.timeout(10_000) })
      socket.send(
        Buffer.from([0x81, 0x0a, length >> 8, length & 0xff, ...message]),
        port,
        '127.0.0.1',
      )
      const [answer] = (await answered) as [Buffer]
      const end = answer.subarray(-3).toString('hex')
      const done = Buffer.from([0x20, request, 0x0f]).toString('hex')
      if (end !== done) throw new Error(`The device refused it: ${answer.toString('hex')}`)
    },
    close: () => {
      socket.close()
    },
  }
}
