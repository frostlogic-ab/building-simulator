// Runs client.py, the Modbus program that has nothing to do with this project. The tests here and
// app/e2e/slice-1/ use it.

import { spawn, type ChildProcessWithoutNullStreams } from 'node:child_process'
import { join } from 'node:path'
import { createInterface } from 'node:readline'

/** What a device answers: the numbers in its registers, with their scale. */
export type Values = Record<string, number>

export interface Written {
  /** The address that the client writes from, as in the activity list. */
  from: string
  /** What the register holds afterwards. */
  reads: number
}

export class OutsideClient {
  readonly #child: ChildProcessWithoutNullStreams
  readonly #lines: AsyncIterator<string>
  #errors = ''

  private constructor(addresses: string) {
    const script = join(import.meta.dirname, 'client.py')
    this.#child = spawn('uv', ['run', '--quiet', '--locked', '--script', script, addresses])
    this.#child.stderr.setEncoding('utf8').on('data', (text: string) => {
      this.#errors += text
    })
    // Then there are no lines, and `#answer` says why.
    this.#child.on('error', (error) => {
      this.#errors += `${error.message}. Is uv installed? See CONTRIBUTING.md.`
    })
    this.#child.stdin.on('error', () => undefined)
    this.#lines = createInterface(this.#child.stdout)[Symbol.asyncIterator]()
  }

  /** `addresses` is a JSON file with the address lists of all devices. Connects to each of them. */
  static async start(addresses: string): Promise<OutsideClient> {
    const client = new OutsideClient(addresses)
    await client.#answer()
    return client
  }

  /** Reads every register of a device. */
  async read(device: string): Promise<Values> {
    const { values } = (await this.#ask({ read: device })) as { values: Values }
    return values
  }

  /** Writes one register. */
  async write(device: string, point: string, value: number): Promise<Written> {
    return (await this.#ask({ write: device, point, value })) as Written
  }

  stop(): void {
    this.#child.stdin.end()
  }

  #ask(order: object): Promise<unknown> {
    this.#child.stdin.write(`${JSON.stringify(order)}\n`)
    return this.#answer()
  }

  async #answer(): Promise<unknown> {
    const { value, done } = await this.#lines.next()
    if (done) throw new Error(`The Modbus client has ended. ${this.#errors}`)
    return JSON.parse(value)
  }
}
