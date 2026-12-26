import { Color, Mesh } from 'three/webgpu'
import { box, cylinder, Parts, roundedBox, sphere } from '../../scene/geometry'
import type { MakePart, Status } from './part'
import { ALONG_Z } from './shapes'

/** The colours of the lamp, as in the 3D design. */
const LAMP: Record<Status, { colour: number; seen: string }> = {
  running: { colour: 0x35ff8a, seen: 'lamp green: running' },
  stopped: { colour: 0xffb020, seen: 'lamp yellow: stopped' },
  frost: { colour: 0xff3b30, seen: 'lamp red: stopped to protect the coil from frost' },
  dead: { colour: 0x101010, seen: 'lamp dark: no power' },
}

const [WIDTH, HEIGHT, DEPTH] = [0.3, 0.38, 0.09]

/** The box with the controller of the equipment, its screen, its switch and its lamp. */
export const makeController: MakePart = (_request, materials) => {
  const still = new Parts()
  const front = DEPTH / 2
  still.add('casing', roundedBox(WIDTH, HEIGHT, DEPTH - 0.012, 0.012), [0, 0, -0.008])
  // The door, with a joint around it
  still.add('dark', box(WIDTH - 0.012, HEIGHT - 0.012, 0.006), [0, 0, front - 0.014])
  still.add('casing', roundedBox(WIDTH, HEIGHT, 0.016, 0.007), [0, 0, front - 0.006])
  still.add('black', cylinder(0.009, 0.005, 20), [WIDTH * 0.42, 0, front + 0.003], ALONG_Z)

  const [screen, above] = [0.19, HEIGHT * 0.17]
  still.add('black', roundedBox(screen + 0.024, 0.14, 0.008, 0.004), [0, above, front + 0.004])
  still.add('screen', box(screen, 0.116, 0.002), [0, above, front + 0.0085])
  // What is on the screen: a heading, a drawing of the unit and three lines
  const on = front + 0.0098
  still.add('dark', box(screen, 0.016, 0.0006), [0, above + 0.05, on])
  still.add('blue', box(0.08, 0.05, 0.0006), [-0.045, above + 0.004, on])
  still.add('white', box(0.074, 0.002, 0.0006), [-0.045, above + 0.004, on + 0.0005])
  still.add('white', cylinder(0.014, 0.0006, 24), [-0.03, above + 0.004, on + 0.0006], ALONG_Z)
  for (const [i, wide] of [0.062, 0.05, 0.056].entries()) {
    still.add('dark', box(wide, 0.006, 0.0006), [0.022 + wide / 2, above + 0.022 - i * 0.018, on])
  }
  still.add('dark', box(0.15, 0.003, 0.0006), [0, above - 0.04, on])

  // The main switch: red on yellow, so that everyone finds it
  const [left, low] = [-WIDTH * 0.25, -HEIGHT * 0.24]
  still.add('brass', roundedBox(0.062, 0.062, 0.004, 0.0015), [left, low, front + 0.004])
  still.add('red', cylinder(0.023, 0.012, 32), [left, low, front + 0.01], ALONG_Z)
  still.add('red', roundedBox(0.012, 0.044, 0.014, 0.004), [left, low, front + 0.02])

  const right = WIDTH * 0.22
  still.add('steel', cylinder(0.0195, 0.007, 32), [right, low, front + 0.004], ALONG_Z)
  // The cables, which go into the unit behind it
  for (const x of [-0.08, -0.03, 0.02, 0.07]) {
    still.add('black', cylinder(0.009, 0.022, 6), [x, -HEIGHT / 2 - 0.008, -0.01])
    still.add('black', cylinder(0.0045, 0.04, 10), [x, -HEIGHT / 2 - 0.03, -0.01])
  }

  const object = still.build(materials)
  const lamp = new Mesh(sphere(0.0155, 20), materials.signal)
  lamp.name = 'lamp'
  lamp.scale.z = 0.7
  lamp.position.set(right, low, front + 0.007)
  object.add(lamp)
  let shown: Status = 'stopped'
  const light = (status: Status) => {
    shown = status
    lamp.userData['signal'] = COLOURS[status]
  }
  light(shown)
  return {
    object,
    extent: { length: WIDTH, height: HEIGHT, width: DEPTH },
    longerBy: 0,
    ports: {},
    show: ({ status }) => {
      light(status)
    },
    get seen() {
      return LAMP[shown].seen
    },
  }
}

const COLOURS: Record<Status, Color> = {
  running: new Color(LAMP.running.colour),
  stopped: new Color(LAMP.stopped.colour),
  frost: new Color(LAMP.frost.colour),
  dead: new Color(LAMP.dead.colour),
}
