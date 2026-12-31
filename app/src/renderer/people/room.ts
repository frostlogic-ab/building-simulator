import { Floor, type Footprint, type Spot2 } from './floor'
import { COOK } from './outfits'
import { type Place, Round, type Stop } from './round'

/** A place for someone in a room. */
export interface RoomPlace extends Place {
  /** Whether it is taken before the others, such as the one behind a counter. */
  readonly isFirst?: boolean
  /** Whether the clothes are those of a cook. */
  readonly isCook?: boolean
}

/** What the people in a room need to know of it. */
export interface RoomForPeople {
  readonly id: string
  readonly name: string
  /** The most people that it can be told to have. */
  readonly most: number
  /** The height of its floor. */
  readonly height: number
  /** The part of it where people can be. */
  readonly area: Footprint
  readonly furniture: readonly Footprint[]
  readonly places: readonly RoomPlace[]
  /** Where someone goes from time to time, such as a shelf. */
  readonly visits: readonly Place[]
}

/** How long someone stays where they went, in seconds. */
const VISIT = 7

/**
 * Where the people in one room are. As many as wanted find a place: when all chairs are taken, the
 * others stand. The first ones stay where they are when more come.
 */
export class PeopleInRoom {
  private readonly places: readonly RoomPlace[]
  private floor: Floor
  private standing: readonly RoomPlace[] = []
  private readonly rounds = new Map<string, Round | null>()

  constructor(
    readonly room: RoomForPeople,
    equipment: readonly Footprint[],
  ) {
    const order = (place: RoomPlace, i: number) =>
      place.isFirst ? i - 1000 : Math.sin((i + 1) * 99.1)
    this.places = room.places
      .map((place, i) => ({ place, order: order(place, i) }))
      .sort((a, b) => a.order - b.order)
      .map(({ place }) => place)
    this.floor = this.floorWith(equipment)
  }

  /** Takes in that equipment stands somewhere else now. */
  setEquipment(equipment: readonly Footprint[]): void {
    this.floor = this.floorWith(equipment)
    this.standing = []
    this.rounds.clear()
  }

  /** The places of so many people. */
  placesFor(count: number): readonly RoomPlace[] {
    const more = count - this.places.length
    if (more <= 0) return this.places.slice(0, count)
    if (this.standing.length < more) {
      const spots = this.floor.standing(
        more,
        this.places.map(({ at }) => at),
      )
      this.standing = spots.map((at, i) => ({ at, turn: i * 2.4, pose: 'standing' }))
    }
    return [...this.places, ...this.standing.slice(0, more)]
  }

  /** Whether everyone has a place of their own. Otherwise it is too full to walk around. */
  hasRoomFor(count: number): boolean {
    return count <= this.places.length
  }

  /**
   * The round of the person with this number to one of the `visits` and back. `null` when there is no
   * way, for example from a chair between two others.
   */
  roundOf(person: number, visit: number): Round | null {
    const key = `${String(person)} ${String(visit)}`
    const known = this.rounds.get(key)
    if (known !== undefined) return known
    const [home, there] = [this.places[person], this.room.visits[visit]]
    const back: Stop | undefined = home && { ...home, seconds: 0 }
    const round =
      back && there ? Round.through(this.floor, [back, { ...there, seconds: VISIT }, back]) : null
    this.rounds.set(key, round)
    return round
  }

  /**
   * The next round when so many people are there, or `null` when nobody can go. `number` counts the
   * rounds in this room, so that others go to other places each time.
   */
  nextRound(count: number, number: number): { person: number; round: Round } | null {
    const visits = this.room.visits.length
    if (count === 0 || visits === 0 || !this.hasRoomFor(count)) return null
    for (let i = 0; i < count * visits; i++) {
      const [person, visit] = [
        (number * 5 + i) % count,
        (number * 3 + Math.floor(i / count)) % visits,
      ]
      // Whoever cooks or receives guests stays at work.
      const round = this.places[person]?.isFirst ? null : this.roundOf(person, visit)
      if (round) return { person, round }
    }
    return null
  }

  private floorWith(equipment: readonly Footprint[]): Floor {
    const { area, furniture, places } = this.room
    const onFeet = places.filter(({ pose }) => pose === 'standing' || pose === 'working')
    const spots: Spot2[] = onFeet.map(({ at }) => at)
    return new Floor(area, [...furniture, ...equipment], spots)
  }
}

/** What someone in this place wears. */
export const outfitAt = (place: RoomPlace, usual: number): number => (place.isCook ? COOK : usual)
