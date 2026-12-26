import type { Shot } from '../../shared/api'
import { formatDuration } from '../ui/recordings-in-words'
import { lengthOf } from './shots'

export interface VideoFormat {
  /** In pixels. */
  readonly size: { readonly width: number; readonly height: number }
  /** Frames per second. */
  readonly rate: number
}

/** The picture goes dark in this many seconds before a cut, and comes back in as many after it. */
const DARK = 0.4
/**
 * The encoder may use so many bits for a pixel. That is enough for thin lines that move, and not too
 * much for the players of usual computers: about 80 Mbit/s in 4K with 60 frames per second.
 */
const BITS_PER_PIXEL = 0.11

export const framesIn = (shot: Pick<Shot, 'camera'>, rate: number): number =>
  Math.max(1, Math.round(lengthOf(shot) * rate))

export const framesOf = (shots: readonly Shot[], rate: number): number =>
  shots.reduce((sum, shot) => sum + framesIn(shot, rate), 0)

/** Bits per second. The eye sees less of each frame when there are more of them. */
export const bitrateOf = ({ size: { width, height }, rate }: VideoFormat): number =>
  Math.round((width * height * (rate + 30) * BITS_PER_PIXEL) / 1e6) * 1e6

/**
 * H.264 High, which the players of Windows and macOS have. The number at the end is the level that
 * a player must have for this many pixels each second: 4.0, 4.2, 5.1 or 5.2.
 */
export function codecOf({ size, rate }: VideoFormat): string {
  const [isLarge, isFast] = [size.width > 1920, rate > 30]
  return `avc1.6400${isLarge ? (isFast ? '34' : '33') : isFast ? '2a' : '28'}`
}

/** How dark a frame is, from 0 to 1. The film itself begins and ends in the light. */
export function darknessAt(
  frame: number,
  frames: number,
  rate: number,
  { isFirst, isLast }: { isFirst: boolean; isLast: boolean },
): number {
  // A short shot must also be seen.
  const fade = Math.min(DARK * rate, frames / 3)
  const [after, before] = [isFirst ? 1 : frame / fade, isLast ? 1 : (frames - 1 - frame) / fade]
  return 1 - Math.min(1, after, before)
}

/** How long it still takes, when `done` of `total` frames have taken so many seconds. */
export function timeLeft(done: number, total: number, seconds: number): string {
  // The first frames say little about the others.
  if (done < 5) return 'Working out how long it takes'
  const left = (seconds / done) * (total - done)
  if (left < 60) return 'Less than a minute left'
  const minutes = Math.round(left / 60)
  if (minutes < 60) return `About ${String(minutes)} ${minutes === 1 ? 'minute' : 'minutes'} left`
  return `About ${String(Math.floor(minutes / 60))} h ${String(minutes % 60)} min left`
}

/** Says which shots need more of the recording than there is. In what is missing, all stands still. */
export function tooShort(shots: readonly Shot[], recorded: number): string {
  const names = shots
    .filter((shot) => lengthOf(shot) * shot.speed > recorded + 1)
    .map(({ name, speed, camera }) => {
      return `“${name}” (${formatDuration(lengthOf({ camera }) * speed)})`
    })
  if (names.length === 0) return ''
  const has = `The recording goes on for ${formatDuration(recorded)} after the moment that is shown`
  return `${has}. That is less than what is needed for ${names.join(', ')}. The building stands still when it ends.`
}
