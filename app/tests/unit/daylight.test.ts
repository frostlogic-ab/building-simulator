import { Box3, type Scene, Texture, Vector3 } from 'three/webgpu'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import type { Daylight as DaylightType } from '../../src/renderer/scene/daylight'
import { sunOverStockholm } from '../../src/renderer/scene/sun'

/** What was done for the photos since the last look. */
const done = vi.hoisted(() => [] as string[])
/** Where the light and what it shines at were in the world, each time that a photo was taken. */
const photos = vi.hoisted(() => [] as { light: number[]; target: number[]; isPlaced: boolean }[])

// A photo needs a graphics card. This one only looks where the light is, as the shadow does.
vi.mock('three/webgpu', async (original) => {
  const three = await original<typeof import('three/webgpu')>()
  class PMREMGenerator {
    fromCubemap() {
      done.push('develop')
      return { texture: new Texture() }
    }

    fromScene(scene: Scene) {
      done.push('all sides')
      scene.traverse((it) => {
        if (!(it instanceof three.DirectionalLight)) return
        const light = it
        const placeOf = (object: { matrixWorld: { elements: number[] } }) =>
          object.matrixWorld.elements.slice(12, 15)
        photos.push({
          light: placeOf(light),
          target: placeOf(light.target),
          isPlaced: light.shadow.needsUpdate,
        })
      })
      return { texture: new Texture() }
    }
  }
  return { ...three, PMREMGenerator }
})

const { Scene: World, WebGPUCoordinateSystem } = await import('three/webgpu')
const { Daylight } = await import('../../src/renderer/scene/daylight')

describe('the shadow of the sun', () => {
  const middle = new Vector3(15, 4, -6)
  let scene: Scene
  let daylight: DaylightType

  /** Draws a frame as the stage does: it works out all places before the light is moved. */
  const frame = (time: string, now: number) => {
    scene.updateMatrixWorld()
    daylight.update(sunOverStockholm(time), 0, now)
  }

  beforeEach(() => {
    scene = new World()
    scene.matrixWorldAutoUpdate = false
    scene.matrixAutoUpdate = false
    let side = 0
    const renderer = {
      coordinateSystem: WebGPUCoordinateSystem,
      setRenderTarget: (_: unknown, wanted = 0) => {
        side = wanted
      },
      render: () => {
        done.push(`side ${String(side)}`)
      },
    }
    const fades = {
      whileSolid: (action: () => void) => {
        action()
      },
    }
    daylight = new Daylight(renderer as never, scene, fades as never)
    const inside = new Box3(new Vector3(0, 0, -12), new Vector3(30, 8, 0))
    daylight.fit({ bounds: inside, rooms: [{ inside, windows: [1, 0, 0, 0] }] })
    photos.length = 0
  })

  it('falls from where the sun is now, also after a long jump in time', () => {
    frame('2026-07-13T08:00:00', 0)
    const morning = photos.at(-1)
    photos.length = 0
    // Nothing else changes, so there is no other reason to draw it again.
    frame('2026-07-13T16:00:00', 60_000)
    const [afternoon] = photos
    expect(photos).toHaveLength(1)
    expect(afternoon?.isPlaced).toBe(true)

    const towards = (photo = afternoon) =>
      new Vector3(...(photo?.light ?? [])).sub(new Vector3(...(photo?.target ?? []))).normalize()
    for (const [photo, time] of [
      [morning, '2026-07-13T08:00:00'],
      [afternoon, '2026-07-13T16:00:00'],
    ] as const) {
      const sun = new Vector3(...sunOverStockholm(time).direction)
      expect(towards(photo).angleTo(sun)).toBeLessThan(0.001)
      expect(new Vector3(...(photo?.target ?? [])).distanceTo(middle)).toBeLessThan(0.001)
    }
    // From the east in the morning, and from the west in the afternoon.
    expect(towards(morning).x).toBeGreaterThan(0.3)
    expect(towards(afternoon).x).toBeLessThan(-0.3)
  })
  it('and its photos move on with the sun a bit in each frame, so that no picture takes long', () => {
    frame('2026-07-13T08:00:00', 0)
    done.length = 0
    const frames = Array.from({ length: 12 }, (_, i) => {
      done.length = 0
      frame('2026-07-13T08:02:00', 1000 + i * 16)
      return [...done]
    })
    const sides = [0, 1, 2, 3, 4, 5].map((side) => [`side ${String(side)}`])
    // First only the shadow, then the sky, and the room at last.
    expect(frames).toEqual([[], ['all sides'], ...sides, ['develop'], [], [], []])
  })

  it('and its photos are there at once after a jump in time, also while others are taken', () => {
    frame('2026-07-13T08:00:00', 0)
    frame('2026-07-13T08:02:00', 1000)
    frame('2026-07-13T08:02:00', 1016)
    done.length = 0
    // Not more often than every third of a second. What was begun goes on until then.
    frame('2026-07-13T16:00:00', 1032)
    expect(done).toEqual(['side 0'])
    done.length = 0
    frame('2026-07-13T16:00:00', 1400)
    expect(done).toEqual(['all sides', 'all sides'])
    frame('2026-07-13T16:00:00', 1416)
    expect(done).toHaveLength(2)
  })
})
