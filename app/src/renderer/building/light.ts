import type { Equipment, Room } from '../../shared/api'
import { isLighting, isSockets, powerInto } from '../equipment/electricity'
import { typeIn } from '../equipment/type'
import type { Building } from '../state/building'
import { isRoomInUse } from './conditions'
import { FURNITURE_SETS } from './rooms'

const clamp01 = (value: number) => Math.min(1, Math.max(0, value))

/** The part of the lighting and equipment together that is lighting, as in the core. */
const LIGHTING = 0.5

/** What gives light in a room, each from 0 to 1. */
export interface RoomLight {
  lamps: number
  screens: number
}

/**
 * How strongly the lamps and the screens of a room shine. The lamps follow the power that the core
 * has calculated for them. In a building where nothing brings electricity to them, the hours of the
 * room decide. So they do in a room whose lamps nobody has described, while there is power in it. The
 * screens and what cooks are on in the hours of the room, as long as its sockets have power.
 */
export function lightIn(building: Building, room: Room): RoomLight {
  const { model, electricity, withoutPower, time } = building
  const isAlwaysLit = FURNITURE_SETS[room.use ?? '']?.isAlwaysLit ?? false
  const usual = isAlwaysLit || isRoomInUse(room, time) ? 1 : 0
  if (electricity.size === 0) return { lamps: usual, screens: usual }
  const here = model.equipment.filter((it) => it.room === room.id)
  const lighting = here.filter(({ type }) => isLighting(typeIn(model, type)))
  const sockets = here.filter(({ type }) => isSockets(typeIn(model, type)))
  const isSupplied = (equipment: readonly Equipment[]) =>
    equipment.length === 0 || equipment.some(({ id }) => !withoutPower.has(id))
  const needPower = (equipment: readonly Equipment[]) =>
    equipment.filter(({ type }) => typeIn(model, type)?.power != null)
  const near = needPower(here)
  // What else is in the room tells whether it has power, or else all of the building does.
  const hasPower = isSupplied(near.length > 0 ? near : needPower(model.equipment))
  return {
    lamps: lighting.length > 0 ? lampsWith(room, sum(lighting, building)) : hasPower ? usual : 0,
    screens: (sockets.length > 0 ? isSupplied(sockets) : hasPower) ? usual : 0,
  }
}

const sum = (equipment: readonly Equipment[], building: Building): number =>
  equipment.reduce((total, { id }) => total + powerInto(building, id), 0)

/** The light from so many kW. It is all of it at the power that the room has while it is in use. */
function lampsWith({ settings, size }: Room, power: number): number {
  const watts = settings['lighting-and-equipment-in-use']?.value
  const area = size.width_m * size.depth_m
  const all = typeof watts === 'number' ? (watts * area * LIGHTING) / 1000 : 0
  if (all <= 0) return power > 0 ? 1 : 0
  // The cable takes a little of it, so that it is never quite the same.
  return Math.round(clamp01(power / all) * 100) / 100
}

/** The same for one piece of equipment that lights the room it is in. */
export function lampsAt(building: Building, equipment: string): number {
  const { model } = building
  const id = model.equipment.find((it) => it.id === equipment)?.room
  const room = model.rooms.find((it) => it.id === id)
  return room ? lightIn(building, room).lamps : 0
}
