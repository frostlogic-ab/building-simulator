import { CanvasSource, Mp4OutputFormat, Output, Quality, StreamTarget } from 'mediabunny'
import type { VideoFile } from '../../preload/api'
import type { PictureSize, Stage } from '../scene/stage'
import type { Replay } from '../state/replay'
import type { Overlay } from './overlay'
import type { Player } from './player'
import { bitrateOf, codecOf, darknessAt, framesIn, framesOf, type VideoFormat } from './video'

/** Frames drawn before the first one of a shot, until the light and the smoothing have settled. */
const RUN_UP = 6
/** The frames of a draft, which are made larger for the video. */
const DRAFT: PictureSize = { width: 320, height: 180 }
/** The colour between two shots, as in film.css. */
const COVER = '#05080d'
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
  /** Whether each frame is drawn small and fast, for a test. */
  readonly isDraft: boolean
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
 * the system or of Chromium. Gives the name of the file.
 */
export async function exportFilm(film: Export): Promise<string> {
  const { stage, replay, video } = film
  stage.beginFilm(film.isDraft ? DRAFT : film.format.size, film.isDraft)
  replay.follow(() => stage.now)
  try {
    await write(film)
    return await video.finish()
  } catch (error) {
    await video.discard().catch((why: unknown) => {
      throw new Error('a part of it could not be removed', { cause: why })
    })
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
    // In seconds. A player can only jump to such a frame, and each one changes the grain a little.
    keyFrameInterval: 2,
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
