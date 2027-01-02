import { Pace } from '../ui/dom'
import { Color } from 'three/webgpu'
import type { EquipmentView } from '../equipment/equipment-view'
import { coolingOf } from '../equipment/cooling'
import { tapWaterOf } from '../equipment/tap-water'
import type { Stage } from '../scene/stage'
import type { Building } from '../state/building'
import type { Store } from '../state/store'
import { formatNumber } from '../ui/format'
import { equipmentIn, type SystemId } from '../ui/systems'
import { spillNow, spillStreams } from './cold-air'
import { StreamDrawing } from './drawing'
import {
  colourAt,
  lookOfRefrigerant,
  passingIn,
  placeAt,
  REFRIGERANT,
  refrigerantIn,
  stateOf,
} from './refrigerant'
import { PULSES } from './scales'
import {
  colourFalling,
  colourRising,
  colourSinking,
  colourStream,
  flowOf,
  lookOf,
  lookOfPower,
  lookOfRising,
  lookOfSinking,
  type Stream,
  streamsOf,
  velocityOf,
} from './streams'

/** What is left of the movement when the user wants less of it. From the 3D design. */
const LESS_MOTION = 0.35

/** How much is left of the other streams while the user points at a part. */
const BESIDE_POINTED = 0.15

/** The room that a stream heats or cools, from above or from below. */
const heatedBy = ({ risesIn, fallsIn, sinksIn }: Stream): string | undefined =>
  risesIn ?? fallsIn ?? sinksIn

/** The flows that are in a stream. Several share the long pipes to the cabinets of a store. */
const flowsIn = ({ flow, medium, mixedWith }: Stream): readonly string[] =>
  medium === 'refrigerant' && mixedWith ? [flow, ...mixedWith] : [flow]

/** How a stream should look, by what the core has sent last. */
interface Wanted {
  speed: number
  strength: number
  readonly start: Color
  readonly end: Color
  /** Whether the core has said anything of it. */
  isThere: boolean
  /** Whether it has a colour of its own. That of electricity never changes. */
  hasColour: boolean
}

/** A stream with what is shown of it now. It follows the state within a moment. */
interface Moving {
  stream: Stream
  travel: number
  speed: number
  strength: number
  level: number
  start: Color
  end: Color
  isNew: boolean
  readonly wanted: Wanted
  /** Whether it belongs to what the user looks at. */
  isChosen: boolean
}

/** A flow in words. A part has the medium at the end of its id, where there is only one. */
const nameOf = (flow: string, medium: string): string =>
  flow
    .split('/')
    .filter((it) => it !== medium)
    .join(' ')
    .replaceAll('-', ' ')

/** Keeps the streams of air, water and electricity on the stage as the core has calculated them. */
export class FlowsView {
  /** Says in words what the streams show, for those who cannot see them. */
  readonly description = document.createElement('p')
  private readonly pace = new Pace()
  private readonly drawing: StreamDrawing
  private moving: Moving[] = []
  private system: SystemId = 'all'
  private selected: string | null = null
  private lit: ReadonlySet<string> | null = null
  private built: EquipmentView['installation']['connections']
  /** What the streams follow now. */
  private told: Building | undefined

  constructor(
    private readonly stage: Stage,
    private readonly equipment: EquipmentView,
    private readonly store: Store,
  ) {
    this.description.id = 'flows-in-3d'
    this.description.className = 'visually-hidden'
    this.drawing = new StreamDrawing(stage.depth)
    stage.onFrame((seconds) => {
      this.tick(seconds)
    })
    stage.onCut(() => {
      for (const it of this.moving) it.travel = 0
    })
  }

  /** Lays the streams again when the equipment has been built again. Call it after that. */
  update({ model }: Building): void {
    const { installation } = this.equipment
    const { connections } = installation
    if (!connections || connections === this.built) return
    this.built = connections
    const streams = [
      ...streamsOf(connections.ways, installation.waysThroughParts, model.rooms),
      ...spillStreams(installation.all, model),
    ]
    this.drawing.build(streams)
    const before = this.moving
    this.moving = streams.map((stream, i) => {
      const same = before[i]
      // A change of the building does not move anything. It goes on from where it was.
      if (same?.stream.flow === stream.flow) return { ...same, stream }
      return {
        stream,
        travel: 0,
        speed: 0,
        strength: 0,
        level: 0,
        // Only air and water get the colour of their temperature.
        start: new Color(PULSES),
        end: new Color(PULSES),
        isNew: true,
        isChosen: false,
        wanted: {
          speed: 0,
          strength: 0,
          start: new Color(),
          end: new Color(),
          isThere: false,
          hasColour: false,
        },
      }
    })
    this.choose()
    this.told = undefined
    this.tick(0)
    this.stage.addOver(this.drawing.object)
  }

  /** Shows the streams of the system, or of the equipment with the id `selected`. */
  show(system: SystemId, selected: string | null): void {
    this.system = system
    this.selected = selected
    this.choose()
  }

  /** Lets all streams fade but these flows. With `null` none does. */
  light(flows: ReadonlySet<string> | null): void {
    this.lit = flows
  }

  private choose(): void {
    const { selected, system } = this
    const { installation } = this.equipment
    const joined = selected === null ? [] : installation.connectedTo(selected)
    const names = new Set(joined.map(({ name }) => name))
    // The air that a machine takes in and blows out in the open has no duct that is drawn.
    for (const { id, from, to } of this.store.building?.model.connections ?? []) {
      if (selected !== null && (from.id === selected || to.id === selected)) names.add(id)
    }
    const isInSystem = this.shownIn(system)
    for (const it of this.moving) {
      // Either the id of a connection, or it begins with that of the equipment.
      const isJoined = flowsIn(it.stream).some((flow) => names.has(flow.split('/')[0] ?? ''))
      it.isChosen = selected === null ? isInSystem(it.stream) : isJoined
    }
  }

  /** Tells which streams a system shows. */
  private shownIn(system: SystemId): (stream: Stream) => boolean {
    const { building } = this.store
    if (system === 'all') return () => true
    const cooling = building && coolingOf(building.model)
    if (system === 'air') {
      // What rises from a radiator, or falls from a warm plate, belongs to the heating, and what a
      // cooler moves in its own room or outdoors to the cooling.
      return ({ flow, ...stream }) => {
        const [owner = '', part] = flow.split('/')
        const ofCooling = part === undefined ? cooling?.connections : cooling?.movesOwnAir
        return (
          stream.medium === 'air' &&
          heatedBy({ flow, ...stream }) === undefined &&
          ofCooling?.has(owner) !== true
        )
      }
    }
    if (system === 'cool') {
      return ({ flow, medium, ...stream }) => {
        const [owner = '', part] = flow.split('/')
        if (medium === 'refrigerant') return true
        if (!cooling || medium === 'electricity') return false
        if (part === undefined) return cooling.connections.has(owner)
        const isAir = medium === 'air' && stream.sinksIn === undefined
        return isAir ? cooling.movesOwnAir.has(owner) : cooling.equipment.has(owner)
      }
    }
    if (system === 'el') return (stream) => stream.medium === 'electricity'
    if (!building || (system !== 'heat' && system !== 'water')) return () => false
    const { connections } = tapWaterOf(building.model)
    const equipment = new Set(equipmentIn(building, system))
    return (stream) => {
      if (stream.medium === 'air' && heatedBy(stream) === undefined) return false
      const [owner = '', part] = stream.flow.split('/')
      if (stream.medium === 'refrigerant') return false
      if (part !== undefined) return equipment.has(owner)
      if (system === 'heat' && cooling?.connections.has(owner)) return false
      return connections.has(owner) === (system === 'water')
    }
  }

  private tick(seconds: number): void {
    const { building } = this.store
    if (!building) return
    const isMoving = this.equipment.isMoving
    const moved = isMoving ? seconds * (this.stage.lessMotion ? LESS_MOTION : 1) : 0
    const share = 1 - Math.exp(-seconds * 6)
    // A store has thousands of streams, and news only about 20 times a second.
    if (this.told !== building) this.follow(building)
    this.told = building
    this.drawing.seenFrom(...this.stage.sight)
    const { lit } = this
    this.moving.forEach((it, row) => {
      const { stream, wanted } = it
      const isLit = !lit || flowsIn(stream).some((id) => lit.has(id))
      const full = isLit ? 1 : BESIDE_POINTED
      const level = wanted.isThere && it.isChosen ? full : 0
      const near = it.isNew ? 1 : share
      it.speed += (wanted.speed - it.speed) * near
      it.strength += (wanted.strength - it.strength) * near
      it.level += (level - it.level) * near
      if (wanted.hasColour) {
        it.start.lerp(wanted.start, near)
        it.end.lerp(wanted.end, near)
      }
      if (wanted.isThere) it.isNew = false
      it.travel += it.speed * moved
      this.drawing.show(row, it)
    })
    this.drawing.update()
    if (this.pace.isDue(seconds)) this.describe(building, isMoving)
  }

  /** Works out how all streams should look from what the core has sent. */
  private follow(building: Building): void {
    const { flows, electricity, roomTemperatures } = building
    const refrigerant = refrigerantIn(building)
    for (const { stream, wanted } of this.moving) {
      const flow = stream.spills ? spillNow(stream, building) : flowOf(stream, flows)
      const heated = heatedBy(stream)
      const room = heated === undefined ? undefined : roomTemperatures.get(heated)
      const power = stream.medium === 'electricity' ? electricity.get(stream.flow) : undefined
      const passing =
        stream.medium === 'refrigerant'
          ? passingIn(refrigerant, stream.flow, stream.mixedWith)
          : undefined
      const { speed, strength } = power
        ? lookOfPower(power.power)
        : passing
          ? lookOfRefrigerant(passing.flow)
          : flow && room !== undefined
            ? (stream.sinksIn === undefined ? lookOfRising : lookOfSinking)(flow, room)
            : lookOf(stream, flow?.flow ?? 0)
      wanted.speed = speed
      wanted.strength = strength
      wanted.isThere = (flow ?? power ?? passing) !== undefined
      wanted.hasColour = (flow ?? passing) !== undefined
      if (flow) {
        if (room !== undefined) {
          const colour =
            stream.sinksIn !== undefined
              ? colourSinking
              : stream.fallsIn === undefined
                ? colourRising
                : colourFalling
          colour(flow, room, wanted.start, wanted.end)
        } else colourStream(stream, flow, flows, wanted.start, wanted.end)
      }
      if (passing) {
        const [from, to] = stream.done ?? [0, 1]
        colourAt(passing, from, wanted.start)
        colourAt(passing, to, wanted.end)
      }
    }
  }

  /** With `isMoving` false, time stands still, and so does what flows. */
  private describe(building: Building, isMoving: boolean): void {
    const { flows, electricity } = building
    const refrigerant = refrigerantIn(building)
    // A flow can have many streams, as in a radiator. The first one starts where the flow does.
    const told = new Set<string>()
    const chosen = this.moving.filter(({ isChosen, stream }) => {
      const { flow } = stream
      // Nothing is in equipment that is not connected.
      if (![flows, electricity, refrigerant].some((it) => it.has(flow))) return false
      const ofRoom = heatedBy(stream) ?? stream.spills?.room
      const key = ofRoom === undefined ? flow : `${flow} air`
      const isNew = isChosen && !told.has(key)
      if (isNew) told.add(key)
      return isNew
    })
    const streams = chosen
      .filter(({ stream }) => stream.isFull)
      .map(({ stream: { flow, medium }, start, speed, strength }) => {
        if (medium === 'electricity') {
          const power = electricity.get(flow)?.power ?? 0
          if (strength < 0.01) return `${nameOf(flow, medium)}: dark, no power.`
          const moves = !isMoving ? 'standing still' : speed < 0 ? 'moving backwards' : 'moving'
          return `${nameOf(flow, medium)}: pulses ${moves}, ${formatNumber(Math.abs(power), 2)} kW.`
        }
        const passing = refrigerant.get(flow)
        if (medium === 'refrigerant' && passing) {
          const { temperature, ...place } = placeAt(passing, 1)
          const { name, colour } = REFRIGERANT[stateOf({ ...place, temperature })]
          const moves = isMoving && strength > 0.01 ? 'moving' : 'standing still'
          const last = `${name.toLowerCase()} at ${formatNumber(temperature)} °C`
          return `${nameOf(flow, medium)}: ${last}, ${moves}, #${colour.getHexString()}.`
        }
        if (medium === 'refrigerant') return ''
        const celsius = formatNumber(flows.get(flow)?.start ?? 0)
        const colour = `#${start.getHexString()}`
        const moves =
          isMoving && strength > 0.01
            ? `moving at ${velocityOf(medium, speed).toFixed(1)} m/s`
            : 'standing still'
        return `${nameOf(flow, medium)}: ${medium} at ${celsius} °C, ${moves}, ${colour}.`
      })
      .concat(
        chosen
          .filter(({ stream, strength }) => heatedBy(stream) !== undefined && strength > 0.01)
          .map(({ stream: { flow, fallsIn, sinksIn } }) => {
            const name = nameOf(flow, 'water')
            if (sinksIn !== undefined) return `Cold air sinks from ${name}.`
            return fallsIn === undefined
              ? `Warm air rises from ${name}.`
              : `Heat falls from ${name} towards the floor.`
          }),
      )
      .concat(
        chosen
          .filter(({ stream, strength }) => stream.spills && strength > 0.01)
          .map(({ stream }) => {
            const litres = formatNumber(spillNow(stream, building)?.flow ?? 0, 0)
            const [owner = ''] = stream.flow.split('/')
            return `Cold air falls out of ${nameOf(owner, 'air')}, ${litres} l/s.`
          }),
      )
      .join(' ')
    const text = streams && !isMoving ? `Time stands still. ${streams}` : streams
    if (this.description.textContent !== text) this.description.textContent = text
  }
}
