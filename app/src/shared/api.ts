// Made from core/src/api/protocol.rs. Do not change it here. To write it again:
// cargo run -p bsim-core --example write_api_types

/** The client offers this subprotocol, and the key as a second one. */
export const SUBPROTOCOL = 'building-simulator'

/** What the network may do with a point. */
export type Access = 'read' | 'read-write'

/** One accepted change of a point or of the building. */
export type ActivityEntry = {
  /** The simulated date and time. */
  time: string
  /** `You`, `BMS`, `The device itself`, or a network address. */
  who: string
  /**
   * The priority of a write or a release, from 1 to 15. It is left out for 16, which
   * everyone has who did not choose one, and for other changes.
   */
  priority?: number
  /** Whether it took back an earlier change. It is left out when it did not. */
  undo?: boolean
} & ({
  point: PointId
  change: Change
  old: Value
  new: Value
} | BuildingChange)

/** What someone needs to connect a program to a device. */
export type AddressList = {
  device: Id
  name: string
  protocol: ProtocolName
  /** Where programs on this computer find it. */
  host: string
  /**
   * Where others on the local network find it, at the same port. It is left out when they
   * cannot.
   */
  network_host?: string
  port: number
  /**
   * The number of a BACnet device. They all have the same host and port, which are
   * those of the router in front of them. It is left out for other protocols.
   */
  device_number?: number
  /**
   * The unit number of a device behind a Modbus gateway. All devices there have the same
   * host and port, which are those of the gateway. It is left out for a device with a port
   * of its own, which answers to any unit number.
   */
  unit_number?: number
  /** The gateway that the device is behind. It is left out for others. */
  gateway?: Id
  /**
   * Whether the program that is its controller answers there itself. It is left out
   * when the simulator answers for the device.
   */
  own_server?: boolean
  points: PointAddress[]
}

/** What is far behind the building. */
export type Backdrop =
  | 'city'
  /** Nothing but the sky. */
  | 'open'

/** Beams of glued wood that carry the roof, from the front to the back. */
export type Beams = {
  /** From one beam to the next. */
  spacing_m: number
  /**
   * So much of the roof over them is taken away together with the front, to look down into
   * the room between the beams.
   */
  open_m: number
}

/** What a change of the building did, for the activity list. */
export type BuildingChange =
  /** Equipment got another size. */
  | {
    change: 'size'
    equipment: Id
    size: Id
    old: Value
    new: Value
  }
  /** Equipment got another setting. A hand valve was opened or closed, for example. */
  | {
    change: 'setting'
    equipment: Id
    setting: Id
    old: Value
    new: Value
  }
  /** Equipment was added, with its connections. */
  | {
    change: 'added'
    equipment: Id
  }
  /** Equipment was put in another place. */
  | {
    change: 'moved'
    equipment: Id
  }
  /** Equipment of another type took the place of the old one. Both are ids of types. */
  | {
    change: 'replaced'
    equipment: Id
    old: Id
    new: Id
  }
  /** Equipment was removed, with its connections. */
  | {
    change: 'removed'
    equipment: Id
  }
  | {
    change: 'connected'
    connection: Id
  }
  | {
    change: 'disconnected'
    connection: Id
  }
  /** Equipment speaks a protocol on the network from now on, or does not any more. */
  | {
    change: 'protocol'
    equipment: Id
    protocol: ProtocolName
    on: boolean
  }
  /** The building got other weather. `null` is weather that is set by hand. */
  | {
    change: 'weather'
    old: RealWeather | null
    new: RealWeather | null
  }

/** A place for the camera. */
export type CameraPlace = {
  position: Position
  /** What the camera looks at. */
  target: Position
}

/** A place that the camera passes. */
export type CameraPoint = {
  position: Position
  /** What the camera looks at. It is sharp, and what is much closer or further away is not. */
  target: Position
  /** The seconds until the next point. At the last one, the camera stays for that long. */
  duration_s: number
}

/**
 * The text over the picture. In both parts, the id of a point in braces stands for its true
 * value now, for example `{outdoor/temperature}`. `{ahu-1/supply-air-flow:1}` has one
 * decimal. `{time}` is the time of the building, and `{rooms}` the mean temperature of its
 * rooms. What is between two pairs of asterisks is bold: `**{time}**`.
 */
export type Caption = {
  /** The large text. */
  title?: string
  /** The smaller text below it. */
  text?: string
}

/** Places for cars beside the building. What shines there is on when it is dark. */
export type CarPark = {
  side: Facade
  /** From the building outwards. */
  width_m: number
  /** How many cars stand there. No more than there is room for are drawn. */
  cars: number
  /** A roof with trolleys under it. */
  trolley_shelter: boolean
  /** What a high sign at the street says: a name, and below it the hours. */
  sign_pillar?: SignPillar
}

/** The front of a display case, for the 3D view. It is what is true: no sensor measures it. */
export type CaseNow = {
  /** The cold air that falls out through the front, in l/s. As much warm air comes in. */
  spill: number
  /** The mist on the inside of its doors, in g/m². It is left out without doors. */
  mist?: number
}

/** What kind of change it was. */
export type Change =
  /**
   * A write. An actuator in Hand or under protection does not follow it yet, and nothing
   * does while there is one with a stronger priority.
   */
  | 'write'
  /**
   * What was written at one priority was taken back there. The new value is what weaker ones
   * ask for.
   */
  | 'release'
  /** A physical part was changed. */
  | 'physical'
  /**
   * An actuator was put in Hand, or got another value there. Or the outdoor
   * temperature was set by hand, in place of the real weather.
   */
  | 'hand'
  /**
   * An actuator was put back in Auto. Or the outdoor temperature follows the real
   * weather again.
   */
  | 'auto'
  /** The protection took over an actuator, or gave it another value. */
  | 'protection'
  /** The protection let go of an actuator. */
  | 'protection-ended'

/** What someone has chosen for an option. */
export type Chosen =
  /** Whether something is on. */
  | boolean
  /** How many people. */
  | number
  /** A text, or the id of a choice or of a year of weather. */
  | string
  | Hours

/** What a client sends: one command. */
export type ClientMessage = {
  /** Chosen by the client. The answer has the same one. */
  id: number
  command: Command
}

/** How the clock moves. */
export type ClockMode =
  /** Time stands still. */
  | {
    type: 'paused'
  }
  /** Takes one step, then pauses. */
  | {
    type: 'step'
  }
  /** Real time. */
  | {
    type: 'live'
  }
  /** Faster than real time. */
  | {
    type: 'fast'
    /** Simulated seconds for each real second, from 1 to 600. */
    speed: number
  }
  /** As fast as the computer can. */
  | {
    type: 'batch'
  }

/** What a client can ask for. */
export type Command =
  /** Sets how the clock moves. */
  | {
    type: 'set-mode'
    mode: ClockMode
  }
  /**
   * Writes to a point as anyone on the network can. An actuator in Hand
   * remembers the value, and follows it when it is back in Auto.
   */
  | {
    type: 'write'
    point: PointId
    value: Value
  }
  /** Puts an actuator in Hand. It stays at the value until it is back in Auto. */
  | {
    type: 'set-hand'
    point: PointId
    value: Value
  }
  /** Puts an actuator back in Auto. */
  | {
    type: 'set-auto'
    point: PointId
  }
  /**
   * Puts several actuators in Hand at the same value, for example both fans of a
   * unit: all of them, or none when one is refused. It is undone as one change.
   */
  | {
    type: 'set-hand-all'
    points: PointId[]
    value: Value
  }
  /** Puts several actuators back in Auto, in the same way. */
  | {
    type: 'set-auto-all'
    points: PointId[]
  }
  /**
   * Changes something that only a hand can, for example a hand valve or the outdoor
   * temperature. The network can neither do this nor undo it. An outdoor temperature
   * that is set like this wins over the real weather, until `follow-weather`.
   */
  | {
    type: 'change-physically'
    point: PointId
    value: Value
  }
  /**
   * Gives the building real weather from now on. The outdoor temperature moves there
   * during ten simulated minutes. If there was real weather already, a temperature that
   * is set by hand stays, until `follow-weather`.
   */
  | {
    type: 'use-weather'
    /** One of the `weather_years` in the model. */
    year: Id
    /**
     * The day of that year that has the weather of today. Without it, the day with the
     * same date.
     */
    from?: string
  }
  /**
   * Lets go of the outdoor temperature that was set by hand, so that it follows the real
   * weather again. That has gone on in the meantime.
   */
  | {
    type: 'follow-weather'
  }
  /**
   * Gives equipment other sizes, for example a larger fan. Sizes that are not here
   * stay as they are.
   */
  | {
    type: 'resize'
    equipment: Id
    sizes: Record<string, Value>
  }
  /** Changes a setting. A setpoint that starts at it gets the same value. */
  | {
    type: 'change-setting'
    equipment: Id
    setting: Id
    value: Value
  }
  /**
   * Takes equipment from the library, with its connections. It gets the defaults of its
   * type for the sizes and settings that it lacks. It does nothing until everything that
   * it needs is connected, for example with `connect-to`.
   */
  | {
    type: 'add'
    equipment: Equipment
    connections: Connection[]
  }
  /**
   * Puts another size or type in the place of equipment. It keeps the id, the name, the
   * connections that fit and what else is the same in both.
   */
  | {
    type: 'replace'
    equipment: Id
    /** The id of a type in the library. */
    with: Id
    /** Those that are not here stay as they are, or get the default of another type. */
    sizes: Record<string, Value>
  }
  /**
   * Puts equipment in another place. It keeps its connections and its state, and its
   * pipes and ducts are laid again. Like equipment that is added, it is refused where it
   * would stand in a wall or outside its room.
   */
  | {
    type: 'move'
    equipment: Id
    /**
     * The id of the room it then stands in. Without one it stands outside the
     * modelled rooms.
     */
    room?: Id
    position: Position
    rotation_deg: number
  }
  /** Takes equipment away, together with its connections. */
  | {
    type: 'remove'
    equipment: Id
  }
  | {
    type: 'connect'
    connection: Connection
  }
  | {
    type: 'disconnect'
    connection: Id
  }
  /**
   * Connects ports of equipment, by their ids, and lays the pipes and ducts. This takes
   * the place of what was connected to them.
   */
  | {
    type: 'connect-to'
    equipment: Id
    ends: Record<string, End>
  }
  /**
   * Asks what each port of a piece of equipment can be connected to. The answer is
   * `connection-points`.
   */
  | {
    type: 'find-connection-points'
    equipment: Id
  }
  /**
   * Takes back your last change that is not taken back yet. It is refused when there
   * is none, which `can_undo` in the state says.
   */
  | {
    type: 'undo'
  }
  /**
   * Gives the building other shots for the film view, in place of all that it has. They are
   * saved with the building. They only show it, so `undo` does not take them back.
   */
  | {
    type: 'set-film'
    film: Film
  }
  /**
   * Keeps the complete state of the run now, with the building, so that
   * `return-to-moment` can put it back. It takes the place of one that was kept before.
   * Until then, whatever saves the building or its state saves what is kept here. It is
   * refused while the run is recorded, because time cannot go back in a recording. When the
   * client leaves, the run goes back by itself, and goes on in real time.
   */
  | {
    type: 'keep-moment'
  }
  /**
   * Puts everything back as it was at the kept moment: the building, its state, the time,
   * the activity list and what can be undone. The next state then has `went_back`. The
   * mode of the clock stays, and so do the shots of the film view. A recording that was
   * started since ends. It is refused when no moment is kept.
   */
  | {
    type: 'return-to-moment'
    /** Whether to keep the moment, to go back to it once more. */
    keep: boolean
  }
  /**
   * Saves the building in the folder that it was opened from. Files that have not
   * changed are left alone. The state of the run is not in them, see `save-moment`.
   */
  | {
    type: 'save'
  }
  /**
   * Saves the building in another folder, which must be new or empty. `save` then
   * saves it there too. Other files that belong to it, such as the project of the BMS,
   * stay where they are.
   */
  | {
    type: 'save-as'
    /** The complete path. */
    folder: string
  }
  /**
   * Saves the complete state of the run now, so that it can go on from there later.
   * `bsim-core serve --moment` opens it. A file that is there already is replaced.
   */
  | {
    type: 'save-moment'
    /** The complete path. */
    file: string
  }
  /**
   * Asks which templates there are: complete buildings that can be copied. The answer is
   * `templates`.
   */
  | {
    type: 'list-templates'
  }
  /**
   * Makes a building of its own from a template. It is not opened, because another
   * building is another run. The answer is `template-copied`.
   */
  | {
    type: 'copy-template'
    /** The `id` in the list. */
    template: Id
    /** The complete path of the folder for the building, which must be new or empty. */
    folder: string
    /**
     * What was chosen, by the ids of the options. One that is not here keeps its
     * default.
     */
    options: Record<string, Chosen>
  }
  /**
   * Saves the building as a template of your own, with the state of the run now. A copy
   * goes on from there. The setup of the BMS is as it is in the folder of the building.
   */
  | {
    type: 'save-as-template'
    /** What it is called in the list. There must be no such template yet. */
    name: string
  }
  /**
   * Starts the program of a piece of equipment, and ends it first if it still runs.
   * It is refused when no person has allowed that program. The local API cannot
   * allow one: that is asked outside it.
   */
  | {
    type: 'start-program'
    equipment: Id
  }
  /**
   * Ends the program of a piece of equipment, or answers the question about it with
   * no.
   */
  | {
    type: 'stop-program'
    equipment: Id
  }
  /**
   * Ends the program of a piece of equipment, and waits for one that a person starts,
   * for example from a debugger. `port` in the state says where it must connect. A
   * building that runs in step stands still until then. `start-program` lets the
   * simulator start it again.
   */
  | {
    type: 'wait-for-program'
    equipment: Id
  }
  /**
   * Sets whether the building waits for a program in each round, until the building is
   * closed. The program goes on as it is, and its `equipment.json` stays.
   */
  | {
    type: 'set-program-timing'
    equipment: Id
    timing: Timing
  }
  /**
   * Lets a device speak a protocol on the network, or not any more. The building keeps it.
   * It is refused for a device with a server of its own.
   */
  | {
    type: 'set-protocol'
    equipment: Id
    protocol: ProtocolName
    on: boolean
  }
  /**
   * Lets others on the local network connect to the devices, until the building is closed
   * or `close-network`. They can then read and change everything that is on the network.
   * It is never stored, and cannot be undone with `undo`. Nobody else than the devices is
   * opened.
   */
  | {
    type: 'open-network'
    /**
     * The address of this computer at which they can connect: one of those that
     * `list-network-interfaces` gives.
     */
    address: string
  }
  /**
   * Lets only programs on this computer connect to the devices, as at the start. The
   * connections of the others end.
   */
  | {
    type: 'close-network'
  }
  /**
   * Asks over which network cards others could connect. The answer is
   * `network-interfaces`.
   */
  | {
    type: 'list-network-interfaces'
  }
  /**
   * Asks for the address list as a file, the same as `bsim-core addresses` writes.
   * The answer is an `address-file`.
   */
  | {
    type: 'export-addresses'
    /** Only this device. Without it, all of them. */
    device?: Id
    /**
     * Only this protocol. Without it, a file of all devices has all of them, and one of a
     * single device has the first that it speaks: Modbus TCP, unless that is off.
     */
    protocol?: ProtocolName
    /**
     * Whether it is for a program on another computer. Only what that can reach is then
     * in it.
     */
    for_others?: boolean
    format: FileFormat
  }
  /**
   * Records the run in a new file, from now on. It is refused when the run is being
   * recorded already. `recording` in the state says how it goes.
   */
  | {
    type: 'start-recording'
    /** The simulated seconds from one sample to the next, in steps of 0.5. */
    interval: number
  }
  /** Ends the recording. Its file is then complete. */
  | {
    type: 'stop-recording'
  }
  /**
   * Says from which addresses the BMS writes, so that a recording can name it in its
   * activity list. The core cannot tell the BMS from other programs, and treats it as
   * it treats them.
   */
  | {
    type: 'name-bms'
    addresses: string[]
  }
  /** Asks which recordings there are. The answer is `recordings`. */
  | {
    type: 'list-recordings'
  }
  /** Asks for all of a recording but its samples. The answer is a `recording`. */
  | {
    type: 'open-recording'
    /** The `file` in the list. */
    file: string
  }
  /** Asks for some of the samples of a recording. The answer is a `recording-part`. */
  | {
    type: 'read-recording'
    file: string
    /** Which part, counted from 0. */
    part: number
  }

/**
 * A duct, pipe, cable or other link. Several can meet in one port, which is how
 * a duct or pipe branches.
 */
export type Connection = {
  id: Id
  medium: Medium
  /** Where the medium normally comes from. */
  from: End
  /** Where the medium normally goes. */
  to: End
  sizes?: Record<string, Quantity>
  /**
   * The middle of the duct or pipe from `from` to `to`: the port where it starts, each
   * bend, and the port where it ends. The physics uses the `length`, which is that of the
   * route when the simulator has laid it. Without a route, the 3D view finds a way itself.
   */
  route?: Position[]
}

/** A place where a port can be connected. */
export type ConnectionPoint = {
  at: End
  /** Of the pipe or the duct to there, in metres. */
  length_m: number
  /**
   * Whether what is there works. Otherwise it waits for a connection itself, and so
   * would what is connected to it.
   */
  is_at_work: boolean
}

/** The layers of a wall, floor or ceiling. */
export type Construction = {
  id: Id
  name: string
  /** From the room outwards, all the way to the other side. */
  layers: Layer[]
}

/** Who decides what an actuator is commanded to do. */
export type Decider =
  /** The strongest command from the network, or else the controller. */
  | 'auto'
  /** A person who has set it in the app. */
  | 'hand'
  /** The equipment's own protection. */
  | 'protection'

/** A device behind a Modbus gateway. */
export type DeviceBehind = {
  /**
   * The unit number that it answers to, from 1 to 247. No other device behind the same
   * gateway has it.
   */
  unit_number: number
  /** The id of the device. */
  device: Id
}

/** Which way the medium normally goes, as seen from the equipment. */
export type Direction = 'in' | 'out' | 'both'

/**
 * A door between two rooms. While it is open, the cold air flows out below and as much warm
 * air flows in above, with the moisture that it carries.
 *
 * `offset_m` runs from the west or south end of the wall. A door stands on the floor.
 */
export type Door = {
  offset_m: number
  width_m: number
  height_m: number
  /**
   * How often it is opened in each hour in which the room that has the door is in use. It
   * is shut the rest of the time.
   */
  openings_per_h: number
  /** The seconds that it stays open each time. */
  open_s: number
  /** The share of the air that a curtain of plastic strips holds back. */
  held_back: number
  /** Where the values come from. */
  source?: string
}

/**
 * The electricity that passes a cable, a breaker or a meter, for the 3D view. It is what is
 * true. The network sees only what sensors measure.
 */
export type ElectricFlow = {
  /** Of all phases, in kW in the normal direction. Below zero, it goes the other way. */
  power: number
  /**
   * Between each phase and neutral on the side of the supply, in V. A breaker that is off
   * can have voltage there.
   */
  voltages: number[]
  /** In each phase, in A. */
  currents: number[]
}

/** One end of a connection. */
export type End = {
  /** The id of a piece of equipment or a room, or `outdoor`. */
  id: Id
  /** The port there. A room and the outdoors have `air`, `heat` and `drain`. */
  port: Id
}

/** Glass doors on the ground floor, below a canopy. A path leads to them. */
export type Entrance = {
  side: Facade
  /** From the west or south end of the side. */
  offset_m: number
  width_m: number
}

/** One piece of equipment. */
export type Equipment = {
  id: Id
  name: string
  /** The id of an equipment type in the library. */
  type: Id
  /**
   * The id of the room it stands in. Without one it stands outside the
   * modelled rooms.
   */
  room?: Id
  /** The middle of its underside. */
  position: Position
  /** How far it is turned, counter-clockwise from above. */
  rotation_deg: number
  /** What it is built for. */
  sizes?: Record<string, Quantity>
  /** What a person can set on it. */
  settings?: Record<string, Quantity>
  /**
   * The protocols that it speaks on the network. Without this, they are the usual ones of its
   * type. It is not on the network when there are none.
   */
  protocols?: ProtocolName[]
  /**
   * The devices behind it, when it is a Modbus gateway. They have no port of their own: a
   * program reaches each of them at the port of the gateway, by its unit number.
   */
  devices?: DeviceBehind[]
}

/** A mistake in a type of equipment of your own. */
export type EquipmentProblem = {
  /** With its folder, for example `smart-heater/equipment.json`. */
  file: string
  /**
   * The path to the field, for example `body[0].sizes.power`. It is empty when the
   * problem is the file itself.
   */
  field: string
  /** What is wrong, and what can be there instead. */
  message: string
}

export type Facade = 'north' | 'east' | 'south' | 'west'

/** What is on the other side of a wall, floor or ceiling. */
export type Faces =
  /** The air outside the building. */
  | 'outdoor'
  /** A space outside the model that always has the same temperature as this room. */
  | 'same-temperature'
  /**
   * A space outside the model that always has this temperature, in °C. It can be a space
   * of the building that is described as a room, but does not have the same size. That
   * room then does not feel the heat.
   */
  | {
    'space-at': number
  }
  /**
   * Another room, by id. The opposite side of that room faces this one. It has the
   * same size and windows, and the same layers in the other order.
   */
  | {
    room: Id
  }

/** What kind of file. */
export type FileFormat = 'csv' | 'json'

/** The shots of the film view, in the order in which they are played. */
export type Film = {
  shots: Shot[]
}

/**
 * The air or the water that passes a duct, a pipe or a part, for the 3D view. It is
 * what is true. The network sees only what sensors measure.
 */
export type Flow = {
  /** l/s in the normal direction. Below zero, it goes the other way. */
  flow: number
  /** °C where it starts in the normal direction. */
  start: number
  /** °C where it ends in the normal direction. */
  end: number
}

/** The frame around the glass. */
export type Frame = {
  /** Share of the window area that is frame. */
  area_share: number
  /** Heat transfer from room air to outdoor air in W/(m²·K). */
  u_value_w_m2k: number
  /** Where the values come from. */
  source?: string
}

/** The side that is taken away to look into the building. */
export type Front =
  /** Like the other sides. */
  | 'walls'
  /** Glass from floor to ceiling, with wood panels between. */
  | 'glazed'
  /** Glass from the floor up where the rooms have windows, as in a shop, and walls elsewhere. */
  | 'shop-window'

/** The frost on an evaporator, for the 3D view. It is what is true: no sensor measures it. */
export type FrostNow = {
  /** kg. */
  mass: number
  /**
   * The share of the room between the fins that it takes, from 0 to 1. Twice the mass takes
   * twice the room.
   */
  filled: number
  /**
   * The water that runs off the coil, as dew or from frost that melts, in g/s. Frost that goes
   * back to the air does not run off.
   */
  drains: number
}

/** The gas between two panes. */
export type Gap = {
  thickness_m: number
  gas: Gas
  /** Share of the gap filled with the gas. The rest is air. */
  gas_share: number
  /** Where the values come from. */
  source?: string
}

export type Gas = 'air' | 'argon' | 'krypton'

/** Goods that lie in a room, such as food on the shelves of a cold room. */
export type Goods = {
  /** What they are. */
  name: string
  mass_kg: number
  /**
   * The share of the mass that is water, in %. It says how much heat they take, and how
   * much of them can freeze.
   */
  water_percent: number
  /** Between the goods and the air, for all of their surface together, in W/K. */
  conductance_w_k: number
  /**
   * The warmest that they may be, in °C. It changes nothing in the simulation. Tests and
   * people compare the goods with it.
   */
  at_most_c: number
  /** The same for a short time during a defrost, if they may be warmer then. */
  at_most_in_defrost_c?: number
  /** Where the values come from. */
  source?: string
}

/** The hours of one day. */
export type Hours = {
  /** When people come, for example `07:00`. */
  start: TimeOfDay
  /** When they leave. */
  end: TimeOfDay
}

/** A stable name in lowercase words joined by hyphens, for example "room-1". It never changes once it is given. */
export type Id = string

/** How a program is started. */
export type Launch = {
  /** The file that is started. */
  path: string
  arguments: string[]
  /** Where it runs: the folder of the equipment type. */
  folder?: string
  /** Another one for every other command and every change of a file. */
  fingerprint: string
  /** Whether a person has allowed an earlier version, but not this one. */
  has_changed: boolean
}

export type Layer = {
  material: string
  thickness_m: number
  /** Thermal conductivity in W/(m·K). */
  conductivity_w_mk: number
  /** Density in kg/m³. */
  density_kg_m3: number
  /** Specific heat capacity in J/(kg·K). */
  heat_capacity_j_kgk: number
  /** Where the values come from. */
  source?: string
}

/** One message on the equipment link. */
export type LinkMessage = {
  from: Speaker
  /**
   * The line as it was sent. The end of a long one is left out, and it then ends
   * with `…`.
   */
  text: string
}

/** What flows through a connection. */
export type Medium =
  | 'air' | 'water' | 'refrigerant' | 'electricity' | 'heat' | 'network'
  /**
   * Water that runs away by itself, such as melted frost. It has no pressure and no heat that
   * anything here counts.
   */
  | 'drain'

/** The building, and the points of its devices. */
export type Model = {
  name: string
  description: string | null
  /** The simulated date and time at which the run started. */
  start: string
  /**
   * What did not match when the run went on from a saved moment: a sentence for each
   * room, piece of equipment and connection that starts from normal values. `null` when
   * the run began from its start.
   */
  differences: string[] | null
  /** Settings for the whole building, such as the outdoor temperature. */
  settings: Record<string, Quantity>
  /** The real weather that there is to choose from. It never changes in a run. */
  weather_years: WeatherYear[]
  /**
   * How the building looks from outside. It never changes in a run. It is left out when
   * the building file does not say.
   */
  shell?: Shell
  /**
   * What is around the building. It never changes in a run. It is left out when the
   * building file does not say.
   */
  surroundings?: Surroundings
  constructions: Construction[]
  window_types: WindowType[]
  rooms: Room[]
  /** They never change in a run. It is left out when there are none. */
  stairs?: Stairs[]
  equipment: Equipment[]
  /**
   * Your own types of equipment, by id: the text of the `equipment.json` of each. It has
   * no mistakes. The app has the built-in ones itself. It is left out when there are none.
   */
  own_equipment_types?: Record<string, string>
  connections: Connection[]
  /** The shots of the film view. It is left out when nobody has made any. */
  film?: Film
  /**
   * The guided tours of the building. They never change in a run. It is left out when there
   * are none.
   */
  tours?: Tours
  points: PointInfo[]
  /**
   * Where each device is on the network. One that is added keeps its address for the
   * rest of the run.
   */
  network: AddressList[]
}

/**
 * The parts of the model that changed. Each one replaces the same part of the
 * model that was sent before. Everything else never changes in a run.
 */
export type ModelChanges = {
  settings?: Record<string, Quantity>
  constructions?: Construction[]
  window_types?: WindowType[]
  rooms?: Room[]
  equipment?: Equipment[]
  /** All of them, also when only one has changed. */
  own_equipment_types?: Record<string, string>
  connections?: Connection[]
  film?: Film
  points?: PointInfo[]
  network?: AddressList[]
}

/** A network card of this computer, with one of its addresses. */
export type NetworkInterface = {
  /** As the system calls it, for example `Ethernet` or `en0`. */
  name: string
  address: string
}

/** A device that cannot be reached over a protocol that it should speak. */
export type NotServed = {
  device: Id
  protocol: ProtocolName
  /** Whether programs on this computer reach it, and only the others do not. */
  only_from_network: boolean
  /** In words for people. */
  reason: string
}

/**
 * A place without any wall between two rooms, as where one large hall is described as several
 * rooms so that each can have its own temperature. It is always open.
 *
 * Air that enters one room and leaves from the other passes here. Besides that, cold air flows
 * out below and as much warm air flows back above it, with the moisture that they carry.
 */
export type Opening = {
  /**
   * The id of the other room, which touches this one. Their sides there need not have the same
   * size, and do not have to name each other.
   */
  to: Id
  width_m: number
  /**
   * How high the two layers of cold and warm air are together. Cold air that comes from
   * cabinets lies no higher than those, also in a higher hall.
   */
  height_m: number
  /** The share of the two flows that shelves and other things in the way hold back. */
  held_back: number
  /** Where the values come from. */
  source?: string
}

/** A pane of glass. */
export type Pane = {
  thickness_m: number
  /** Thermal conductivity in W/(m·K). */
  conductivity_w_mk: number
  /** Share of heat radiation given off by the surface that faces outwards. */
  emissivity_outside: number
  /** Share of heat radiation given off by the surface that faces the room. */
  emissivity_inside: number
  /** Where the values come from. */
  source?: string
}

/** Where a point is, and how to understand what is read there. */
export type PointAddress = ({
  point: Id
  access: Access
  /** `number` or `switch`. A switch is 0 for off and 1 for on. */
  kind: string
  /** A switch has none. */
  unit: string | null
  /** The smallest value, in `unit`. */
  min: number
  /** The largest value, in `unit`. */
  max: number
  /** What 1, 2 and so on mean, for a choice between states. It is left out for others. */
  states?: string[]
}) & (
  /** Over Modbus. */
  | {
    table: Table
    /** The number that people and most programs use, from 30001 or 40001. */
    register: number
    /** The number that is sent, from 0 in each table. */
    address: number
    /** How the 16 bits are to be read. */
    data_type: string
    /** The value is what the register holds times this. */
    scale: number
  }
  /** Over BACnet. The value is its present value. */
  | {
    /** For example `analog-input`. */
    object_type: string
    /** The number of the object, from 1 for each type. */
    instance: number
  }
  /** Over OPC UA. */
  | {
    /** For example `ns=2;s=supply-air`. */
    node_id: string
    /** `Double`, `UInt32` or `Boolean`. */
    data_type: string
  })

/** Which point of which device, for example "ahu-1/heating-valve". */
export type PointId = string

/** What a point is. */
export type PointInfo = {
  id: PointId
  kind: PointKind
  /** Whether it can be written to, as anyone on the network can. */
  writable: boolean
  /** What a number can be. A switch has none. */
  range?: Range
}

/** Where the values of a point come from. */
export type PointKind =
  /** Measures something, for example an air temperature. */
  | 'sensor'
  /** Follows a command, for example a valve or a fan. Only this can be put in Hand. */
  | 'actuator'
  /** Asked for from outside, for example a temperature to hold. */
  | 'setpoint'
  /** Reported by the device itself, for example an alarm. */
  | 'status'
  /** A part that only a hand in the building can change, for example a hand valve. */
  | 'physical'

/** The values of a point. It has only those that make sense for it. */
export type PointValues = {
  /** What is asked for. */
  commanded?: Value
  /** What the physics says. */
  true_value?: Value
  /** What the sensor or the device reports. */
  measured?: Value
  /** Who decides what is commanded. Only actuators have this. */
  decider?: Decider
}

/** A port of a piece of equipment, with everything that it can be connected to. */
export type PortPoints = {
  port: Id
  medium: Medium
  direction: Direction
  /** Whether the equipment does nothing until this is connected. */
  required: boolean
  /** What it is connected to now. */
  connected_to: End[]
  /**
   * What suits it, the best first: that is the nearest one on the same line of the
   * building.
   */
  points: ConnectionPoint[]
}

/** A point in the building. */
export type Position = {
  x_m: number
  y_m: number
  z_m: number
}

/**
 * What is asked of a point, by priority. An actuator that is in Hand or held by its protection
 * does not follow it, which the `decider` of its values says.
 */
export type Priorities = {
  /** What is in force when nobody has written. */
  default: Value
  /**
   * Only the priorities where something is written, the strongest first. That one is in
   * force.
   */
  written: WrittenPriority[]
}

/** A program of your own that is the controller of a piece of equipment. */
export type Program = {
  equipment: Id
  /** The port on 127.0.0.1 where the simulator waits for it. */
  port: number
  state: ProgramState
  /** How it runs now, which can differ from what its `equipment.json` says. */
  timing: Timing
  /**
   * Whether the simulator waits for a program that you start yourself, for example from
   * a debugger.
   */
  is_yours: boolean
  /**
   * The file that you change, for example `heater.py`. It is left out when its
   * `equipment.json` has no command.
   */
  file?: string
  /** The equipment folder. */
  folder?: string
  /**
   * What the simulator starts. It is left out when its `equipment.json` has no command,
   * and as long as the program has not been found.
   */
  launch?: Launch
  /** Why it does not run or answer, for example `you stopped it`. */
  ended?: string
  /** The last thing that was wrong with what it said, since it connected. */
  problem?: Wrong
  /**
   * What it has printed since the last such message, one line each. The first has
   * all that is kept: the last 200 lines. It is left out when there is nothing.
   */
  new_output?: string[]
  /**
   * What the simulator and the program have said to each other since the last such
   * message, the oldest first. The last 20 are kept, so some are left out when there are
   * more. It is left out when there is nothing.
   */
  new_messages?: LinkMessage[]
  /** How many messages there have ever been, both ways. */
  message_count: number
}

/**
 * What a program is doing. While the building waits for a program in step, its time
 * stands still.
 */
export type ProgramState =
  /** Nobody has allowed it to start yet. */
  | 'needs-permission'
  /** The program has not connected yet. */
  | 'waiting-to-connect'
  /**
   * The building has waited for an answer for more than a moment, for example
   * because your program stands at a breakpoint.
   */
  | 'waiting-for-answer'
  /** It answers in every round. */
  | 'in-step'
  /** It answers, and the building does not wait for it. */
  | 'free-running'
  /**
   * It has not answered within its time limit, and the building goes on without
   * it. It is back as soon as it answers.
   */
  | 'not-answering'
  /** It has left, and the building goes on without it. */
  | 'gone'

/** A protocol that equipment can speak on the network. */
export type ProtocolName = 'modbus-tcp' | 'bacnet-ip' | 'opc-ua'

/** One size or setting. */
export type Quantity = {
  value: Value
  /** The unit of a number, for example `l/s`. A switch has none. */
  unit?: string
  /** Where the value comes from. */
  source?: string
}

/** The unit of a number, and its limits. */
export type Range = {
  unit: string
  min: number
  max: number
  /** What 1, 2 and so on mean, for a choice between states. It is left out for others. */
  states?: string[]
}

/**
 * Real weather from a year that comes with the program. The time of day is always that
 * of the building.
 */
export type RealWeather = {
  /** The place and the year, for example `stockholm-2019`. */
  year: Id
  /**
   * The day of that year that the weather begins with, for example `2019-01-14`.
   * After the last day of the year comes the first.
   */
  from: string
  /**
   * The simulated day that gets the weather of `from`. Without it, the day that the
   * run starts.
   */
  since?: string
}

/** What was added to the activity list from one sample to the next. */
export type RecordedActivity = {
  /** The `seconds` of the first sample after it. */
  seconds: number
  entries: ActivityEntry[]
}

/** A change of the model in a recording. */
export type RecordedChange = {
  /** The `seconds` of the first sample after it. */
  seconds: number
  model: ModelChanges
}

/** All of a recording but its samples. */
export type Recording = {
  /** The name of its file. */
  file: string
  /** The simulated seconds from one sample to the next. */
  interval: number
  /** The simulated seconds since the start of the run at the first sample. */
  first: number
  /** The same at the last one. */
  last: number
  /** The seconds at which each part begins, for `read-recording`. */
  parts: number[]
  /** The model at the first sample. */
  model: Model
  /** How the model changed after that, the oldest first. */
  changes: RecordedChange[]
  /** The activity list, the oldest first. The first ones are from before the recording. */
  activity: RecordedActivity[]
  /** The addresses that the BMS wrote from. */
  bms: string[]
}

/** A recording in the list. */
export type RecordingInfo = {
  /** The name of its file. */
  file: string
  /** The name of the building. */
  building: string
  /** The simulated date and time of the first sample. */
  from: string
  /**
   * The simulated seconds from the first sample to the last. `null` when the recording
   * was not ended, for example because the computer was switched off. It can be opened.
   */
  length: number | null
  /** The size of the file. */
  bytes: number
  /** When the file was last changed: the milliseconds since 1970 of the computer. */
  changed_ms: number
}

/** A recording that is being made. */
export type RecordingNow = {
  /** The name of its file. */
  file: string
  /** The simulated seconds that are recorded. */
  seconds: number
  /** The size of the file. */
  bytes: number
  /**
   * Why it could not go on, for example because the disk is full. What was recorded
   * before is kept. It stays here until `stop-recording`.
   */
  problem?: string
}

/** Where that is. */
export type RefrigerantAt =
  /** Where parts meet: a connection of the equipment, or a place between its parts. */
  | {
    type: 'between'
    equipment: Id
    place: Id
  }
  /** In an evaporator, a condenser or a receiver. */
  | {
    type: 'inside'
    equipment: Id
    part: Id
    /** Counted from 0 in the normal direction of the refrigerant. */
    section: number
  }

/**
 * What is true in a refrigerant circuit, for the diagram and the 3D view. The network
 * sees only what sensors measure.
 */
export type RefrigerantCircuit = {
  /** The name of the refrigerant, for example `Propane`. */
  refrigerant: string
  /** Its number in the standard ISO 817, for example `R290`. */
  designation: string
  /** Where parts meet, and then the places inside parts. */
  places: RefrigerantPlace[]
  /** Through each part and each pipe. */
  flows: RefrigerantFlow[]
}

/** The refrigerant that passes a part or a pipe. */
export type RefrigerantFlow = {
  through: RefrigerantThrough
  /** g/s in the normal direction. Below zero, it goes the other way. */
  flow: number
}

export type RefrigerantPhase =
  | 'liquid' | 'gas'
  /** Boiling or condensing. */
  | 'mixture'
  /** Above the critical pressure, where liquid and gas are one. */
  | 'supercritical'

/** The refrigerant in one place. */
export type RefrigerantPlace = {
  at: RefrigerantAt
  /** kPa, counted from vacuum. */
  pressure: number
  /** kJ/kg. */
  enthalpy: number
  /** °C. */
  temperature: number
  phase: RefrigerantPhase
  /** The share of the mass that is gas, from 0 to 1. */
  gas_share: number
}

export type RefrigerantThrough = {
  type: 'pipe'
  connection: Id
} | {
  type: 'part'
  equipment: Id
  part: Id
}

export type Roof = {
  /** It is always flat when there is equipment on it. */
  shape: RoofShape
  cover: RoofCover
  /** How high the wall goes on above the roof. Only for a flat one. */
  parapet_m: number
  /** Wooden beams that can be seen in each room that is higher than one floor. */
  beams?: Beams
}

export type RoofCover = 'gravel' | 'sedum' | 'sheet-metal'

export type RoofShape =
  | 'flat'
  /** Highest along its middle, from west to east. */
  | 'gable'
  /** Highest in the north, and lower towards the south. */
  | 'shed'

export type Room = {
  id: Id
  name: string
  /**
   * What the room is for, such as `office`, `meeting-room`, `quiet-room`, `server-room`
   * or `plant-room`. The 3D view furnishes the room for it, and leaves a room with a
   * use that it does not know empty. It has no effect on the physics. A room without
   * this is an office.
   */
  use?: Id
  /** The corner furthest to the west, south and down. */
  position: Position
  /** Inside measurements. */
  size: Size
  sides: Sides
  /**
   * Design values, such as the outdoor air the room needs. A room can leave
   * out those that do not apply to it.
   */
  settings: Record<string, Quantity>
  /**
   * When people are in the room, and its lighting and equipment run. A room without
   * this is empty.
   */
  in_use?: Week
  /** What lies in the room and takes long to warm. */
  goods?: Goods
  /**
   * Where it is open to another room, as between two parts of one hall. Only one of the two
   * rooms says that.
   */
  openings?: Opening[]
}

/**
 * The building at one moment of a recording. It has what a `state` has, except for what
 * only counts while the building runs. Numbers have seven digits.
 */
export type Sample = {
  time: string
  seconds: number
  weather: WeatherNow
  /** Without their commands and folders, and what they printed and said. */
  programs: Program[]
  equipment_problems?: EquipmentProblem[]
  silent: Id[]
  /** After a change of the model, all of them. */
  points: Record<string, PointValues>
  /** After a change of the model, all of them. */
  flows?: Record<string, Flow>
  /**
   * After a change of the model, all of them. Recordings from before there was electricity do
   * not have it.
   */
  electricity?: Record<string, ElectricFlow>
  tripped?: PointId[]
  without_power?: Id[]
  /** All of them in every sample. It is left out when there are none. */
  refrigerant_circuits?: RefrigerantCircuit[]
  /**
   * The frost on every evaporator, in every sample. It is left out when there are none, and
   * in recordings from before the app showed it.
   */
  frost?: Record<string, FrostNow>
  /**
   * Every display case, in every sample. It is left out when there are none, and in
   * recordings from before the app showed it.
   */
  cases?: Record<string, CaseNow>
  /**
   * The true temperature of the air in each room, in °C. All of them in every sample.
   * The first recordings do not have it.
   */
  room_temperatures?: Record<string, number>
  /**
   * How many people are in each room. All of them in every sample. It is left out in
   * recordings from before the app showed them.
   */
  people_in_rooms?: Record<string, number>
}

/** What the core sends. */
export type ServerMessage =
  /** The whole model. It is the first message, and is sent once. */
  | Model & {
    type: 'model'
  }
  /** What happens now, and what changed since the last such message. */
  | State & {
    type: 'state'
  }
  /** The command with this id was accepted. */
  | {
    type: 'accepted'
    id: number
  }
  /** The command with this id was refused, and changed nothing. */
  | {
    type: 'refused'
    id: number
    reason: string
  }
  /** The file that the command with this id asked for. */
  | {
    type: 'address-file'
    id: number
    text: string
  }
  /** What the command with this id asked for: every port that must be connected, or can be. */
  | {
    type: 'connection-points'
    id: number
    ports: PortPoints[]
  }
  /** The network cards that the command with this id asked for. */
  | {
    type: 'network-interfaces'
    id: number
    interfaces: NetworkInterface[]
  }
  /** The recordings that the command with this id asked for, the newest first. */
  | {
    type: 'recordings'
    id: number
    /** Where they are. */
    folder: string
    recordings: RecordingInfo[]
  }
  /** The recording that the command with this id asked for. */
  | {
    type: 'recording'
    id: number
    recording: Recording
  }
  /** The samples that the command with this id asked for, the oldest first. */
  | {
    type: 'recording-part'
    id: number
    /**
     * The first one has every value, and each other one what changed since the one
     * before it.
     */
    samples: Sample[]
  }
  /**
   * The templates that the command with this id asked for: those of the program, and then
   * your own.
   */
  | {
    type: 'templates'
    id: number
    templates: TemplateInfo[]
    /** What is wrong with templates that are not in the list. */
    problems: string[]
  }
  /** The building that the command with this id made. */
  | {
    type: 'template-copied'
    id: number
    /** The complete path of its folder. */
    folder: string
    /**
     * The complete path of the saved moment to open it from. `null` when it has none,
     * and begins at its start.
     */
    moment: string | null
  }

export type Service =
  | 'electricity' | 'water'
  /** A pipe there and a pipe back. */
  | 'district-heating'

/** What keeps the sun out of a window. */
export type Shading = {
  /**
   * How far a roof or a ledge stands out from the wall, right above a window in a
   * wall. It is much wider than the window.
   */
  overhang_m: number
  /** The share of the sun's heat that a blind, a curtain or a film lets through. */
  lets_through: number
  /** Where the values come from. */
  source?: string
}

/** The outside of the building. */
export type Shell = {
  /**
   * What covers the outside walls. Without it, they look like the outermost layer of
   * their construction.
   */
  wall?: WallCover
  front: Front
  roof: Roof
  entrance?: Entrance
  /** Where lorries bring the goods: a door that rolls up. */
  goods_door?: Entrance
  /**
   * Signs that hang from a ceiling, and those on the outside, which give light.
   * The app has room for the words of these and of the sign pillar.
   */
  signs?: Sign[]
}

/** One shot. The building goes back to how it was before each of them. */
export type Shot = {
  /** Short, for the bar of the film view. */
  name: string
  /** Simulated seconds for each second of the film, from 1 to 600. */
  speed: number
  /** What is highlighted and cut open when the shot begins. */
  view?: ShotView
  caption?: Caption
  /**
   * Where the camera goes. It moves smoothly through all of them, and stands still at the
   * first and the last one. Together they take from half a second to ten minutes.
   */
  camera: CameraPoint[]
  /** What happens during the shot. With a recording, only `show` does. */
  events?: ShotEvent[]
}

/** What an event does. All but `show` are the commands of the local API with the same name. */
export type ShotAction =
  /** Highlights and cuts open something else. */
  | {
    type: 'show'
    view: ShotView
  }
  /** Changes something that only a hand can, for example a shut-off valve. */
  | {
    type: 'change-physically'
    point: PointId
    value: Value
  }
  /** Puts an actuator in Hand. */
  | {
    type: 'set-hand'
    point: PointId
    value: Value
  }
  /** Puts an actuator back in Auto. */
  | {
    type: 'set-auto'
    point: PointId
  }
  /** Writes to a point as anyone on the network can. */
  | {
    type: 'write'
    point: PointId
    value: Value
  }

/** Something that happens at a set time in a shot. */
export type ShotEvent = {
  /** The seconds of the film since the shot began. */
  at_s: number
  action: ShotAction
}

/** What the 3D view shows of the building. */
export type ShotView = {
  /**
   * The system that is highlighted, such as `air`, `heat`, `el`, `net` or `temp`, or
   * `none` for the building alone. Without it, everything is shown, and so it is with a
   * system that the app does not know.
   */
  system?: Id
  /** The id of the equipment or the room that is opened up. */
  inside?: Id
  /**
   * The highest floor in the picture, where 0 is the lowest one. Without it, all of them
   * are there, with the roof.
   */
  top_floor?: number
  /** Whether the side of the building towards the camera has its wall. */
  front_closed?: boolean
}

/** A wall, floor or ceiling as seen from its room. */
export type Side = {
  /** The id of a construction. */
  construction: Id
  /** What is on the other side. */
  faces: Faces
  windows?: Window[]
  /**
   * The doors to the next room that let air through. Only one of the two rooms says that
   * they are there. A wall without any is drawn with a door too, but no air passes that.
   */
  doors?: Door[]
}

/** The six sides that close the room. */
export type Sides = {
  floor: Side
  ceiling: Side
  north: Side
  east: Side
  south: Side
  west: Side
}

/** A few words on a board. */
export type Sign = {
  text: string
  /** Its middle. In a room it hangs from the ceiling. */
  position: Position
  /** The side that it can be read from. */
  faces: Facade
  /** Its height is a quarter of that. */
  width_m: number
}

export type SignPillar = {
  name: string
  hours?: string
}

export type Size = {
  /** From west to east. */
  width_m: number
  /** From south to north. */
  depth_m: number
  height_m: number
}

/** Who said it. */
export type Speaker = 'simulator' | 'program'

/**
 * A closed core with stairs and a lift, through one floor or more. It can stand in a
 * room. It has no effect on the physics.
 */
export type Stairs = {
  /** The corner furthest to the west, south and down. */
  position: Position
  /** Outside measurements. */
  size: Size
}

/** The building between two steps. */
export type State = {
  /**
   * The simulated date and time, for example `2026-01-12T07:30:00.500`. It is
   * local standard time without a time zone: there is no summer time.
   */
  time: string
  /** The simulated seconds since the start. */
  seconds: number
  mode: ClockMode
  /**
   * Simulated seconds for each real second, as measured. `null` right after a
   * change of mode, when there is nothing to measure yet.
   */
  true_speed: number | null
  /** Who the clock is waiting for. */
  held_by: string[]
  /** Whether there is a change of yours that can be undone. */
  can_undo: boolean
  /**
   * Whether the building has changes that are not in its files. The state, such as a
   * setpoint, does not count.
   */
  has_unsaved_changes: boolean
  weather: WeatherNow
  /**
   * Your own programs that are the controllers of equipment, in the order of the
   * ids of the equipment.
   */
  programs: Program[]
  /**
   * What is wrong with your own types of equipment now. The building goes on with the
   * last version of each that worked. It is left out when nothing is wrong.
   */
  equipment_problems?: EquipmentProblem[]
  /**
   * The devices that do not answer on the network now, because the program that is
   * their controller does not work. A device with a server of its own is here when that
   * does not answer.
   */
  silent: Id[]
  /**
   * The address of this computer at which others on the local network can connect to the
   * devices. It is left out when only programs on this computer can, as at every start.
   */
  open_on?: string
  /**
   * The devices that cannot be reached over a protocol that they should speak. It is left
   * out when there are none.
   */
  not_served?: NotServed[]
  model?: ModelChanges
  /**
   * Whether the run has gone back to a kept moment since the last such message. This one
   * then has everything, as the first state has, and what was told before does not count
   * any more. It is left out when it has not.
   */
  went_back?: boolean
  /**
   * The points with a value that changed, each with all its values. The first
   * state has every point.
   */
  points: Record<string, PointValues>
  /**
   * What is asked of the points that the network may write, by priority. Only the points
   * where that changed are here, and it is left out when it did in none. The first state
   * has all of them, and so has one with changes of the model.
   */
  priorities?: Record<string, Priorities>
  /**
   * The true temperature of the air in each room, in °C, whether anything measures it
   * or not. Only the rooms where it changed are here, and it is left out when it did
   * in none.
   */
  room_temperatures?: Record<string, number>
  /**
   * How many people are in each room now: those who work there, in the hours when it
   * is in use. Only the rooms where it changed are here, and it is left out when it
   * did in none.
   */
  people_in_rooms?: Record<string, number>
  /**
   * The air and the water in every duct and pipe, and in every way through a part
   * of the equipment. Only what changed is here, and it is left out when nothing
   * did. The first state has all of them, and so has one with changes of the model.
   *
   * A duct or a pipe has the id of its connection. A way through a part is named
   * by the equipment, the part and the path, for example `ahu-1/coil/water`.
   */
  flows?: Record<string, Flow>
  /**
   * The electricity in every cable, breaker and meter. Only what changed is here, and it is
   * left out when nothing did. The first state has all of them, and so has one with changes
   * of the model. There are none in a building without an electricity supply.
   *
   * A cable has the id of its connection. A breaker or a meter is named by the equipment
   * and the part, for example `main-board-1/breaker-2`.
   */
  electricity?: Record<string, ElectricFlow>
  /**
   * The breakers that switched themselves off, by the point of their handle. One is here
   * until somebody switches it on again. All of them are in every state, and it is left out
   * when there are none.
   */
  tripped?: PointId[]
  /**
   * The equipment that needs electricity and gets none, or too little. All of it is in every
   * state, and it is left out when there is none.
   */
  without_power?: Id[]
  /**
   * All refrigerant circuits, if anything in them changed. It is left out when
   * nothing did, and when there are none.
   */
  refrigerant_circuits?: RefrigerantCircuit[]
  /**
   * The frost on every evaporator that cools air, if any of it changed. Each is named by the
   * equipment and the part, for example `evaporator-1/coil`. It is left out when nothing
   * changed, and when there are none.
   */
  frost?: Record<string, FrostNow>
  /**
   * Every display case, if anything in them changed. Each is named by the equipment and the
   * part, for example `cabinet-1/case`. It is left out when nothing changed, and when there
   * are none.
   */
  cases?: Record<string, CaseNow>
  /**
   * What was added to the activity list, the oldest first. The first state has
   * the whole list.
   */
  activity: ActivityEntry[]
  /** How the recording of this run goes. It is left out when nothing is recorded. */
  recording?: RecordingNow
}

/** What is around the building. */
export type Surroundings = {
  trees: Trees
  /** Along the path to the entrance. They are on when it is dark. */
  street_lamps: boolean
  backdrop: Backdrop
  /** What comes into the building through the ground. */
  services: Service[]
  /**
   * On the side of the building that it says. The path to the entrance goes across it.
   * It is not drawn on the side that the app opens to look into the building: the one from
   * which the most rooms can be seen, and of those the one with the least glass.
   */
  car_park?: CarPark
  /**
   * Whether a lorry stands at the goods door, in a yard of asphalt. It is not drawn on the
   * side that the app opens, either.
   */
  lorry?: boolean
}

/** A table of Modbus registers. Each has addresses of its own. */
export type Table =
  /** Input registers, which can only be read. */
  | 'input'
  /** Holding registers, which can be read and written. */
  | 'holding'

export type TemplateChoice = {
  id: Id
  name: string
}

/** A building that can be copied. */
export type TemplateInfo = {
  id: Id
  name: string
  description: string | null
  version: number
  /** The complete path of a picture of it. */
  picture: string | null
  /** Whether it is one of your own. The others come with the program. */
  is_own: boolean
  /** What can be chosen for a copy, in the order to ask. */
  options: TemplateOption[]
}

/** Something that can be chosen for a copy of a template. */
export type TemplateOption = {
  id: Id
  name: string
  description: string | null
  kind: TemplateOptionKind
}

/** What can be chosen, and the default. */
export type TemplateOptionKind =
  /** Any text on one line. */
  | {
    type: 'text'
    default: string
  }
  /** The id of one of these. */
  | {
    type: 'choice'
    default: Id
    choices: TemplateChoice[]
  }
  /** Hours that begin and end within these. */
  | {
    type: 'hours'
    default: Hours
    within: Hours
  }
  /** A whole number of people. */
  | {
    type: 'people'
    default: number
    min: number
    max: number
  }
  /** Something that a copy can have besides, which is on or off. It is off at first. */
  | {
    type: 'switch'
    default: boolean
  }

/** What a clock on the wall shows, from `00:00` to `24:00`. */
export type TimeOfDay = string

/** How a program and the building go together in time. */
export type Timing =
  /**
   * The building stands still in each round until the program has answered. The
   * same program then gives the same run.
   */
  | 'in-step'
  /**
   * The building waits for nothing, as real hardware does. It uses the newest
   * answer. This is for a building that runs in real time.
   */
  | 'free-running'

/** A tour of the whole building. */
export type Tour = {
  name: string
  stops: TourStop[]
}

/**
 * One stop of a tour of a building. The building goes back to how it was before each of
 * them, and when the tour ends.
 */
export type TourStop = {
  title: string
  /**
   * What there is to see, in plain words. As in a caption of the film view, the id of a
   * point in braces stands for its true value now, for example `{outdoor/temperature}`.
   */
  text: string
  /** The seconds until the tour goes on by itself. */
  duration_s: number
  /** Simulated seconds for each second, from 1 to 600. It is 1 without this. */
  speed?: number
  /** What is highlighted and cut open. */
  view?: ShotView
  /**
   * Where the camera goes. Without it, all of what `view` opens up is in the picture, or
   * else the whole building.
   */
  camera?: CameraPlace
  /** What happens at the stop, as in a shot of the film view. */
  events?: ShotEvent[]
}

/** The tours of a building. */
export type Tours = {
  /** Shows how the systems of the building depend on each other. */
  building?: Tour
  /** Shows what the BMS does. */
  bms?: Tour
}

export type Trees =
  | 'spruce' | 'birch' | 'none'
  /** Spruces and birches. */
  | 'mixed'

export type Value = boolean | number

export type WallCover = 'brick' | 'concrete' | 'plank' | 'plaster' | 'sheet-metal'

/** The weather outdoors, as it is. */
export type WeatherNow = {
  /**
   * The real weather that was chosen. `null` when the outdoor temperature can only be
   * set by hand.
   */
  real: RealWeather | null
  /**
   * The outdoor temperature that is set by hand, in °C. The temperature may still be on
   * its way there. `null` when it follows the real weather.
   */
  by_hand: number | null
  /**
   * The date and time that the weather is from. The date of real weather can differ
   * from the simulated one.
   */
  time: string
  /** °C. */
  temperature: number
  /** The relative humidity, in %. */
  humidity: number
  /** m/s. */
  wind_speed: number
  /** All sun on level ground, in W/m². */
  global_sun: number
  /** Straight from the sun on a surface that faces it, in W/m². */
  direct_sun: number
  /** From the rest of the sky on level ground, in W/m². */
  diffuse_sun: number
  /** In mm in an hour. */
  rain: number
  /** As water, in mm in an hour. */
  snowfall: number
  /** How much of the sky they cover, in %. Calculated from the sun. */
  clouds: number
  /** How deep the snow lies on open ground, in cm. Calculated from what fell and melted. */
  snow_depth: number
}

/** Real weather for every hour of a year, in one place. */
export type WeatherYear = {
  id: Id
  place: string
  first_day: string
  last_day: string
  /**
   * Who the data is from, under which licence, and what was changed. It must be shown
   * wherever the weather is used.
   */
  credit: string
}

/** The hours at which a room is in use. A day that is left out is closed. */
export type Week = {
  monday?: Hours
  tuesday?: Hours
  wednesday?: Hours
  thursday?: Hours
  friday?: Hours
  saturday?: Hours
  sunday?: Hours
}

/**
 * A window in a side.
 *
 * In a wall, `offset_m` runs from its west or south end and `sill_m` is the
 * height above the floor. In a floor or ceiling, `offset_m` runs from the west
 * and `sill_m` from the south.
 */
export type Window = {
  /** The id of a window type. */
  window_type: Id
  offset_m: number
  sill_m: number
  /** Outer measure of the frame. */
  width_m: number
  /** Outer measure of the frame. */
  height_m: number
  /** What keeps the sun out. */
  shading?: Shading
}

/** A kind of window: panes of glass with a gas gap between each pair, in a frame. */
export type WindowType = {
  id: Id
  name: string
  /** From the outside to the room. */
  panes: Pane[]
  /** From the outside to the room, one fewer than the panes. */
  gaps: Gap[]
  frame: Frame
  /**
   * The share of the sun's heat that gets into the room through the glass, when the
   * sun shines straight at it (EN 410). A building with a location must have this.
   */
  g_value?: number
}

/** What someone asks for at one priority. */
export type WrittenPriority = {
  /**
   * From 1, the strongest, to 16. Everyone who cannot choose one has 16, for example a
   * program that speaks Modbus.
   */
  priority: number
  value: Value
  /** `You`, or a network address. */
  who: string
}

/** What is wrong with something that a program said. */
export type Wrong = {
  /**
   * The field, for example `actuators.heater`. It is left out when the whole
   * message is wrong.
   */
  field?: string
  message: string
}
