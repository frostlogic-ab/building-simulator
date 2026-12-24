import type { Launch, LinkMessage, Timing } from '../../shared/api'
import type { Building, OwnProgram } from '../state/building'
import { formatNumber } from './format'

/** What the app says about one program of your own, in the list of all and in its tab. */
export interface ProgramInWords {
  readonly equipment: string
  /** The name of the equipment that it runs. */
  readonly name: string
  /** The file to change, or what stands in its place. */
  readonly file: string
  /** The equipment folder. Empty when there is none. */
  readonly folder: string
  /** How it is, in the few words that a list has room for. */
  readonly status: string
  /** The same in the tab. */
  readonly state: string
  readonly light: 'good' | 'idle' | 'bad'
  /** What it means for the building, and what to do. Empty when there is nothing to say. */
  readonly note: string
  /** What was wrong with its last answer. */
  readonly problem: string
  /** Its command, or where it must connect. */
  readonly place: string
  readonly timing: Timing
  readonly output: readonly string[]
  /** The newest first. */
  readonly messages: readonly LinkMessage[]
  readonly messageCount: string
  /** What the button to start it says. */
  readonly start: string
  readonly canStart: boolean
  /** What the button to stop it says. */
  readonly stop: string
  readonly canStop: boolean
  /** Whether it is of use to wait for one that the user starts. */
  readonly canWait: boolean
}

/** The port that a program connects to when nobody tells it another one. */
const USUAL_PORT = 7021

const DEAD =
  'The equipment has a dead controller: its actuators go to their safe positions, and it is silent on the network. The rest of the building carries on.'

export const programsInWords = (building: Building): ProgramInWords[] =>
  building.programs.map((program) => inWords(program, building))

/** In a recording, there is nothing that the user could do about it now. */
export function programInWords(
  building: Building,
  equipment: string,
  isRecording = false,
): ProgramInWords | undefined {
  const program = building.programs.find((it) => it.equipment === equipment)
  return program && inWords(program, building, isRecording)
}

function inWords(program: OwnProgram, building: Building, isRecording = false): ProgramInWords {
  const { equipment, state, is_yours: isYours } = program
  const isAwaited = isYours && state === 'waiting-to-connect'
  return {
    equipment,
    name: equipmentName(building, equipment),
    file: visibly(program.file ?? 'Your program'),
    folder: visibly(program.folder ?? ''),
    ...statusOf(program, holdsTime(program, building.held_by), isRecording),
    problem: problemOf(program),
    place:
      program.launch && !isYours
        ? commandOf(program.launch)
        : isYours
          ? `You start it yourself, on 127.0.0.1:${String(program.port)}`
          : '',
    timing: program.timing,
    output: program.output,
    messages: program.messages.toReversed(),
    messageCount: formatNumber(program.message_count, 0),
    start: isThere(program) && !isYours ? 'Start again' : 'Start program',
    // Only a program with a command has a file.
    canStart: program.file !== undefined && state !== 'needs-permission',
    stop: isAwaited ? 'Stop waiting' : 'Stop program',
    canStop: isThere(program),
    canWait: !isYours || state === 'gone',
  }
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

function statusOf(
  program: OwnProgram,
  holds: boolean,
  isRecording: boolean,
): Pick<ProgramInWords, 'status' | 'state' | 'light' | 'note'> {
  switch (program.state) {
    case 'needs-permission':
      return { status: 'Not allowed', state: 'Not allowed to start', light: 'idle', note: '' }
    case 'waiting-to-connect':
      if (!program.is_yours)
        return { status: 'Starting', state: 'Starting', light: 'idle', note: '' }
      return {
        status: 'Not connected',
        state: 'Waiting for your program',
        light: 'idle',
        note: isRecording
          ? ''
          : `${howToConnect(program)}${holds ? ' The building stands still until it is there.' : ''}`,
      }
    case 'waiting-for-answer':
      return {
        status: 'Waiting for it',
        state: 'Waiting for your program',
        light: 'idle',
        note: 'The building stands still until the program answers. It may be at a breakpoint.',
      }
    case 'in-step':
      return { status: 'In step', state: 'Runs in step', light: 'good', note: '' }
    case 'free-running':
      return { status: 'Free running', state: 'Free running', light: 'good', note: '' }
    case 'not-answering':
      return {
        status: 'No answer',
        state: 'Does not answer',
        light: 'bad',
        note: `${reason(program)} ${DEAD}`,
      }
    case 'gone':
      return {
        status: 'Stopped',
        state: 'Stopped',
        light: 'bad',
        note: `${reason(program)} ${DEAD}${isMissing(program) && !isRecording ? ` ${BUILD_IT}` : ''}`,
      }
  }
}

function howToConnect({ port }: OwnProgram): string {
  const start = 'Start your program now, for example in a debugger.'
  if (port === USUAL_PORT) return `${start} It connects to port ${String(port)}.`
  return `Set the environment variable BSIM_LINK_PORT to ${String(port)}. ${start}`
}

/** The core has looked for what it should start, and has not found it. */
const isMissing = ({ is_yours: isYours, launch }: OwnProgram): boolean => !isYours && !launch
const BUILD_IT = 'If it has to be built first, do that in its folder, and then start it.'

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
