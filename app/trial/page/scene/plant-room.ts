import { Color, PMREMGenerator, Scene, Vector3, type WebGPURenderer } from 'three/webgpu'
import { uniform } from 'three/tsl'
import { createEquipment } from './equipment'
import { createFlows } from './flows'
import { createMaterials } from './materials'
import { PIPES } from './pipes'
import { createLights, createPipeBodies, createRoom } from './room'

export interface PlantRoom {
  scene: Scene
  /** Puts everything that moves where it is after `seconds`. */
  setTime: (seconds: number) => void
}

export async function createPlantRoom(renderer: WebGPURenderer): Promise<PlantRoom> {
  const materials = await createMaterials()
  const time = uniform(0)
  const equipment = createEquipment(materials)
  const scene = new Scene()
  scene.background = new Color(0x04070c)
  scene.add(
    createRoom(materials),
    createPipeBodies(PIPES, materials),
    createFlows(PIPES, time),
    equipment.group,
  )
  createLights(scene)
  scene.environmentIntensity = 1.35
  captureIndirectLight(renderer, scene)
  return {
    scene,
    setTime: (seconds) => {
      time.value = seconds
      for (const part of equipment.moving) part.turn(seconds)
    },
  }
}

/**
 * Light that has bounced off the walls, the floor and the equipment: a picture of the lit room in
 * all directions, used as light on everything in it. The second picture is taken in the light of
 * the first, which adds a second bounce.
 */
function captureIndirectLight(renderer: WebGPURenderer, scene: Scene): void {
  const generator = new PMREMGenerator(renderer)
  const position = new Vector3(0, 1.9, 0.6)
  for (let bounce = 0; bounce < 2; bounce++) {
    scene.environment = generator.fromScene(scene, 0, 0.1, 40, { position }).texture
  }
  generator.dispose()
}
