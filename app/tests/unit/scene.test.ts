import {
  Box3,
  BoxGeometry,
  Color,
  Group,
  InstancedMesh,
  LineSegments,
  Matrix4,
  Mesh,
  MeshStandardNodeMaterial,
  type Object3D,
  PerspectiveCamera,
  Vector3,
} from 'three/webgpu'
import { mergeGeometries } from 'three/addons/utils/BufferGeometryUtils.js'
import { describe, expect, it } from 'vitest'
import { clip } from '../../src/renderer/equipment/parts/shapes'
import { distanceToFit, type View, viewDuring } from '../../src/renderer/scene/camera'
import {
  ALONE_SEEN_FROM,
  Fades,
  SEEN_FROM,
  setFaint,
  SHADOW_ONLY,
  SOLID_SEEN_FROM,
  TINY_ALONE_BELOW,
  TINY_BELOW,
  TINY_SOLID_BELOW,
} from '../../src/renderer/scene/fade'
import {
  box,
  cylinder,
  duct,
  Parts,
  Pieces,
  pipe,
  roundCorners,
  sphere,
} from '../../src/renderer/scene/geometry'
import { type Materials, paintOf, tileSize } from '../../src/renderer/scene/materials'
import { joinPaint, keepApart, mergePaint } from '../../src/renderer/scene/paint'
import { Resolution } from '../../src/renderer/scene/resolution'
import { skyColours } from '../../src/renderer/scene/sky'
import { sunOverStockholm } from '../../src/renderer/scene/sun'

const near = (values: readonly number[]) =>
  values.map((value) => expect.closeTo(value, 4) as number)

describe('the sun over Stockholm', () => {
  // Altitudes from 90 - 59.33 + declination: 23.44 at midsummer and -23.44 at midwinter.
  it.each([
    ['2026-06-21', 54.1],
    ['2026-12-21', 7.2],
    ['2026-03-21', 30.9],
  ])('stands highest at %s at %d degrees', (day, altitude) => {
    const all = Array.from({ length: 24 * 12 }, (_, i) => {
      const time = new Date(Date.parse(`${day}T00:00:00Z`) + i * 300_000).toISOString()
      return sunOverStockholm(time.slice(0, 19)).altitude
    })
    expect(Math.abs(Math.max(...all) - altitude)).toBeLessThan(1)
  })

  it('rises in the south-east and sets in the south-west in January', () => {
    const { direction: morning } = sunOverStockholm('2026-01-20T09:30:00')
    const { direction: afternoon } = sunOverStockholm('2026-01-20T14:30:00')
    expect(morning[0]).toBeGreaterThan(0.3)
    expect(afternoon[0]).toBeLessThan(-0.3)
    expect(morning[2]).toBeGreaterThan(0)
    expect(afternoon[2]).toBeGreaterThan(0)
  })

  it('is due south at solar noon, which moves through the year', () => {
    // Solar noon in Stockholm is at 11:59 on 20 January and at 11:31 on 3 November.
    expect(Math.abs(sunOverStockholm('2026-01-20T11:59:00').direction[0])).toBeLessThan(0.01)
    expect(Math.abs(sunOverStockholm('2026-11-03T11:31:00').direction[0])).toBeLessThan(0.01)
  })

  it('is far below the horizon on a winter night, and gives a direction of length 1', () => {
    const { altitude, direction } = sunOverStockholm('2026-01-20T22:00:00.500')
    expect(altitude).toBeLessThan(-30)
    expect(Math.hypot(...direction)).toBeCloseTo(1)
  })

  it('refuses something that is not a time', () => {
    expect(() => sunOverStockholm('noon')).toThrow('"noon"')
  })
})

describe('the colours of the sky', () => {
  it('has no sunlight at night and the most in summer', () => {
    expect(skyColours(-40).strength).toBe(0)
    expect(skyColours(50).strength).toBeGreaterThan(skyColours(8).strength)
  })

  it('changes evenly: no jump anywhere', () => {
    for (let altitude = -30; altitude < 60; altitude += 0.1) {
      const [now, next] = [skyColours(altitude), skyColours(altitude + 0.1)]
      expect(Math.abs(now.horizon.r - next.horizon.r)).toBeLessThan(0.02)
      expect(Math.abs(now.strength - next.strength)).toBeLessThan(0.05)
    }
  })
})

describe('pipes and ducts', () => {
  const corner = [
    [0, 0, 0],
    [2, 0, 0],
    [2, 0, 2],
  ] as const

  /** Every triangle must look the same way as the normals of its corners, or it is not drawn. */
  function expectFacingOut(shape: ReturnType<typeof pipe>): void {
    const position = shape.getAttribute('position')
    const normal = shape.getAttribute('normal')
    const index = shape.getIndex()?.array ?? []
    const corners = [new Vector3(), new Vector3(), new Vector3()] as const
    for (let i = 0; i < index.length; i += 3) {
      corners.forEach((at, k) => at.fromBufferAttribute(position, index[i + k] ?? 0))
      const [a, b, c] = corners
      const face = b.clone().sub(a).cross(c.clone().sub(a))
      if (face.length() < 1e-9) continue
      const drawn = new Vector3().fromBufferAttribute(normal, index[i] ?? 0)
      expect(face.normalize().dot(drawn)).toBeGreaterThan(0.3)
    }
  }

  it('rounds a corner and keeps both ends', () => {
    const rounded = roundCorners(corner, 0.5)
    expect(rounded.at(0)).toEqual([0, 0, 0])
    expect(rounded.at(-1)).toEqual([2, 0, 2])
    expect(rounded).not.toContainEqual([2, 0, 0])
    expect(rounded).toContainEqual([1.5, 0, 0])
  })

  it('makes a pipe with its radius all along', () => {
    const shape = pipe(corner, 0.1)
    shape.computeBoundingBox()
    expect(shape.boundingBox?.min.toArray()).toEqual(near([0, -0.1, -0.1]))
    expect(shape.boundingBox?.max.toArray()).toEqual(near([2.1, 0.1, 2]))
    expectFacingOut(shape)
  })

  it('makes a duct that stays upright through a bend', () => {
    const shape = duct(corner, 0.4, 0.2)
    shape.computeBoundingBox()
    expect(shape.boundingBox?.min.toArray()).toEqual(near([0, -0.1, -0.2]))
    expect(shape.boundingBox?.max.toArray()).toEqual(near([2.2, 0.1, 2]))
    expectFacingOut(shape)
  })

  it('also makes them straight up', () => {
    const up = [
      [0, 0, 0],
      [0, 3, 0],
    ] as const
    const shape = duct(up, 0.4, 0.2)
    shape.computeBoundingBox()
    expect(shape.boundingBox?.max.toArray()).toEqual(near([0.2, 3, 0.1]))
    expectFacingOut(shape)
    expectFacingOut(pipe(up, 0.1))
  })
})

/** Stands in for the library, which needs a browser to load its images. */
const materials = new Proxy({} as Materials, {
  get: () => new MeshStandardNodeMaterial(),
})

const meshesIn = (group: Object3D) =>
  group.children.filter((child): child is Mesh => child instanceof Mesh)

describe('merging parts', () => {
  it('makes one mesh for each material, with every part where it was put', () => {
    const group = new Parts()
      .add('steel', box(1, 1, 1), [5, 0, 0])
      .add('steel', cylinder(0.5, 2), [-5, 0, 0])
      .add(
        'steel',
        pipe(
          [
            [0, 0, 0],
            [0, 4, 0],
          ],
          0.1,
        ),
      ) // prettier-ignore
      .add('copper', box(1, 1, 1))
      .build(materials)
    expect(group.children.map((mesh) => mesh.name)).toEqual(['steel', 'copper'])
    const bounds = new Box3().setFromObject(group)
    expect(bounds.min.toArray()).toEqual(near([-5.5, -1, -0.5]))
    expect(bounds.max.toArray()).toEqual(near([5.5, 4, 0.5]))
  })

  it('measures textures in metres, so they are equally large on everything', () => {
    const [mesh] = meshesIn(new Parts().add('oak', box(6, 1, 3)).build(materials))
    const uv = mesh?.geometry.getAttribute('uv')
    const across = Array.from({ length: uv?.count ?? 0 }, (_, i) => uv?.getX(i) ?? 0)
    expect(Math.max(...across) - Math.min(...across)).toBeCloseTo(6 / (tileSize('oak') ?? 0))
  })

  it('throws no shadow from glass and lamps', () => {
    const group = new Parts()
      .add('glass', box(1, 1, 1))
      .add('lamp', box(1, 1, 1))
      .add('steel', box(1, 1, 1))
      .build(materials)
    expect(group.children.map((mesh) => mesh.castShadow)).toEqual([false, false, true])
  })
})

describe('fading to glass', () => {
  const build = () => new Parts().add('steel', box(1, 1, 1)).build(materials)
  const look = (group: Object3D) => {
    const [solid] = meshesIn(group)
    if (!solid) throw new Error('The group has no mesh')
    const twins = solid.children
    return {
      solid,
      glassShown: twins.map((twin) => twin.visible),
      fade: solid.userData['fade'] as number,
    }
  }

  it('goes to glass and back, a little in each frame', () => {
    const group = build()
    const fades = new Fades(() => false)
    fades.fade(group, 'glass')
    fades.tick(0.1)
    expect(look(group).fade).toBeGreaterThan(0)
    expect(look(group).fade).toBeLessThan(1)
    expect(look(group).glassShown).toEqual([true, true])
    for (let i = 0; i < 10; i++) fades.tick(0.1)
    expect(look(group).fade).toBe(1)
    fades.fade(group, 'solid')
    for (let i = 0; i < 10; i++) fades.tick(0.1)
    expect(look(group).fade).toBe(0)
    expect(look(group).glassShown).toEqual([false, false])
  })

  it('never changes the material, which would need a new shader and freeze the picture', () => {
    const group = build()
    const { solid } = look(group)
    const before = {
      material: solid.material,
      version: (solid.material as { version: number }).version,
    }
    const fades = new Fades(() => false)
    fades.fade(group, 'glass')
    for (let i = 0; i < 10; i++) fades.tick(0.1)
    expect(solid.material).toBe(before.material)
    expect((solid.material as { version: number }).version).toBe(before.version)
    expect(solid.material).toMatchObject({ transparent: false, depthWrite: true })
  })

  it('leaves the picture as glass but still throws its shadow', () => {
    const group = build()
    const fades = new Fades(() => true)
    fades.fade(group, 'glass')
    fades.tick(0)
    const { solid } = look(group)
    expect(solid.layers.isEnabled(0)).toBe(false)
    expect(solid.layers.isEnabled(SHADOW_ONLY)).toBe(true)
    fades.whileSolid(() => {
      expect(solid.layers.isEnabled(0)).toBe(true)
      expect(look(group).fade).toBe(0)
    })
    expect(look(group).fade).toBe(1)
  })

  it('can also be gone, with no glass in its place, and still throws its shadow', () => {
    const group = build()
    const fades = new Fades(() => false)
    fades.set(group, 'gone')
    expect(look(group).glassShown).toEqual([false, false])
    expect(look(group).solid.layers.isEnabled(SHADOW_ONLY)).toBe(true)
    fades.set(group, 'glass')
    expect(look(group).glassShown).toEqual([true, true])
  })

  it('hides what is cut away whatever its look, except while the light is measured', () => {
    const group = build()
    const fades = new Fades(() => false)
    fades.setHidden(group, true)
    const { solid } = look(group)
    expect(solid.layers.isEnabled(0)).toBe(false)
    fades.set(group, 'glass')
    expect(look(group).glassShown).toEqual([false, false])
    fades.whileSolid(() => {
      expect(solid.layers.isEnabled(0)).toBe(true)
    })
    expect(solid.layers.isEnabled(0)).toBe(false)
    fades.set(group, 'solid')
    fades.setHidden(group, false)
    expect(solid.layers.isEnabled(0)).toBe(true)
  })

  it('fades things that repeat all together', () => {
    const chair = { kind: 'chair', make: (parts: Parts) => void parts.add('steel', sphere(1, 60)) }
    const group = new Pieces()
      .add(chair, [0, 0, 0])
      .add(chair, [2, 0, 0])
      .add(chair, [4, 0, 0])
      .build(materials)
    const fades = new Fades(() => false)
    fades.set(group, 'glass')
    const { solid } = look(group)
    expect(solid).toBeInstanceOf(InstancedMesh)
    expect(solid.children[0]).toMatchObject({ visible: true, count: 3 })
  })

  it('takes no time when the user wants less motion', () => {
    const group = build()
    const fades = new Fades(() => true)
    fades.fade(group, 'glass')
    fades.tick(0.001)
    expect(look(group).fade).toBe(1)
  })

  it('can also have its look at once, for the first picture', () => {
    const group = build()
    const fades = new Fades(() => false)
    fades.set(group, 'glass')
    expect(look(group).fade).toBe(1)
    expect(look(group).glassShown).toEqual([true, true])
  })

  it('fades everything but what is kept', () => {
    const [kept, inKept, other] = [new Group(), build(), build()]
    kept.add(inKept)
    const all = new Group().add(kept, other)
    const fades = new Fades(() => false)
    fades.fadeAllBut([kept], all)
    fades.finish(all)
    expect([look(inKept).fade, look(other).fade]).toEqual([0, 1])
    fades.fadeAllBut([other], all)
    fades.finish(all)
    expect([look(inKept).fade, look(other).fade]).toEqual([1, 0])
  })

  it('fades only the group that is asked for, and lets go of it', () => {
    const [one, other] = [build(), build()]
    const both = new Group().add(one, other)
    const fades = new Fades(() => true)
    fades.prepare(both)
    fades.fade(one, 'glass')
    fades.tick(0)
    expect([look(one).fade, look(other).fade]).toEqual([1, undefined])
    fades.forget(both)
    expect(look(one).solid.children).toEqual([])
    expect(look(one).solid.layers.isEnabled(0)).toBe(true)
  })
})

describe('the camera', () => {
  const from: View = { position: [0, 1, 10], target: [0, 1, 0] }
  const to: View = { position: [20, 1, 0], target: [0, 1, 0] }

  it('starts and ends a flight exactly at the views', () => {
    expect(viewDuring(from, to, 0)).toBe(from)
    expect(viewDuring(from, to, 1)).toBe(to)
  })

  it('goes round the target, never closer than either view', () => {
    for (let share = 0; share <= 1; share += 0.05) {
      const [x, , z] = viewDuring(from, to, share).position
      expect(Math.hypot(x, z)).toBeGreaterThan(9.99)
      expect(Math.hypot(x, z)).toBeLessThan(20.01)
    }
  })

  it('takes the shorter way round', () => {
    const left: View = { position: [-1, 0, -10], target: [0, 0, 0] }
    const right: View = { position: [1, 0, -10], target: [0, 0, 0] }
    expect(viewDuring(left, right, 0.5).position[2]).toBeLessThan(-9)
  })

  it('stands so far away that a box just fits', () => {
    const wide = new Box3(new Vector3(-5, -1, 0), new Vector3(5, 1, 0))
    const size = { width: 1000, height: 1000 }
    // 90 degrees: at 5 metres the picture is 10 metres wide.
    expect(distanceToFit(wide, [0, 0, 1], 90, size)).toBeCloseTo(5)
    expect(distanceToFit(wide, [1, 0, 0.0001], 90, size)).toBeCloseTo(6, 1)
  })

  it('goes further away when panels take room', () => {
    const wide = new Box3(new Vector3(-5, -1, 0), new Vector3(5, 1, 0))
    const size = { width: 1000, height: 1000 }
    const insets = { left: 200, right: 300, top: 0, bottom: 0 }
    expect(distanceToFit(wide, [0, 0, 1], 90, size, insets)).toBeCloseTo(10)
  })
})

describe('the resolution', () => {
  const run = (resolution: Resolution, duration: (scale: number) => number, seconds: number) => {
    for (let time = 0; time < seconds * 1000;) {
      const frame = duration(resolution.scale)
      resolution.add(frame)
      time += frame
    }
    return resolution.scale
  }

  it('stays full on a fast computer', () => {
    expect(run(new Resolution(), () => 16.7, 60)).toBe(1)
  })

  it('goes down until frames are fast enough, and hardly ever tries more', () => {
    const duration = (scale: number) => 70 * scale ** 2
    const resolution = new Resolution()
    const settled = run(resolution, duration, 20)
    expect(duration(settled)).toBeLessThanOrEqual(28)
    expect(settled).toBeGreaterThan(0.6)
    let [slow, all] = [0, 0]
    while (all < 3_600_000) {
      const frame = duration(resolution.scale)
      resolution.add(frame)
      all += frame
      if (frame > 28) slow += frame
    }
    expect(slow / all).toBeLessThan(0.01)
  })

  it('keeps its pixels when every other picture of the screen is missed', () => {
    const resolution = new Resolution()
    for (let i = 0; i < 300; i++) resolution.add(i % 2 === 0 ? 1000 / 60 : 2000 / 60)
    expect(resolution.scale).toBe(1)
  })

  it('keeps its pixels when fewer do not help, as on a screen that shows 30 pictures per second', () => {
    const resolution = new Resolution()
    let coarse = 0
    for (let i = 0; i < 30 * 600; i++) {
      resolution.add(1000 / 30)
      if (resolution.scale < 1) coarse++
    }
    expect(coarse / (30 * 600)).toBeLessThan(0.02)
    expect(run(resolution, () => 1000 / 30, 2)).toBe(1)
    // When it becomes slower than that because of the pixels, fewer are drawn at once.
    expect(run(resolution, (scale) => Math.max(1000 / 30, 70 * scale ** 2), 4)).toBeLessThan(0.75)
  })

  it.each([30, 40, 48])(
    'gets them back after a slow moment on a screen with %i a second',
    (hertz) => {
      for (const slow of [60, 500]) {
        const resolution = new Resolution()
        expect(run(resolution, () => slow, 2)).toBeLessThan(1)
        expect(run(resolution, () => 1000 / hertz, 300)).toBe(1)
        // And it keeps them nearly all the time.
        let coarse = 0
        for (let i = 0; i < hertz * 600; i++) {
          resolution.add(1000 / hertz)
          if (resolution.scale < 1) coarse++
        }
        expect(coarse / (hertz * 600)).toBeLessThan(0.02)
      }
    },
  )

  it('hardly ever tries more where even the fewest pixels are slow', () => {
    const resolution = new Resolution()
    const duration = (scale: number) => 250 * scale ** 2
    expect(run(resolution, duration, 20)).toBe(0.4)
    let [sharper, all] = [0, 0]
    while (all < 3_600_000) {
      const frame = duration(resolution.scale)
      resolution.add(frame)
      all += frame
      if (resolution.scale > 0.4) sharper += frame
    }
    expect(sharper / all).toBeLessThan(0.01)
  })

  it('goes back only to where fewer pixels still helped', () => {
    const scale = run(new Resolution(), (now) => Math.max(40, 90 * now ** 2), 9)
    expect(scale).toBeLessThan(0.75)
    expect(scale).toBeGreaterThan(0.5)
  })

  it('goes down within a few seconds on a very slow computer', () => {
    expect(run(new Resolution(), (scale) => 900 * scale ** 2, 8)).toBeLessThanOrEqual(0.5)
  })

  it('does not mind a single slow frame', () => {
    const resolution = new Resolution()
    for (let i = 0; i < 300; i++) resolution.add(i % 30 === 0 ? 400 : 10)
    expect(resolution.scale).toBe(1)
  })

  it('gets sharp again after something else made the computer slow for a while', () => {
    const resolution = new Resolution()
    expect(run(resolution, (scale) => 50 * scale ** 2, 3)).toBeLessThan(1)
    expect(run(resolution, () => 8, 120)).toBe(1)
  })

  it('waits no longer than the first time when it becomes slow again much later', () => {
    const resolution = new Resolution()
    const slowed = (scale: number) => 34 * scale ** 2
    run(resolution, slowed, 3)
    for (let again = 0; again < 3; again++) {
      expect(run(resolution, () => 8, 60)).toBe(1)
      expect(run(resolution, slowed, 3)).toBeLessThan(1)
    }
    expect(run(resolution, () => 8, 12)).toBe(1)
  })
})

describe('meshes that are drawn together', () => {
  const PLACES = [0, 5, 10]
  const boxes = () => {
    const group = new Group()
    const parts = PLACES.map((x) => new Mesh(new BoxGeometry(1, 1, 1).translate(x, 0, 0)))
    const [first, second, third] = parts
    if (!first || !second || !third) throw new Error('There is no box')
    group.add(...parts)
    const one = new Mesh(mergeGeometries(parts.map(({ geometry }) => geometry)))
    one.userData['twin'] = true
    group.add(one)
    const fades = new Fades(() => false)
    fades.prepare(group)
    fades.join(one, parts)
    const [shade, glass, outline] = group.children.slice(4) as [Mesh, Mesh, LineSegments]
    const alone = () => parts.filter((it) => it.visible).map((it) => parts.indexOf(it))
    return { group, first, second, third, one, shade, glass, outline, fades, alone }
  }
  /** Which boxes are drawn by a mesh for all of them, from where its corners are. */
  const drawnBy = ({ visible, geometry }: Mesh | LineSegments): number[] => {
    const { index, drawRange } = geometry
    if (!visible || !index) return []
    const drawn = [...index.array].slice(drawRange.start, drawRange.start + drawRange.count)
    const boxes = drawn.map((corner) => {
      return PLACES.findIndex(
        (x) => Math.abs(geometry.getAttribute('position').getX(corner) - x) < 1,
      )
    })
    // Every box has as many corners as another, so none is drawn twice or in part.
    const all = [...new Set(boxes)]
    expect(boxes.length).toBe(all.length * (geometry.hasAttribute('normal') ? 36 : 24))
    return all.sort()
  }

  it('are one while all of them are solid', () => {
    const { one, shade, glass, outline, fades, alone } = boxes()
    fades.tick(0.1)
    expect([one, shade, glass, outline].map(drawnBy)).toEqual([[0, 1, 2], [], [], []])
    expect(alone()).toEqual([])
  })

  it('are themselves while they fade, and then one again as glass with its edges', () => {
    const { first, third, one, shade, glass, outline, fades, alone } = boxes()
    fades.tick(0.1)
    fades.fade(first, 'glass')
    fades.fade(third, 'glass')
    fades.tick(0.1)
    expect([one, shade, glass, outline].map(drawnBy)).toEqual([[1], [], [], []])
    expect(alone()).toEqual([0, 2])
    fades.tick(1)
    expect([one, shade, glass, outline].map(drawnBy)).toEqual([[1], [0, 2], [0, 2], [0, 2]])
    expect(alone()).toEqual([])
    // What is glass still throws its shadow, as each of them does by itself.
    expect(shade.layers.isEnabled(0)).toBe(false)
    expect(shade.layers.isEnabled(SHADOW_ONLY)).toBe(true)
    fades.fade(first, 'solid')
    fades.tick(0.1)
    expect([one, glass].map(drawnBy)).toEqual([[1], [2]])
    expect(alone()).toEqual([0])
    fades.tick(1)
    expect([one, glass].map(drawnBy)).toEqual([[0, 1], [2]])
  })

  it('are all solid while the light is measured', () => {
    const { first, one, shade, glass, outline, fades } = boxes()
    fades.fade(first, 'glass')
    fades.tick(1)
    fades.whileSolid(() => {
      expect([one, shade, glass, outline].map(drawnBy)).toEqual([[1, 2], [0], [], []])
      expect(shade.layers.isEnabled(0)).toBe(true)
    })
    expect(shade.layers.isEnabled(0)).toBe(false)
    expect([one, shade, glass, outline].map(drawnBy)).toEqual([[1, 2], [0], [0], [0]])
  })

  it('are only drawn together as glass when it is as faint', () => {
    const { group, first, second, glass, fades, alone } = boxes()
    setFaint(group, 0.4)
    setFaint(second, 0.8)
    fades.fade(group, 'glass')
    fades.tick(1)
    expect(drawnBy(glass)).toEqual([0, 2])
    expect(glass.userData['faint']).toBe(0.4)
    expect(alone()).toEqual([1])
    setFaint(first, 0.8)
    fades.tick(1)
    expect(drawnBy(glass)).toEqual([0, 1])
    expect(glass.userData['faint']).toBe(0.8)
  })

  it('leave out glass that is too small to be seen', () => {
    const { group, glass, outline, fades } = boxes()
    fades.fade(group, 'glass')
    fades.tick(1)
    const camera = new PerspectiveCamera(40, 1.6)
    camera.position.set(-3000, 0, 0)
    fades.leaveOutTiny(camera, 1000)
    fades.tick(1)
    expect([glass, outline].map(drawnBy)).toEqual([[], []])
    camera.position.set(-20, 0, 0)
    fades.leaveOutTiny(camera, 1000)
    fades.tick(1)
    expect([glass, outline].map(drawnBy)).toEqual([
      [0, 1, 2],
      [0, 1, 2],
    ])
  })

  it('stay one without a part of them that is cut away, and are themselves when they leave', () => {
    const { group, first, one, glass, fades, alone } = boxes()
    fades.tick(0.1)
    fades.setHidden(first, true)
    fades.tick(0.1)
    expect(drawnBy(one)).toEqual([1, 2])
    // Only its shadow is left of it.
    expect(first.visible).toBe(true)
    expect(first.layers.isEnabled(0)).toBe(false)
    expect(first.layers.isEnabled(SHADOW_ONLY)).toBe(true)
    fades.setHidden(first, false)
    fades.tick(1)
    expect(drawnBy(one)).toEqual([0, 1, 2])
    fades.forget(group)
    expect(alone()).toEqual([0, 1, 2])
    expect(glass.parent).toBeNull()
  })
})

describe('the details of what is drawn together', () => {
  /** Two bars, each with a knob, and the first one also with a ring that is narrow. */
  const bars = () => {
    const material = new MeshStandardNodeMaterial()
    const library = new Proxy({} as Materials, { get: () => material })
    const things = [0, 5].map((z) => {
      const thing = new Parts()
        .add('steel', box(0.04, 0.04, 0.04), [0, 1, 0])
        .add('steel', box(4, 1, 1))
        .add('blue', box(0.06, 0.02, 0.02), [1, 1, 0])
      if (z === 0) thing.add('steel', clip(0.3, 0.002, 0.018, 20))
      const object = thing.build(library)
      object.position.z = z
      mergePaint(object, library)
      return object
    })
    const [joined] = joinPaint(things, library)
    if (!joined) throw new Error('Nothing was joined')
    const group = new Group().add(...things, joined.one)
    const fades = new Fades(() => true)
    fades.prepare(group)
    fades.join(joined.one, joined.parts)
    return { group, one: joined.one, fades }
  }
  const camera = new PerspectiveCamera(40, 1.6)
  // So that the bar does not stick out of it, the ring has 28 sides instead of 20.
  const [BOX, RING] = [36, 28 * 6 * 3]
  const ALL = 2 * 3 * BOX + RING

  it('are left out from far away, and come back', () => {
    const { group, one, fades } = bars()
    const drawnFrom = (x: number, isFilm = false) => {
      camera.position.set(x, 0, 0)
      fades.leaveOutTiny(camera, 1000, isFilm)
      if (!isFilm) fades.tick(1)
      const { index, drawRange } = one.geometry
      return [...(index?.array ?? [])].slice(0, drawRange.count)
    }
    fades.tick(1)
    expect(drawnFrom(5)).toHaveLength(ALL)
    const plain = drawnFrom(200)
    expect(plain).toHaveLength(2 * BOX)
    // Only the bars themselves are left, which are far larger.
    const position = one.geometry.getAttribute('position')
    for (const corner of plain) expect(Math.abs(position.getX(corner))).toBe(2)
    expect(drawnFrom(5)).toHaveLength(ALL)
    // Every picture of a film has all of them, also the first one.
    drawnFrom(200)
    expect(drawnFrom(200, true)).toHaveLength(ALL)
    fades.forget(group)
  })

  it('are left out of glass too, but not its edges', () => {
    const { group, one, fades } = bars()
    const drawn = (it: Mesh | LineSegments) => it.geometry.drawRange.count
    fades.fade(group, 'glass')
    const drawnFrom = (x: number) => {
      camera.position.set(x, 0, 0)
      fades.tick(1)
      fades.leaveOutTiny(camera, 1000)
      fades.tick(1)
      return one.parent?.children
        .slice(3)
        .map((it) => (it instanceof Mesh || it instanceof LineSegments ? drawn(it) : 0))
    }
    const near = drawnFrom(5)
    const far = drawnFrom(200)
    expect(near?.slice(0, 2)).toEqual([ALL, ALL])
    expect(far?.slice(0, 2)).toEqual([2 * BOX, 2 * BOX])
    expect(far?.[2]).toBe(near?.[2])
  })
})

describe('the details of something long', () => {
  it('are left out at its far end, while those close by are drawn', () => {
    const material = new MeshStandardNodeMaterial()
    const library = new Proxy({} as Materials, { get: () => material })
    const at = (x: number): [number, number, number] => [x, 0, 0]
    // Two pipes as long as a store, side by side, each with a clip on every second metre.
    const clips = Array.from({ length: 30 }, (_, i) => 1 + 2 * i)
    const things = [0, 1].map((z) => {
      const parts = new Parts().add('steel', box(60, 0.1, 0.1), at(30))
      for (const x of clips) parts.add('blue', box(0.02, 0.02, 0.02), at(x))
      const object = parts.build(library)
      object.position.z = z
      mergePaint(object, library)
      return object
    })
    const [joined] = joinPaint(things, library)
    if (!joined) throw new Error('Nothing was joined')
    const { one, parts } = joined
    const group = new Group().add(...things, one)
    const fades = new Fades(() => true)
    fades.prepare(group)
    fades.join(one, parts)
    const camera = new PerspectiveCamera(40, 1.6)
    /** Where the clips are that are drawn, for each pipe. */
    const drawnFrom = (x: number): number[][] => {
      camera.position.set(x, 0, 0.5)
      for (let i = 0; i < 2; i++) {
        fades.leaveOutTiny(camera, 1000)
        fades.tick(1)
      }
      const { index, drawRange, attributes } = one.geometry
      const drawn = [...(index?.array ?? [])].slice(0, drawRange.count)
      return [0, 1].map((z) => {
        const own = drawn.filter((corner) => {
          const [side, along] = [
            attributes['position']?.getZ(corner),
            attributes['position']?.getX(corner),
          ]
          return Math.abs((side ?? 9) - z) < 0.02 && (along ?? 0) > 0.5 && (along ?? 60) < 59.5
        })
        return [
          ...new Set(own.map((corner) => Math.round(attributes['position']?.getX(corner) ?? 0))),
        ]
      })
    }
    fades.tick(1)
    for (const [x, isNear] of [
      [0, (clip: number) => clip < 20],
      [60, (clip: number) => clip > 40],
    ] as const) {
      const [first = [], second = []] = drawnFrom(x)
      expect(second).toEqual(first)
      expect(first.length).toBeGreaterThan(3)
      expect(first.length).toBeLessThan(clips.length / 2)
      expect(first.every(isNear)).toBe(true)
    }
    fades.forget(group)
  })
})

describe('what is too small to be seen', () => {
  const HEIGHT = 1000
  const camera = new PerspectiveCamera(40, 1.6)
  const RADIUS = 0.1

  /** The camera, from where a ball looks so many pixels large from its middle to its edge. */
  const seenAs = (pixels: number) => {
    const focal = HEIGHT / (2 * Math.tan((camera.fov * Math.PI) / 360))
    camera.position.set(3, 0, RADIUS + (RADIUS * focal) / pixels)
    return camera
  }
  function ball() {
    const group = new Group()
    // Its place in the building counts, and not only that in its group.
    group.position.set(3, 0, 0)
    const solid = new Mesh(cylinder(RADIUS, 0.0001, 64), new MeshStandardNodeMaterial())
    group.add(solid)
    const fades = new Fades(() => true)
    const isSeen = (pixels: number) => {
      fades.leaveOutTiny(seenAs(pixels), HEIGHT)
      return solid.children.some(({ visible }) => visible)
    }
    return { group, solid, fades, isSeen }
  }

  it('goes below 2.5 pixels, and comes back from 3.5', () => {
    expect([TINY_BELOW, SEEN_FROM]).toEqual([2.5, 3.5])
    const { group, fades, isSeen } = ball()
    fades.set(group, 'glass')
    expect([20, 3, 2.6].map(isSeen)).toEqual([true, true, true])
    expect([2.4, 1].map(isSeen)).toEqual([false, false])
    // Between the two it stays as it was, so that it does not blink.
    expect([2.6, 3.4].map(isSeen)).toEqual([false, false])
    expect([3.6, 2.6].map(isSeen)).toEqual([true, true])
  })

  it('goes too when it is solid and drawn by itself, and still throws its shadow', () => {
    expect([TINY_ALONE_BELOW, ALONE_SEEN_FROM]).toEqual([5, 6])
    const { group, solid, fades, isSeen } = ball()
    fades.set(group, 'solid')
    const isThere = (pixels: number) => {
      isSeen(pixels)
      return solid.layers.isEnabled(0)
    }
    expect([20, 6.4, 5.1].map(isThere)).toEqual([true, true, true])
    expect([4.9, 5.9].map(isThere)).toEqual([false, false])
    expect(solid.layers.isEnabled(SHADOW_ONLY)).toBe(true)
    expect([6.1, 5.1].map(isThere)).toEqual([true, true])
    // In a film, which can have many more pixels, all of it stays.
    expect(isThere(0.5)).toBe(false)
    fades.leaveOutTiny(seenAs(0.5), HEIGHT, true)
    expect(solid.layers.isEnabled(0)).toBe(true)
    // And it is there when it turns to glass and the camera is close.
    isThere(0.5)
    fades.set(group, 'glass')
    expect(isSeen(20)).toBe(true)
  })

  it.each([
    ['is marked, such as the sign that goods are too warm', { seenFromAfar: true }],
    ['is a lamp', { signal: new Color() }],
  ])('stays until 1.5 pixels when it %s', (_, marks) => {
    expect([TINY_SOLID_BELOW, SOLID_SEEN_FROM]).toEqual([1.5, 2])
    const { group, solid, fades, isSeen } = ball()
    Object.assign(solid.userData, marks)
    fades.set(group, 'solid')
    const isThere = (pixels: number) => {
      isSeen(pixels)
      return solid.layers.isEnabled(0)
    }
    expect([20, 1.6, 1.4, 1.9, 2.1].map(isThere)).toEqual([true, true, false, false, true])
  })
})

describe('merging the plain colours of a machine', () => {
  const material = new MeshStandardNodeMaterial()
  const library = new Proxy({} as Materials, { get: () => material })
  const meshesIn = (object: Object3D) => {
    const found: Mesh[] = []
    object.traverse((it) => {
      if (it instanceof Mesh) found.push(it as Mesh)
    })
    return found
  }
  /** Each corner in the building with the number of its paint, in any order. */
  const corners = (object: Object3D) => {
    object.updateWorldMatrix(true, true)
    return meshesIn(object)
      .flatMap((mesh) => {
        const { position, paint } = mesh.geometry.attributes
        return Array.from({ length: position?.count ?? 0 }, (_, i) => {
          const at = new Vector3()
            .fromBufferAttribute(position as NonNullable<typeof position>, i)
            .applyMatrix4(mesh.matrixWorld)
          const index = paint ? paint.getX(i) : paintOf(mesh.name)?.index
          return [...at.toArray().map((it) => it.toFixed(4)), String(index)].join(' ')
        })
      })
      .sort()
  }

  /** A machine that is turned in its room, with a part that is moved, turned and scaled in it. */
  function machine() {
    const thing = new Parts()
      .add('steel', box(1, 1, 1))
      .add('blue', box(0.2, 0.3, 0.4), [1, 0, 0])
      .add('oak', box(1, 1, 1))
      .build(library)
    thing.position.set(5, 1, -3)
    thing.rotation.y = 0.7
    const part = new Group().add(
      new Parts()
        .add('steel', box(1, 2, 3))
        .add('cutCopper', box(1, 1, 1))
        .build(library),
    )
    part.position.set(0, 2, 0)
    part.rotation.x = 0.4
    part.scale.setScalar(0.5)
    const wheel = new Parts()
      .add('steel', box(0.1, 0.1, 0.1))
      .add('red', box(0.1, 0.2, 0.1))
      .build(library)
    wheel.name = 'wheel'
    wheel.position.set(0, 0, 1)
    keepApart(wheel)
    part.add(wheel)
    thing.add(part)
    return { thing, wheel }
  }

  it('leaves every corner where it was, with its own paint', () => {
    const { thing } = machine()
    const before = corners(thing)
    mergePaint(thing, library)
    expect(corners(thing)).toEqual(before)
    // The two blocks of steel and the blue one are one mesh now, and wood is more than a colour.
    const own = thing.children.filter((it) => it instanceof Mesh).map(({ name }) => name)
    expect(own.sort()).toEqual(['oak', 'painted'])
  })

  it('makes one mesh of what is simple in many kinds of pieces, and repeats the rest', () => {
    const pieces = new Pieces()
    for (const kind of ['shelf', 'rack']) {
      const make = (parts: Parts) => {
        parts
          .add('oak', box(1, 1, 1))
          .add('steel', box(1, 1, 1))
          .add('red', sphere(1, 60))
      }
      for (const x of [0, 3, 6]) pieces.add({ kind, make }, [x, 0, 0])
    }
    const group = pieces.build(library)
    const repeats = group.children.filter((it) => it instanceof InstancedMesh)
    // Steel and red are both plain, so they stay together.
    expect(repeats.map(({ name }) => name)).toEqual(['steel', 'red', 'steel', 'red'])
    const others = group.children.filter(
      (it): it is Mesh => it instanceof Mesh && !(it instanceof InstancedMesh),
    )
    expect(others.map(({ name }) => name)).toEqual(['oak'])
    expect(others[0]?.geometry.index?.count).toBe(6 * 36)
    expect(new Box3().setFromObject(others[0] ?? group).max.x).toBeCloseTo(6.5)
    // Its many edges do not shine when it turns to glass.
    const fades = new Fades(() => false)
    fades.prepare(group)
    expect(others[0]?.children.some((it) => it instanceof LineSegments)).toBe(false)
  })

  it('makes one mesh of all plain colours of a piece that repeats, in the same places', () => {
    const piece = (kind: string) => ({
      kind,
      make: (parts: Parts) => {
        parts
          .add('steel', box(1, 1, 1))
          .add('red', sphere(1, 60))
          .add('oak', sphere(1, 60))
      },
    })
    const pieces = new Pieces()
    for (const x of [0, 3, 6]) pieces.add(piece('chair'), [x, 0, 0])
    for (const x of [0, 3, 6, 9]) pieces.add(piece('table'), [x, 0, 5])
    const group = pieces.build(library)
    expect(group.children).toHaveLength(6)
    mergePaint(group, library)
    const painted = group.children.flatMap((it) =>
      it.name === 'painted' && it instanceof InstancedMesh ? [it as InstancedMesh] : [],
    )
    expect(group.children).toHaveLength(4)
    expect(painted.map(({ count }) => count).sort()).toEqual([3, 4])
    const place = new Matrix4()
    const places = painted.map((mesh) =>
      Array.from({ length: mesh.count }, (_, i) => {
        mesh.getMatrixAt(i, place)
        return new Vector3().setFromMatrixPosition(place).toArray()
      }),
    )
    expect(places.toSorted((a, b) => a.length - b.length)[0]).toEqual([
      [0, 0, 0],
      [3, 0, 0],
      [6, 0, 0],
    ])
  })

  it('keeps apart what moves by itself', () => {
    const { thing, wheel } = machine()
    mergePaint(thing, library)
    expect(wheel.parent).not.toBeNull()
    expect(meshesIn(wheel).map(({ name }) => name)).toEqual(['painted'])
    const [still, before] = [thing.children.filter((it) => it instanceof Mesh), corners(wheel)]
    const places = () => {
      thing.updateWorldMatrix(true, true)
      return still.map((it) => it.matrixWorld.toArray())
    }
    const stood = places()
    wheel.rotation.z = 1
    expect(corners(wheel)).not.toEqual(before)
    expect(places()).toEqual(stood)
  })
})
