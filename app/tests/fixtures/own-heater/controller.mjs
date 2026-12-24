// The program of the heater in `heated-room`, for the end-to-end tests. It holds the temperature
// after `--setpoint`. docs/equipment-link.md says how it talks to the simulator.
//
// The tests find the number of its process in `data/process`, and make it fail with a file
// `data/fail`.

import console from 'node:console'
import { existsSync, mkdirSync, writeFileSync } from 'node:fs'
import { connect } from 'node:net'
import process from 'node:process'
import { createInterface } from 'node:readline'

const setpoint = Number(process.argv[3])
mkdirSync('data', { recursive: true })
writeFileSync('data/process', String(process.pid))

const socket = connect(Number(process.env.BSIM_LINK_PORT), '127.0.0.1')
socket.setNoDelay(true)
// The simulator is gone, so there is nothing left to do.
socket.on('error', () => process.exit())

for await (const line of createInterface(socket)) {
  const message = JSON.parse(line)
  if (message.type === 'error') continue
  let answer = { type: 'done' }
  if (message.type === 'hello') {
    console.log(`Holding ${String(setpoint)} °C`)
    answer = { type: 'ready', version: 1 }
  } else if (message.type === 'step') {
    if (existsSync('data/fail')) throw new Error('The test makes this program fail')
    const heater = (setpoint - message.sensors['room-temperature']) * 50
    answer = { type: 'commands', actuators: { heater: Math.min(Math.max(heater, 0), 100) } }
  }
  socket.write(`${JSON.stringify(answer)}\n`)
  if (message.type === 'stop') break
}
socket.end()
