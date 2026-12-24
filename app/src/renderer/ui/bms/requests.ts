import type { Project, Request, Table } from '../../../shared/bms-api'
import { formatClock, formatValue, nameOf } from './words'

/** One request of the BMS, and what came of it. */
export interface RequestInWords {
  readonly time: string
  readonly device: string
  /** For example "FC04 read 30001 to 30015". */
  readonly request: string
  /** For example "→ 21.3 °C", or "no answer" with the reason. */
  readonly answer: string
  readonly hasFailed: boolean
}

/** The number that people and most programs use for the first register of a table. */
const FIRST: Record<Table, number> = { input: 30001, holding: 40001 }

/** What the protocol calls each way to read. A write is always 06. */
const READ: Record<Table, string> = { input: 'FC04', holding: 'FC03' }

/** How many values of one answer are written out. */
const SHOWN_VALUES = 3

export function requestInWords(request: Request, project: Project): RequestInWords {
  const { action, table, address, count, registers = [], answered, problem } = request
  const first = FIRST[table] + address
  const values = registers.map((register, index) =>
    valueIn(register, project, request.device, table, address + index),
  )
  const range = count > 1 ? `${String(first)} to ${String(first + count - 1)}` : String(first)
  const asked =
    action === 'read' ? `${READ[table]} read ${range}` : `FC06 write ${range} = ${values.join()}`
  const outcome = action === 'read' ? listed(values) : 'accepted'
  return {
    time: formatClock(request.time_ms, project.time_zone),
    device: nameOf(request.device),
    request: asked,
    answer: problem === undefined ? `→ ${outcome}` : failure(answered, problem),
    hasFailed: problem !== undefined,
  }
}

function failure(answered: boolean, problem: string): string {
  if (answered) return `refused: ${problem}`
  return problem.startsWith('no answer') ? problem : `no answer: ${problem}`
}

function listed(values: readonly string[]): string {
  const more = values.length - SHOWN_VALUES
  const shown = values.slice(0, SHOWN_VALUES).join(', ')
  return more > 0 ? `${shown} and ${String(more)} more` : shown
}

/** What a register says of its point, or the number in it when no point is there. */
function valueIn(
  register: number,
  { devices }: Project,
  device: string,
  table: Table,
  address: number,
): string {
  const points = devices.find(({ id }) => id === device)?.points ?? []
  const point = points.find((it) => it.table === table && it.address === address)
  if (!point) return String(register)
  if (!point.range) return formatValue(register !== 0)
  // A register has 16 bits with a sign.
  const signed = register > 0x7fff ? register - 0x10000 : register
  return formatValue(signed * point.range.step, point.range)
}
