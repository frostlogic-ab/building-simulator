import type { End, Equipment, PortPoints, ProtocolName, Value } from '../../shared/api'
import { inLibrary } from '../equipment/library'
import { isConnectedTo, openPorts, waitsFor } from '../equipment/type'
import type { Place } from '../placing/place'
import type { Building } from '../state/building'
import type { Store } from '../state/store'
import type { BmsList } from './bms-list'
import type { Changes, Say } from './changes'
import { endInWords, listed, namesOf, spaced } from './details/words'
import type { Placing, View } from './view'

/** How long the core may take to give a new device its address, in milliseconds. */
const TIME_TO_LISTEN = 3000

/** The first id of this type that is free, and its number: `electric-heater-1`. */
export function nextId(type: string, equipment: readonly Pick<Equipment, 'id'>[]) {
  const taken = new Set(equipment.map(({ id }) => id))
  let number = 1
  while (taken.has(`${type}-${String(number)}`)) number += 1
  return { id: `${type}-${String(number)}`, number }
}

/** The best place for each port that must be connected and is not. */
export const nearestOf = (ports: readonly PortPoints[]): Record<string, End> =>
  Object.fromEntries(
    ports
      .filter((it) => it.required && it.connected_to.length === 0)
      .flatMap(({ port, points: [best] }) => (best ? [[port, best.at]] : [])),
  )

/** Where a device is: over the first protocol that it speaks. */
const listOf = ({ model }: Building, device: string) =>
  model.network.find((it) => it.device === device)

/**
 * For example `127.0.0.1:5021`, `127.0.0.1:5022 as unit 3` behind a gateway, or
 * `127.0.0.1:47808 as device 1004` over BACnet.
 */
const addressOf = (building: Building, device: string): string | undefined => {
  const list = listOf(building, device)
  if (!list) return undefined
  const address = `${list.host}:${String(list.port)}`
  if (list.unit_number !== undefined) return `${address} as unit ${String(list.unit_number)}`
  if (list.device_number !== undefined) return `${address} as device ${String(list.device_number)}`
  return address
}

/** Adds, moves and removes equipment, and keeps the BMS informed when the user wants that. */
export class Placement {
  readonly #store: Store
  readonly #view: View
  readonly #changes: Changes
  readonly #bms: BmsList
  readonly #say: Say

  constructor(store: Store, view: View, changes: Changes, bms: BmsList, say: Say) {
    this.#store = store
    this.#view = view
    this.#changes = changes
    this.#bms = bms
    this.#say = say
  }

  /** Whether nothing can be placed or taken away, because a recording is shown. */
  get isOff(): boolean {
    return this.#changes.areOff
  }

  /** The user has chosen where to put it. */
  async place(
    { type, version, moving }: Placing,
    { room, position, rotation_deg }: Place,
  ): Promise<void> {
    if (moving !== undefined) {
      await this.#changes.make({ type: 'move', equipment: moving, room, position, rotation_deg })
      // Also after a refusal, because the user was busy with it.
      this.#view.selected = { kind: 'equipment', id: moving }
      return
    }
    const { building } = this.#changes
    const item = building && inLibrary(building.model, type, version)
    if (!item) return
    const { id, number } = nextId(type, building.model.equipment)
    const name = number === 1 ? item.name : `${item.name} ${String(number)}`
    const outcome = await this.#changes.make({
      type: 'add',
      equipment: {
        ...{ id, name, type, room, position, rotation_deg },
        // The core fills in the defaults of the type.
        ...(item.version?.sizes && { sizes: item.version.sizes }),
        ...(item.version?.settings && { settings: item.version.settings }),
      },
      connections: [],
    })
    if (!outcome.accepted) return
    const isThere = await this.#until(({ model }) => model.equipment.some((it) => it.id === id))
    if (!isThere) return
    this.#view.selected = { kind: 'equipment', id }
    if (this.#openPortsOf(id).length > 0) {
      this.#say(`${name} does nothing until it is connected.`, {
        name: 'Connect it',
        run: () => void this.connect(id),
      })
      return
    }
    await this.#until((now) => addressOf(now, id) !== undefined)
    this.#tellAddress(id, name, room)
  }

  /** What each port of a piece of equipment can be connected to, the best first. */
  async portsOf(id: string): Promise<readonly PortPoints[]> {
    const command = { type: 'find-connection-points', equipment: id } as const
    const outcome = await this.#store.commands.send(command)
    return (outcome.accepted && outcome.ports) || []
  }

  /** Connects ports to `ends`. Without that, each open port goes to the nearest place that suits it. */
  async connect(id: string, ends?: Readonly<Record<string, End>>): Promise<void> {
    const name = this.#nameOf(id)
    const chosen = ends ?? nearestOf(await this.portsOf(id))
    if (Object.keys(chosen).length === 0) {
      this.#say(`There is nothing in this building that ${name} can be connected to.`)
      return
    }
    const outcome = await this.#changes.make({ type: 'connect-to', equipment: id, ends: chosen })
    if (!outcome.accepted) return
    // A port that is moved to another place is not open before that either.
    await this.#until(({ model }) =>
      Object.entries(chosen).every(([port, end]) => isConnectedTo(model, id, port, end)),
    )
    const { building } = this.#changes
    if (!building) return
    const open = this.#openPortsOf(id)
    const to = listed(Object.values(chosen).map((end) => endInWords(building.model, end)))
    const others = waitsFor(building.model, id)
    if (open.length > 0) {
      this.#say(`${name} still needs ${listed(open.map((port) => spaced(port.id)))}.`)
    } else if (others.length > 0) {
      const names = namesOf(building.model, others)
      this.#say(`${name} is connected to ${to}, but does nothing until ${names} is connected.`)
    } else this.#say(`${name} is connected to ${to}.`)
  }

  /** Puts another size or type in its place, with the same pipes and ducts. */
  async replace(
    id: string,
    type: string,
    sizes: Readonly<Record<string, Value>>,
  ): Promise<boolean> {
    const name = this.#nameOf(id)
    const outcome = await this.#changes.make({ type: 'replace', equipment: id, with: type, sizes })
    if (!outcome.accepted) return false
    // Who looks at it now must see the new one.
    await this.#until(({ model }) => {
      const now = model.equipment.find((it) => it.id === id)
      const hasSizes = Object.entries(sizes).every(([size, to]) => now?.sizes?.[size]?.value === to)
      return now?.type === type && hasSizes
    })
    this.#say(`${name} is replaced. What fits is still connected.`)
    return true
  }

  move(id: string): void {
    const type = this.#changes.building?.model.equipment.find((it) => it.id === id)?.type
    if (type !== undefined) this.#view.placing = { type, moving: id }
  }

  async remove(id: string): Promise<void> {
    const name = this.#nameOf(id)
    const outcome = await this.#changes.make({ type: 'remove', equipment: id })
    if (!outcome.accepted) return
    if (!this.#bms.knows(id)) {
      this.#say(`${name} is removed.`)
      return
    }
    this.#say(`${name} is removed. The BMS still looks for it, and will say that it is silent.`, {
      name: 'Take it off the BMS',
      run: () => void this.removeFromBms(id, name),
    })
  }

  /**
   * `undefined` when nothing has to be told: it has no address that the BMS could use, or the building no BMS. The BMS that
   * runs has nothing to do with a recording.
   */
  isKnownToBms(id: string): boolean | undefined {
    if (this.isOff) return undefined
    const { building } = this.#changes
    return building && listOf(building, id) ? this.#bms.knows(id) : undefined
  }

  async addToBms(id: string): Promise<void> {
    const { building } = this.#changes
    const protocol = building && listOf(building, id)?.protocol
    if (!protocol) return
    const list = await this.#store.commands.send({
      type: 'export-addresses',
      device: id,
      protocol,
      format: 'json',
    })
    if (!list.accepted) {
      this.#say(`The BMS was not told: ${list.reason}.`)
      return
    }
    const added = await this.#bms.add([{ id, protocol, addressList: list.text ?? '' }])
    if (added.length > 0) {
      this.#say(`The BMS now has ${this.#nameOf(id)} among its devices.`)
    }
  }

  /** Whether the BMS reads a device over this protocol. */
  isUsedByBms(id: string, protocol: ProtocolName): boolean {
    return !this.isOff && this.#bms.protocolOf(id) === protocol
  }

  /** The devices that the BMS looks for and that are not in the building, by their ids. */
  missedByBms({ model }: Building): string[] {
    if (this.isOff) return []
    const present = new Set(model.equipment.map(({ id }) => id))
    return this.#bms.devices.filter((id) => !present.has(id))
  }

  async removeFromBms(id: string, name: string): Promise<void> {
    if (await this.#bms.remove(id)) this.#say(`The BMS does not look for ${name} any more.`)
  }

  #openPortsOf(id: string) {
    const { building } = this.#changes
    return building ? openPorts(building.model, id) : []
  }

  #tellAddress(id: string, name: string, room: string): void {
    const { building } = this.#changes
    const address = building && addressOf(building, id)
    if (!address) {
      this.#say(`${name} is placed, but it got no address on the network.`)
      return
    }
    const place = building.model.rooms.find((it) => it.id === room)?.name.toLowerCase() ?? 'room'
    const placed = `${name} stands in the ${place}. It answers at ${address}.`
    const isKnown = this.isKnownToBms(id)
    if (isKnown === undefined) this.#say(placed)
    else if (isKnown) this.#say(`${placed} The BMS has it among its devices already.`)
    else {
      this.#say(`${placed} The BMS must be told about it.`, {
        name: 'Add to the BMS',
        run: () => void this.addToBms(id),
      })
    }
  }

  #nameOf(id: string): string {
    return this.#changes.building?.model.equipment.find((it) => it.id === id)?.name ?? id
  }

  /** Gives whether it became so in time. */
  #until(isSo: (building: Building) => boolean): Promise<boolean> {
    return new Promise((resolve) => {
      const check = () => {
        const { building } = this.#store
        if (building && isSo(building)) end(true)
      }
      const stop = this.#store.subscribe(check)
      const timer = setTimeout(() => {
        end(false)
      }, TIME_TO_LISTEN)
      function end(isDone: boolean): void {
        clearTimeout(timer)
        stop()
        resolve(isDone)
      }
      check()
    })
  }
}
