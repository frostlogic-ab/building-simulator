import { describe, expect, it } from 'vitest'
import {
  bitrateOf,
  codecOf,
  darknessAt,
  framesIn,
  framesOf,
  timeLeft,
  tooShort,
} from '../../src/renderer/film/video'
import type { Shot } from '../../src/shared/api'

const shot = (name: string, duration_s: number, speed = 60): Shot => {
  const view = { position: { x_m: 0, y_m: -20, z_m: 5 }, target: { x_m: 0, y_m: 0, z_m: 0 } }
  return {
    name,
    speed,
    camera: [
      { ...view, duration_s },
      { ...view, duration_s: 0 },
    ],
  }
}
const FULL_HD = { width: 1920, height: 1080 }
const LARGE = { width: 3840, height: 2160 }

describe('the frames of a video', () => {
  it('are as many as the length of the shots says', () => {
    expect(framesIn(shot('One', 2), 30)).toBe(60)
    expect(framesIn(shot('One', 11.5), 60)).toBe(690)
    expect(framesOf([shot('One', 2), shot('Two', 0.5)], 60)).toBe(150)
  })

  it('are never none', () => {
    expect(framesIn(shot('Still', 0), 30)).toBe(1)
  })

  it('go dark before a cut and come back after it, and nowhere else', () => {
    const dark = (at: number, isFirst: boolean, isLast: boolean) =>
      darknessAt(at, 60, 30, { isFirst, isLast })
    expect(dark(0, false, false)).toBe(1)
    expect(dark(59, false, false)).toBe(1)
    expect(dark(30, false, false)).toBe(0)
    expect(dark(6, false, false)).toBeCloseTo(0.5)
    expect(dark(0, true, false)).toBe(0)
    expect(dark(59, false, true)).toBe(0)
  })

  it('are also seen when the shot is very short', () => {
    expect(darknessAt(3, 6, 60, { isFirst: false, isLast: false })).toBe(0)
  })
})

describe('the encoder', () => {
  it('is asked for the level that the size and the rate need', () => {
    expect(codecOf({ size: FULL_HD, rate: 30 })).toBe('avc1.640028')
    expect(codecOf({ size: FULL_HD, rate: 60 })).toBe('avc1.64002a')
    expect(codecOf({ size: LARGE, rate: 30 })).toBe('avc1.640033')
    expect(codecOf({ size: LARGE, rate: 60 })).toBe('avc1.640034')
  })

  it('may use more for more pixels and more frames, and not more than the level allows', () => {
    expect(bitrateOf({ size: FULL_HD, rate: 30 })).toBeLessThanOrEqual(25e6)
    expect(bitrateOf({ size: LARGE, rate: 60 })).toBeLessThanOrEqual(300e6)
    expect(bitrateOf({ size: LARGE, rate: 30 })).toBeGreaterThan(
      bitrateOf({ size: FULL_HD, rate: 60 }),
    )
  })
})

describe('what the panel says', () => {
  it('has the time that is left', () => {
    expect(timeLeft(2, 100, 1)).toBe('Working out how long it takes')
    expect(timeLeft(50, 100, 30)).toBe('Less than a minute left')
    expect(timeLeft(100, 1200, 6)).toBe('About 1 minute left')
    expect(timeLeft(100, 1200, 30)).toBe('About 6 minutes left')
    expect(timeLeft(100, 1200, 600)).toBe('About 1 h 50 min left')
  })

  it('names the shots that need more than what was recorded', () => {
    const shots = [shot('Opening', 10), shot('Heating off', 20, 600)]
    expect(tooShort(shots, 4 * 3600)).toBe('')
    expect(tooShort(shots, 900)).toContain('“Heating off”')
    expect(tooShort(shots, 900)).not.toContain('Opening')
  })
})
