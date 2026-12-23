import { describe, expect, it } from 'vitest'
import { BENCHMARK_PATH, FILM_PATH, viewAt } from '../../trial/page/camera-path'
import { frameRates } from '../../trial/page/frame-rate'
import { graphicsCardName } from '../../trial/page/graphics-card'
import { distance, lengthOf, resample, roundCorners, slice } from '../../trial/page/polyline'
import { bendRadius, PIPES, ROOM } from '../../trial/page/scene/pipes'

describe('the plant room', () => {
  it('has 50 pipes, each with its own name', () => {
    expect(PIPES).toHaveLength(50)
    expect(new Set(PIPES.map((pipe) => pipe.id)).size).toBe(50)
  })

  it.each(PIPES)('$id stays inside the room and its water moves', (pipe) => {
    expect(pipe.speed).toBeGreaterThan(0)
    for (const [x, y, z] of pipe.route) {
      expect(x).toBeGreaterThanOrEqual(ROOM.left)
      expect(x).toBeLessThanOrEqual(ROOM.right)
      expect(y).toBeGreaterThan(0)
      expect(y).toBeLessThanOrEqual(ROOM.height)
      expect(z).toBeGreaterThanOrEqual(ROOM.back)
      expect(z).toBeLessThanOrEqual(ROOM.front)
    }
  })

  it.each(PIPES.filter((pipe) => pipe.cutOpen))('$id is cut open within its length', (pipe) => {
    const length = lengthOf(roundCorners(pipe.route, bendRadius(pipe)))
    const [from, to] = pipe.cutOpen ?? [0, 0]
    expect(from).toBeGreaterThan(0)
    expect(to).toBeGreaterThan(from)
    expect(to).toBeLessThan(length)
  })
})

describe('polyline', () => {
  const corner = [
    [0, 0, 0],
    [2, 0, 0],
    [2, 2, 0],
  ] as const

  it('rounds a corner and keeps both ends', () => {
    const rounded = roundCorners(corner, 0.5)
    expect(rounded.at(0)).toEqual([0, 0, 0])
    expect(rounded.at(-1)).toEqual([2, 2, 0])
    expect(rounded).not.toContainEqual([2, 0, 0])
    expect(lengthOf(rounded)).toBeLessThan(4)
  })

  it('slices by distance, across a corner', () => {
    const part = slice(corner, 1, 3)
    expect(part).toEqual([
      [1, 0, 0],
      [2, 0, 0],
      [2, 1, 0],
    ])
    expect(slice(corner, 0, 4)).toEqual(corner)
  })

  it('slices a piece between two points of the line', () => {
    expect(slice(corner, 0.5, 1.5)).toEqual([
      [0.5, 0, 0],
      [1.5, 0, 0],
    ])
  })

  it('resamples at equal distances', () => {
    const samples = resample(corner, 9)
    expect(samples).toHaveLength(9)
    samples.slice(1).forEach((point, i) => {
      expect(distance(samples[i] ?? point, point)).toBeCloseTo(0.5)
    })
  })
})

describe('camera path', () => {
  it('takes 60 seconds for the benchmark and 10 for the film', () => {
    expect(BENCHMARK_PATH.seconds).toBe(60)
    expect(FILM_PATH.seconds).toBe(10)
  })

  it('goes round: the benchmark ends where it starts', () => {
    const start = viewAt(BENCHMARK_PATH, 0)
    const end = viewAt(BENCHMARK_PATH, 60)
    expect(distance(start.position, end.position)).toBeCloseTo(0)
    expect(distance(start.target, end.target)).toBeCloseTo(0)
  })

  it.each([
    ['benchmark', BENCHMARK_PATH],
    ['film', FILM_PATH],
  ])('%s stays inside the room and never jumps', (_name, path) => {
    let previous = viewAt(path, 0)
    for (let frame = 1; frame <= path.seconds * 60; frame++) {
      const view = viewAt(path, frame / 60)
      const [x, y, z] = view.position
      expect(Math.abs(x)).toBeLessThan(ROOM.right)
      expect(y > 0.5 && y < 3.2).toBe(true)
      expect(z > -2 && z < ROOM.front).toBe(true)
      expect(distance(previous.position, view.position)).toBeLessThan(0.05)
      previous = view
    }
  })
})

describe('frameRates', () => {
  it('gives the same number twice when all frames take equally long', () => {
    const rates = frameRates(Array.from({ length: 600 }, () => 20))
    expect(rates.averageFps).toBeCloseTo(50)
    expect(rates.slowest1PercentFps).toBeCloseTo(50)
  })

  it('takes the slowest 1% of the frames, not one single frame', () => {
    const durations = Array.from({ length: 1000 }, (_, i) => (i % 100 === 0 ? 50 : 10))
    const rates = frameRates(durations)
    expect(rates.slowest1PercentFps).toBeCloseTo(20)
    expect(rates.averageFps).toBeCloseTo(1000 / 10.4)
  })

  it('uses at least one frame, and refuses an empty run', () => {
    expect(frameRates([10, 40]).slowest1PercentFps).toBeCloseTo(25)
    expect(() => frameRates([])).toThrow('No frames')
  })
})

describe('graphicsCardName', () => {
  it.each([
    [
      'ANGLE (NVIDIA, NVIDIA GeForce RTX 5070 Ti (0x00002C05) Direct3D11 vs_5_0 ps_5_0, D3D11-32.0.16.2147)',
      'NVIDIA GeForce RTX 5070 Ti',
    ],
    [
      'ANGLE (Intel, Intel(R) UHD Graphics 770 (0x0000A780) Direct3D11 vs_5_0 ps_5_0, D3D11-32.0.101.7085)',
      'Intel(R) UHD Graphics 770',
    ],
    [
      'ANGLE (Apple, ANGLE Metal Renderer: Apple M3 Pro, Version 15.1 (Build 24B83))',
      'Apple M3 Pro',
    ],
    ['Some other card', 'Some other card'],
  ])('finds the card in %j', (reported, name) => {
    expect(graphicsCardName(reported)).toBe(name)
  })
})
