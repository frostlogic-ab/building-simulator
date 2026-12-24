import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import type { ClientMessage, ServerMessage } from '../../src/shared/api'

/** `at` is in milliseconds since the first message. */
export type Line =
  | { at: number; received: ServerMessage; sent?: undefined }
  | { at: number; sent: ClientMessage; received?: undefined }

/**
 * What the core and the app said to each other in a run of `buildings/one-room`. record.ts says how
 * to record it again, and which commands are in it.
 */
export function readRecording(): Line[] {
  const text = readFileSync(join(import.meta.dirname, 'one-room.jsonl'), 'utf8')
  return text
    .trimEnd()
    .split('\n')
    .map((line) => JSON.parse(line) as Line)
}
