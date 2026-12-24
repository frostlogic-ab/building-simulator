import { Color, Group, HemisphereLight, type Scene, SpotLight } from 'three/webgpu'
import { lengthOf, type Point, roundCorners, slice } from '../polyline'
import { box, cylinder, QUARTER, roundedBox, Shapes, torus } from './geometry'
import type { Materials } from './materials'
import { bendRadius, type Pipe, RACK_HEIGHT, ROOM } from './pipes'
import { tube } from './tube'

const WALL = 0.3
const WINDOW = { bottom: 2.45, top: 3.65, back: 0.5, front: 4.1 }
const LAMPS = { x: [-5, 0, 5], y: 3.95, z: 1.7 }

export function createRoom(materials: Materials): Group {
  const { left, right, back, front, height } = ROOM
  const width = right - left
  const depth = front - back
  const middleX = (left + right) / 2
  const middleZ = (back + front) / 2
  const shapes = new Shapes()

  shapes.add(box(width, WALL, depth), 'floor', [middleX, -WALL / 2, middleZ])
  shapes.add(box(width, WALL, depth), 'concrete', [middleX, height + WALL / 2, middleZ])
  shapes.add(box(width, height, WALL), 'brick', [middleX, height / 2, back - WALL / 2])
  shapes.add(box(width, height, WALL), 'concrete', [middleX, height / 2, front + WALL / 2])
  shapes.add(box(WALL, height, depth), 'concrete', [right + WALL / 2, height / 2, middleZ])

  // The left wall has a window high up, with dusk outside
  const wall = (y0: number, y1: number, z0: number, z1: number) =>
    shapes.add(box(WALL, y1 - y0, z1 - z0), 'concrete', [
      left - WALL / 2,
      (y0 + y1) / 2,
      (z0 + z1) / 2,
    ])
  wall(0, WINDOW.bottom, back, front)
  wall(WINDOW.top, height, back, front)
  wall(WINDOW.bottom, WINDOW.top, back, WINDOW.back)
  wall(WINDOW.bottom, WINDOW.top, WINDOW.front, front)
  const windowY = (WINDOW.bottom + WINDOW.top) / 2
  const windowZ = (WINDOW.back + WINDOW.front) / 2
  const panes = 4
  for (let i = 0; i <= panes; i++) {
    const z = WINDOW.back + ((WINDOW.front - WINDOW.back) * i) / panes
    shapes.add(box(0.07, WINDOW.top - WINDOW.bottom, 0.06), 'frame', [left - 0.12, windowY, z])
  }
  for (const y of [WINDOW.bottom, WINDOW.top]) {
    shapes.add(box(0.07, 0.06, WINDOW.front - WINDOW.back), 'frame', [left - 0.12, y, windowZ])
  }
  shapes.add(box(0.02, 3, 6), 'dusk', [left - 1.2, windowY, windowZ])

  // Skirting
  shapes.add(box(width, 0.12, 0.02), 'dark', [middleX, 0.06, back + 0.01])
  shapes.add(box(0.02, 0.12, depth), 'dark', [right - 0.01, 0.06, middleZ])
  shapes.add(box(0.02, 0.12, depth), 'dark', [left + 0.01, 0.06, middleZ])

  // Floor drain in front of the equipment
  shapes.add(box(width - 1.2, 0.006, 0.2), 'black', [middleX, 0.001, -0.75])
  for (let x = left + 0.65; x < right - 0.6; x += 0.06) {
    shapes.add(box(0.022, 0.012, 0.2), 'galvanised', [x, 0.004, -0.75])
  }

  // Beams, pipe rack, cable tray and lamps under the ceiling
  for (const x of [-5.3, -1.75, 1.75, 5.3]) {
    shapes.add(box(0.2, 0.22, depth), 'concrete', [x, height - 0.11, middleZ])
    shapes.add(box(0.05, 0.05, 2.2), 'galvanised', [x, RACK_HEIGHT - 0.13, -1.19])
    const drop = height - 0.2 - (RACK_HEIGHT - 0.15)
    for (const z of [-2.22, -0.16]) {
      shapes.add(cylinder(0.008, drop, 8), 'steel', [x, RACK_HEIGHT - 0.15 + drop / 2, z])
    }
  }
  shapes.add(box(width, 0.015, 0.34), 'galvanised', [middleX, 3.5, 0.45])
  for (const z of [0.28, 0.62])
    shapes.add(box(width, 0.07, 0.012), 'galvanised', [middleX, 3.53, z])
  for (let i = 0; i < 7; i++) {
    const at: Point = [middleX, 3.525, 0.32 + i * 0.043]
    shapes.add(cylinder(0.014, width, 8), 'black', at, [0, 0, QUARTER])
  }
  for (const x of LAMPS.x) {
    shapes.add(roundedBox(2.5, 0.07, 0.24, 0.02), 'white', [x, LAMPS.y + 0.05, LAMPS.z])
    shapes.add(box(2.4, 0.012, 0.18), 'lamp', [x, LAMPS.y, LAMPS.z])
  }
  return shapes.build(materials)
}

/** The pipes themselves, with glass and brass rings where they are cut open. */
export function createPipeBodies(pipes: readonly Pipe[], materials: Materials): Group {
  const shapes = new Shapes()
  const origin: Point = [0, 0, 0]
  for (const pipe of pipes) {
    const line = roundCorners(pipe.route, bendRadius(pipe))
    const length = lengthOf(line)
    const segments = pipe.radius > 0.045 ? 28 : 16
    const body = (from: number, to: number) =>
      shapes.add(tube(slice(line, from, to), pipe.radius, segments), pipe.finish, origin)
    if (!pipe.cutOpen) {
      body(0, length)
      continue
    }
    const [from, to] = pipe.cutOpen
    body(0, from)
    body(to, length)
    shapes.add(tube(slice(line, from, to), pipe.radius * 1.2, segments), 'glass', origin)
    for (const end of [from, to]) {
      const ring = slice(line, end - 0.03, end + 0.03)
      shapes.add(tube(ring, pipe.radius * 1.45, segments), 'brass', origin)
      // The cut-open pieces all run along x.
      for (const face of [ring.at(0), ring.at(-1)]) {
        if (!face) continue
        const rim = torus(pipe.radius * 1.24, pipe.radius * 0.22)
        shapes.add(rim, 'brass', face, [0, QUARTER, 0])
      }
    }
  }
  return shapes.build(materials)
}

/** Warm lamps over the equipment, cold dusk through the window, and a trace of blue everywhere. */
export function createLights(scene: Scene): void {
  scene.add(new HemisphereLight(0x6f9ad8, 0x16202e, 0.5))
  const lamps = LAMPS.x.map((x) => {
    const lamp = new SpotLight(new Color(0xffdcb4), 80, 0, 1.12, 0.7, 2)
    lamp.position.set(x, LAMPS.y - 0.05, LAMPS.z)
    lamp.target.position.set(x, 0.6, -2.9)
    return lamp
  })
  const dusk = new SpotLight(new Color(0x7ea6f0), 2600, 0, 0.32, 0.4, 2)
  dusk.position.set(-14, 7, 3.7)
  dusk.target.position.set(-3.25, 0, 1.2)

  for (const light of [...lamps, dusk]) {
    light.castShadow = true
    light.shadow.mapSize.set(2048, 2048)
    light.shadow.camera.near = 0.3
    light.shadow.camera.far = 20
    light.shadow.bias = -0.0004
    light.shadow.normalBias = 0.02
    light.shadow.radius = 3
    // Nothing that casts a visible shadow moves, so each shadow is drawn once.
    light.shadow.autoUpdate = false
    light.shadow.needsUpdate = true
    scene.add(light, light.target)
  }
}
