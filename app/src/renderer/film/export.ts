import { CanvasSource, Mp4OutputFormat, Output, Quality, StreamTarget } from 'mediabunny'
import type { VideoFile } from '../../preload/api'
import type { Shot } from '../../shared/api'
import type { PictureSize, Stage } from '../scene/stage'
import type { Replay } from '../state/replay'
import type { Overlay } from './overlay'
import type { Player } from './player'
import { lengthOf } from './shots'

export interface VideoFormat {
  readonly size: PictureSize
  /** Frames per second. */
  readonly rate: number
}

/** Frames drawn before the first one of a shot, until the light and the smoothing have settled. */
const RUN_UP = 6
/** The picture goes dark in this many seconds before a cut, and comes back in as many after it. */
const DARK = 0.4
/** The colour between two shots, as in film.css. */
const COVER = '#05080d'
/** The encoder may use so many bits for a pixel. That is enough for thin lines that move. */
const BITS_PER_PIXEL = 0.16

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

/** Whether this computer has an encoder for such a video. */
export async function canEncode(format: VideoFormat): Promise<boolean> {
  const { size, rate } = format
  const config = { codec: codecOf(format), ...size, framerate: rate, bitrate: bitrateOf(format) }
  const { supported } = await VideoEncoder.isConfigSupported(config)
  return supported ?? false
}

export interface Export {
  readonly stage: Stage
  /** Follows the clock of the film in the meantime. */
  readonly replay: Replay
  /** Has only the shots that are exported, and a screen that covers nothing. */
  readonly player: Player
  /** What is written in the picture. */
  readonly overlay: Overlay
  readonly format: VideoFormat
  readonly video: VideoFile
  /** Each frame is put together here. It shows how far the film has come. */
  readonly canvas: HTMLCanvasElement
  /** Stops it. Nothing of the video is left then. */
  readonly signal: AbortSignal
  readonly onProgress: (done: number, total: number) => void
}

/**
 * Plays the shots over the recording with a clock of its own, draws each frame in Film quality, and
 * writes the video. A slow computer takes longer, and makes the same film. The encoder is the one of
 * the system or of Chromium.
 */
export async function exportFilm(film: Export): Promise<void> {
  const { stage, replay, video } = film
  stage.beginFilm(film.format.size)
  replay.follow(() => stage.now)
  try {
    await write(film)
    await video.finish()
  } catch (error) {
    await video.discard()
    throw error
  } finally {
    replay.follow()
    stage.endFilm()
  }
}

async function write(film: Export): Promise<void> {
  const { player, format, video, canvas, signal, onProgress } = film
  const { size, rate } = format
  const total = framesOf(player.shots, rate)
  canvas.width = size.width
  canvas.height = size.height
  const context = canvas.getContext('2d', { alpha: false })
  if (!context) throw new Error('the picture cannot be put together')

  const file = new WritableStream<{ data: Uint8Array<ArrayBuffer>; position: number }>({
    write: ({ data, position }) => video.write(data, position),
  })
  const output = new Output({
    // What a player needs first is at the beginning, so that it can also start on a web page.
    format: new Mp4OutputFormat({ fastStart: 'reserve' }),
    target: new StreamTarget(file, { chunked: true, chunkSize: 4 * 1024 * 1024 }),
  })
  let encoded = 0
  const frames = new CanvasSource(canvas, {
    codec: 'avc',
    fullCodecString: codecOf(format),
    quality: new Quality({ bitrate: bitrateOf(format) }),
    keyFrameInterval: 1,
    // "realtime" would allow the encoder to leave out frames.
    latencyMode: 'quality',
    onEncodedPacket: () => {
      encoded += 1
    },
  })
  output.addVideoTrack(frames, { frameRate: rate, maximumPacketCount: total })
  try {
    await output.start()
    let done = 0
    for (const [index, shot] of player.shots.entries()) {
      const count = framesIn(shot, rate)
      const place = { isFirst: index === 0, isLast: index === player.shots.length - 1 }
      await beginShot(film, index)
      for (let frame = 0; frame < count; frame++) {
        signal.throwIfAborted()
        const dark = darknessAt(frame, count, rate, place)
        await drawFrame(film, context, frame === 0 ? 0 : 1 / rate, dark)
        canvas.dataset['camera'] = JSON.stringify(film.stage.rig.view)
        canvas.dataset['frame'] = String(done)
        await frames.add(done / rate, 1 / rate)
        done += 1
        onProgress(done, total)
        await breathe()
      }
    }
    await output.finalize()
  } catch (error) {
    // It may have failed because the output did.
    await output.cancel().catch(() => undefined)
    throw error
  }
  signal.throwIfAborted()
  if (encoded !== total) {
    throw new Error(`the encoder gave ${String(encoded)} frames instead of ${String(total)}`)
  }
}

/** Goes to the first frame of a shot, and lets the light come to rest there. */
async function beginShot({ stage, player, signal }: Export, index: number): Promise<void> {
  // The shot after it is begun here, and not by the player.
  await player.begin(index, { ended: () => undefined })
  for (let frame = 0; frame < RUN_UP; frame++) {
    signal.throwIfAborted()
    stage.drawFilm(0)
    await breathe()
  }
}

/** Puts one frame together, which comes `seconds` after the one before it. `dark` is from 0 to 1. */
async function drawFrame(
  { stage, replay, player, overlay, format: { size } }: Export,
  context: CanvasRenderingContext2D,
  seconds: number,
  dark: number,
): Promise<void> {
  if (seconds > 0) {
    await replay.advance(seconds)
    player.tick(seconds)
  }
  stage.drawFilm(seconds)
  const { width, height } = size
  // At once, because the picture of the stage is gone when anything else has happened.
  context.drawImage(stage.renderer.domElement, 0, 0, width, height)
  context.drawImage(await overlay.image(size), 0, 0, width, height)
  if (dark <= 0) return
  context.globalAlpha = dark
  context.fillStyle = COVER
  context.fillRect(0, 0, width, height)
  context.globalAlpha = 1
}

/**
 * Lets the page do something else, such as hearing a click. A timer would wait for a whole second
 * when the window is behind others.
 */
function breathe(): Promise<void> {
  return new Promise((resolve) => {
    const { port1, port2 } = new MessageChannel()
    port1.onmessage = () => {
      port1.close()
      resolve()
    }
    port2.postMessage(null)
  })
}
