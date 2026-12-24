import { CapsuleGeometry } from 'three/webgpu'
import { cylinder, type Piece, roundedBox, sphere } from '../scene/geometry'
import type { MaterialName } from '../scene/materials'
import { type Add, pieceOf, type Spot } from './furniture'

export type Pose = 'desk' | 'sofa' | 'standing'

export interface Seat extends Spot {
  pose: Pose
}

const LOOKS: readonly { top: MaterialName; legs: MaterialName; hair: MaterialName }[] = [
  { top: 'navy', legs: 'dark', hair: 'brownHair' },
  { top: 'rust', legs: 'navy', hair: 'fairHair' },
  { top: 'cream', legs: 'felt', hair: 'brownHair' },
  { top: 'sage', legs: 'dark', hair: 'fairHair' },
  { top: 'dark', legs: 'felt', hair: 'brownHair' },
]

const capsule = (radius: number, length: number) => new CapsuleGeometry(radius, length, 5, 12)

const HIPS: Record<Pose, number> = { desk: 0.52, sofa: 0.44, standing: 0.88 }

/** One person, from the 3D design. `index` chooses the clothes. */
export function person(pose: Pose, index: number): Piece {
  const look = index % LOOKS.length
  return pieceOf(`${pose} ${String(look)}`, (add) => {
    addPerson(add, pose, look)
  })
}

function addPerson(add: Add, pose: Pose, look: number): void {
  const { top, legs, hair } = LOOKS[look] ??
    LOOKS[0] ?? { top: 'navy', legs: 'dark', hair: 'brownHair' }
  const hips = HIPS[pose]
  const isSitting = pose !== 'standing'
  add(
    top,
    capsule(0.145, 0.32).scale(1.22, 1, 0.82),
    [0, hips + 0.3, 0],
    [isSitting ? 0.06 : 0, 0, 0],
  )
  add('skin', sphere(0.105, 16).scale(0.9, 1.12, 1), [0, hips + 0.76, 0.02])
  add(hair, sphere(0.112, 16).scale(0.93, 0.95, 1), [0, hips + 0.795, -0.012], [-0.25, 0, 0])
  add('skin', cylinder(0.045, 0.12, 10), [0, hips + 0.62, 0])
  for (const s of [-1, 1]) {
    if (isSitting) {
      add(legs, capsule(0.075, 0.34), [s * 0.1, hips + 0.02, 0.22], [Math.PI / 2, 0, 0])
      add(legs, capsule(0.055, 0.34), [s * 0.1, hips - 0.24, 0.43], [0.08, 0, 0])
      add('black', roundedBox(0.09, 0.07, 0.24, 0.03), [s * 0.1, 0.04, 0.5])
      add(top, capsule(0.045, 0.22), [s * 0.21, hips + 0.36, 0.05], [-0.45, 0, 0])
      add(top, capsule(0.038, 0.2), [s * 0.18, hips + 0.25, 0.24], [1.35, 0, -s * 0.25])
      add('skin', sphere(0.042, 8), [s * 0.14, hips + 0.27, 0.39])
    } else {
      add(legs, capsule(0.078, 0.66), [s * 0.09, 0.46, 0])
      add('black', roundedBox(0.1, 0.08, 0.26, 0.03), [s * 0.09, 0.04, 0.04])
      add(top, capsule(0.046, 0.26), [s * 0.225, hips + 0.34, 0], [0.05, 0, s * 0.12])
      add(top, capsule(0.038, 0.24), [s * 0.24, hips + 0.09, 0.07], [-0.5, 0, 0])
      add('skin', sphere(0.042, 8), [s * 0.24, hips - 0.05, 0.15])
    }
  }
}
