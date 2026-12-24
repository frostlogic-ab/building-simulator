import {
  ALL_FORMATS,
  BufferSource,
  BufferTarget,
  CanvasSource,
  EncodedPacketSink,
  Input,
  Mp4OutputFormat,
  Output,
  Quality,
} from 'mediabunny'
import { FILM_PATH, viewAt } from './camera-path'
import type { Stage } from './stage'

export const FILM_SIZE = { width: 3840, height: 2160 }
export const FILM_FPS = 60

export interface FilmLength {
  /** Frames drawn before the first one in the film, so light and smoothing have settled. */
  runUpFrames: number
  frames: number
}

export const FULL_FILM: FilmLength = { runUpFrames: 40, frames: FILM_PATH.seconds * FILM_FPS }

/**
 * Draws the film frame by frame at fixed time and encodes every frame. A slow computer takes
 * longer and gives the same film. The encoder is the one of the system or of Chromium.
 */
export async function exportFilm(
  stage: Stage,
  length: FilmLength,
  onProgress: (framesDone: number) => void,
): Promise<ArrayBuffer> {
  const target = new BufferTarget()
  const output = new Output({ format: new Mp4OutputFormat(), target })
  const frames = new CanvasSource(stage.renderer.domElement, {
    codec: 'avc',
    quality: new Quality({ bitrate: 80_000_000 }),
    keyFrameInterval: 1,
    // "realtime" would allow the encoder to drop frames.
    latencyMode: 'quality',
  })
  output.addVideoTrack(frames, { frameRate: FILM_FPS })
  await output.start()

  for (let frame = -length.runUpFrames; frame < length.frames; frame++) {
    const seconds = frame / FILM_FPS
    stage.drawView(viewAt(FILM_PATH, seconds), seconds, 1 / FILM_FPS)
    if (frame < 0) continue
    // Takes the picture right away, before anything else can draw.
    await frames.add(seconds, 1 / FILM_FPS)
    onProgress(frame + 1)
  }
  await output.finalize()
  if (!target.buffer) throw new Error('The encoder gave no video')

  const written = await countFrames(target.buffer)
  if (written !== length.frames) {
    throw new Error(`The video has ${String(written)} frames instead of ${String(length.frames)}`)
  }
  return target.buffer
}

/** Reads the finished file back and counts the frames in it. */
async function countFrames(video: ArrayBuffer): Promise<number> {
  const input = new Input({ formats: ALL_FORMATS, source: new BufferSource(video) })
  const track = await input.getPrimaryVideoTrack()
  if (!track) return 0
  const sink = new EncodedPacketSink(track)
  let frames = 0
  let packet = await sink.getFirstPacket()
  while (packet) {
    frames++
    packet = await sink.getNextPacket(packet)
  }
  return frames
}
