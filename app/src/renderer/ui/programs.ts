import type { Launch } from '../../shared/api'
import type { Building, OwnProgram } from '../state/building'

/** What the panel says about one program of your own. */
export interface ProgramInWords {
  readonly equipment: string
  /** The name of the equipment that it runs. */
  readonly name: string
  readonly status: string
  readonly light: 'good' | 'idle' | 'bad'
  /** What it means for the building. Empty when there is nothing to say. */
  readonly note: string
  /** What was wrong with its last answer. */
  readonly problem: string
  /** Its command, or where it must connect. */
  readonly place: string
  readonly output: readonly string[]
  readonly canStart: boolean
  readonly canStop: boolean
}

const DEAD =
  'The equipment has a dead controller: its actuators go to their safe positions, and it is silent on the network. The rest of the building carries on.'

export function programsInWords(building: Building): ProgramInWords[] {
  return building.programs.map((program) => ({
    equipment: program.equipment,
    name: equipmentName(building, program.equipment),
    ...statusOf(program),
    problem: problemOf(program),
    place: program.launch
      ? commandOf(program.launch)
      : `You start it yourself, on 127.0.0.1:${String(program.port)}`,
    output: program.output,
    canStart: program.launch !== undefined && program.state !== 'needs-permission',
    canStop: program.launch !== undefined && isThere(program),
  }))
}

export function equipmentName({ model }: Building, id: string): string {
  return model.equipment.find((it) => it.id === id)?.name ?? id
}

/** Whether time stands still because of this program. */
export function holdsTime({ equipment, state }: OwnProgram, heldBy: readonly string[]): boolean {
  if (state === 'waiting-for-answer') return true
  // Only before its first start. After that, the building goes on without it.
  const isAwaited = state === 'needs-permission' || state === 'waiting-to-connect'
  return isAwaited && heldBy.includes(`the program of ${equipment}`)
}

const isThere = ({ state }: OwnProgram): boolean => state !== 'gone' && state !== 'needs-permission'

function statusOf(program: OwnProgram): Pick<ProgramInWords, 'status' | 'light' | 'note'> {
  switch (program.state) {
    case 'needs-permission':
      return { status: 'Not allowed', light: 'idle', note: '' }
    case 'waiting-to-connect':
      return { status: program.launch ? 'Starting' : 'Not connected', light: 'idle', note: '' }
    case 'waiting-for-answer':
      return {
        status: 'Waiting for it',
        light: 'idle',
        note: 'The building stands still until the program answers. It may be at a breakpoint.',
      }
    case 'in-step':
      return { status: 'In step', light: 'good', note: '' }
    case 'free-running':
      return { status: 'Runs freely', light: 'good', note: '' }
    case 'not-answering':
      return { status: 'No answer', light: 'bad', note: `${reason(program)} ${DEAD}` }
    case 'gone':
      return { status: 'Stopped', light: 'bad', note: `${reason(program)} ${DEAD}` }
  }
}

/** The core says why in the middle of a sentence. */
function reason({ ended }: OwnProgram): string {
  if (!ended) return 'The program does not run.'
  return `The program does not run: ${ended}.`
}

function problemOf({ problem }: OwnProgram): string {
  if (!problem) return ''
  const field = problem.field ? `${problem.field}: ` : ''
  return `Its answer was wrong. ${field}${problem.message}`
}

/** The command as in a terminal. The path is shown apart from it, so its name has to do. */
export function commandOf({ path, arguments: given }: Launch): string {
  const name = path.split(/[\\/]/).at(-1) ?? path
  return [name, ...given].map(quoted).join(' ')
}

/** Puts quotes around what has a space, and shows what could not be seen otherwise. */
export function quoted(text: string): string {
  const visible = visibly(text)
  return /^[^\s"']+$/.test(visible) ? visible : JSON.stringify(visible)
}

/** Some signs change how the text beside them looks. Nobody should allow what they cannot read. */
export function visibly(text: string): string {
  return text.replace(/[\p{C}\p{Zl}\p{Zp}]/gu, (sign) => {
    const code = sign.codePointAt(0) ?? 0
    return `<U+${code.toString(16).toUpperCase().padStart(4, '0')}>`
  })
}
