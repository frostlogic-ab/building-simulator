// Made from bms/src/api/protocol.rs. Do not change it here. To write it again:
// cargo run -p bsim-bms --example write_bms_api_types

/** The client offers this subprotocol, and the key as a second one. */
export const SUBPROTOCOL = 'building-simulator-bms'

export type Access = 'read' | 'read-write'

export type Action = 'read' | 'write'

/**
 * The address list of one device, as in its file. A list may say more than the BMS needs, so
 * other fields are allowed.
 */
export type AddressList = {
  device: string
  name: string
  protocol: Protocol
  host: string
  port: number
  /** Of a BACnet device. */
  device_number?: number
  /** Of a device behind a Modbus gateway. */
  unit_number?: number
  points: PointAddress[]
}

export type Alarm = {
  id: string
  text: string
  priority: Priority
  device: string
  /** It is left out when the device does not answer. */
  point?: PointId
  state: AlarmState
  /** When the BMS found the cause. */
  since_ms: number
  /** Why the device did not accept the acknowledge. The alarm is active again then. */
  refusal?: string
}

export type AlarmState =
  /** The cause is there, and nobody has acknowledged it. */
  | 'active'
  /** The cause is gone, and nobody has acknowledged it. */
  | 'back-to-normal'
  /** A person has seen it. It leaves the list when the cause is gone. */
  | 'acknowledged'

/** What a person can compare before trusting a device. */
export type Certificate = {
  /** The SHA-256 digest, in 64 hexadecimal digits. No other certificate has the same. */
  fingerprint: string
  /** Whom it is for, in its own words. */
  name: string
  /** In milliseconds since 1970. */
  valid_from_ms: number
  valid_until_ms: number
}

/** What a client sends: one command. */
export type ClientMessage = {
  /** Chosen by the client. The answer has the same one. */
  id: number
  command: Command
}

/** What a client can ask for. */
export type Command =
  /**
   * Writes a setpoint at the next reading, for example that of the room. One that
   * the BMS adjusts itself is refused.
   */
  | {
    type: 'set-setpoint'
    point: PointId
    value: number
  }
  /**
   * Takes back what the BMS has written to a point, at the next reading. What the next one
   * in the order of priorities asks for is then in force. Only a BACnet device has
   * priorities, and one that the BMS adjusts itself is refused.
   */
  | {
    type: 'let-go'
    point: PointId
  }
  /**
   * Replaces the whole week. It is stored in `control.json`, and counts from the
   * next reading.
   */
  | {
    type: 'set-schedule'
    schedule: Schedule
  }
  /**
   * Makes the heating water this much warmer at every outdoor temperature than the
   * curve says. It is stored in `control.json`, as the next two are.
   */
  | {
    type: 'shift-heating-curve'
    shift_k: number
  }
  /** Makes the setpoint of every room this much higher than its own one. */
  | {
    type: 'shift-rooms'
    shift_k: number
  }
  /** Lets the rooms be this much colder while nobody is there. */
  | {
    type: 'set-night-setback'
    setback_k: number
  }
  /**
   * A person has seen the alarm with this id. If its device wants to know, it is
   * written there at the next reading.
   */
  | {
    type: 'acknowledge'
    alarm: string
  }
  /** Asks for the stored values of a point. The answer is a `trend`. */
  | {
    type: 'get-trend'
    point: PointId
    /** The first time. Without it, from the oldest value. */
    from_ms?: number
    /** The last time. Without it, to the newest value. */
    to_ms?: number
  }
  /**
   * Searches the BACnet network for devices, and asks each what points it has. The answer is
   * `found`. It takes a few seconds, and the BMS goes on in the meantime.
   */
  | {
    type: 'find-devices'
  }
  /**
   * Asks an OPC UA server for its points. The answer is `found`, with one device, or
   * `untrusted`. The BMS goes on in the meantime.
   */
  | {
    type: 'browse-server'
    /** For example `127.0.0.1:4840` or `opc.tcp://127.0.0.1:4840`. */
    address: string
  }
  /**
   * A person has compared the certificate of an OPC UA device, and it is right. The BMS trusts
   * it from the next reading on, also after its next start.
   */
  | {
    type: 'trust-certificate'
    /** That of a certificate that the BMS has told of. */
    fingerprint: string
  }

/** How the BMS holds the rooms at their temperature. */
export type Control = {
  schedule: Schedule
  /** What the schedule says now. */
  period: Period
  /** The one room of the unit. It is left out when there are `rooms`. */
  room_temperature?: PointId
  /** What that room should be. This is the one to change. */
  room_setpoint?: PointId
  unit_on: PointId
  unit_running: PointId
  /** What the BMS adjusts. */
  supply_air_setpoint: PointId
  /** How warm the heating water is. It is left out when the BMS does not decide that. */
  heating_curve?: HeatingCurve
  /** The rooms whose setpoints the BMS decides. They are left out when there are none. */
  rooms?: Rooms
}

/** How warm the water has to be at one outdoor temperature. */
export type CurvePoint = {
  outdoor_c: number
  supply_c: number
}

/** How a value is sent, as the protocol calls it. */
export type DataType = RegisterType | VariableType

export type Device = {
  id: string
  name: string
  protocol: Protocol
  /** For example `127.0.0.1:5021`. For a BACnet device it is that of its router. */
  address: string
  /** The number of a BACnet device. */
  device_number?: number
  /** The unit number of a device behind a Modbus gateway, whose address it has. */
  unit_number?: number
  points: Point[]
}

export type DeviceState = {
  contact: Quality
  /** What went wrong at the last reading. */
  problem?: string
  /**
   * The certificate of an OPC UA device that nobody has said yes to. The BMS does not speak
   * with the device until then.
   */
  certificate?: Certificate
}

/** How the BMS sets the heating water by the outdoor temperature. */
export type HeatingCurve = {
  /** Where the outdoor temperature is read. */
  outdoor_temperature: PointId
  /** What the BMS adjusts. */
  supply_setpoint: PointId
  /** How much warmer the water is than the settings say, in K. */
  shift_k: number
  /**
   * The corners of the curve as it counts, with its shift and within its limits, from
   * the coldest outdoor temperature to the mildest. Beyond them it goes on level.
   */
  line: CurvePoint[]
  /**
   * Where on the curve the BMS is. It stays there while the weather station is
   * silent. It is left out until that has answered.
   */
  now?: CurvePoint
}

/** The hours of one day. Each time is on a clock on the wall, from `00:00` to `24:00`. */
export type Hours = {
  /** When the unit starts, so that the room is ready in time. */
  unit_start: string
  /** When people come. */
  start: string
  /** When people leave, and the unit stops. */
  end: string
}

export type Kind =
  | 'number'
  /** 0 for off and 1 for on. */
  | 'switch'

/** What was said, as the protocol has it. */
export type Message = {
  protocol: 'modbus-tcp'
  action: Action
  table: Table
  /** The first register, from 0 in each table. */
  address: number
  /** How many registers. */
  count: number
  /**
   * What the registers hold, as they were sent. It is left out when there was no
   * good answer to a read.
   */
  registers?: number[]
} | {
  protocol: 'bacnet-ip'
  service: Service
  /**
   * Those that it is about, with their present values. There are none in a search for the
   * device.
   */
  objects: ObjectValue[]
  /** Of a write. */
  priority?: number
} | {
  protocol: 'opc-ua'
  service: OpcUaService
  /**
   * Those that it is about, with their values. There are none when it is about the
   * connection.
   */
  nodes: NodeValue[]
}

/** A variable of an OPC UA device. */
export type NodeValue = {
  node_id: string
  /** What was read or written. It is left out when nothing was read. */
  value?: Value
}

/** The types of BACnet objects that can be points. An input can only be read. */
export type ObjectType = 'analog-input' | 'analog-output' | 'analog-value' | 'binary-input' | 'binary-output' | 'binary-value' | 'multi-state-input' | 'multi-state-output' | 'multi-state-value'

/** An object of a BACnet device. */
export type ObjectValue = {
  object_type: ObjectType
  instance: number
  /**
   * What was read or written. It is left out when nothing was read, and when a write lets go
   * of the object.
   */
  value?: Value
}

/** The names that the standard has for the requests. */
export type OpcUaService =
  | 'get-endpoints' | 'create-session' | 'create-subscription' | 'create-monitored-items' | 'read' | 'write'
  /** The device says which values have changed. */
  | 'publish'

/** What the building is used for at some time. */
export type Period =
  | 'open'
  /** Nobody is there, and the unit is stopped. */
  | 'closed'
  /** Nobody is there yet, but the unit runs. */
  | 'warm-up'

/** Where a point is in its device. */
export type Place =
  /** Over Modbus. */
  | {
    type: 'register'
    table: Table
    /** The number that is sent, from 0 in each table. */
    address: number
  }
  /** Over BACnet. The value is its present value. */
  | {
    type: 'object'
    object_type: ObjectType
    instance: number
  }
  /** Over OPC UA. */
  | {
    type: 'node'
    /** For example `ns=2;s=supply-air`. */
    node_id: string
    /** What is written there. */
    data_type: VariableType
  }

export type Point = {
  id: PointId
  writable: boolean
  place: Place
  /** What a number can be. A switch has none. */
  range?: Range
}

/** One point in an [`AddressList`]. */
export type PointAddress = {
  point: string
  access: Access
  /** This and the next one are for Modbus, with the data type and the scale. */
  table?: Table
  address?: number
  /** Of a register, or of a variable over OPC UA. */
  data_type?: DataType
  /** The value is what the register holds times this. */
  scale?: number
  /** This and the next one are for BACnet. */
  object_type?: ObjectType
  instance?: number
  /** For OPC UA, with the data type. For example `ns=2;s=supply-air`. */
  node_id?: string
  kind: Kind
  unit: string | null
  min: number
  max: number
}

/** A point of a device, for example "ahu-1/supply-air". */
export type PointId = string

export type PointState = {
  /** If the value could be read lately. It is an old one when this is `silent`. */
  contact: Quality
  /** The last value that was read. It is left out when there never was one. */
  value?: Value
  /** When it was read. */
  read_at_ms?: number
  /**
   * What the BMS wants it to be. The value differs while that is not written yet,
   * or when someone else has changed it.
   */
  asked_for?: Value
  /** Why the device did not accept what the BMS wants. */
  refusal?: string
}

/** How much an alarm matters. */
export type Priority = 'high' | 'low'

/** The devices of the building, and what is stored. */
export type Project = {
  name: string
  time_zone: TimeZone
  /** From one reading to the next, in the time of the BMS. */
  poll_interval_s: number
  devices: Device[]
  /** Left out when nothing is stored. */
  trends?: Trends
}

export type Protocol = 'modbus-tcp' | 'bacnet-ip' | 'opc-ua'

/** How much a value can be trusted. */
export type Quality =
  /** It could be read lately. */
  | 'online'
  /**
   * It could not be read for the set number of tries. The value is old, if
   * there is one.
   */
  | 'silent'
  /** It has not been read yet, and not been tried often enough to be silent. */
  | 'never-read'

/** The unit of a number, and its limits. */
export type Range = {
  unit?: string
  min: number
  max: number
  /** The smallest difference that the BMS makes, for example 0.1. */
  step: number
}

/** How the bits of a register are to be read. */
export type RegisterType = 'int16'

/** A request to a device, and its answer. Or a notice from a device that a value has changed. */
export type Request = {
  /** Counts all requests, from 1. */
  number: number
  time_ms: number
  device: string
  /**
   * Where it came from, for example `127.0.0.1:50354`. The device knows the BMS by
   * this address. It is left out when there was no connection.
   */
  from?: string
  message: Message
  /** Whether the device answered at all. It also does that to refuse a request. */
  answered: boolean
  /** Why it did not succeed. */
  problem?: string
}

export type Room = {
  name: string
  temperature: PointId
  /** What the BMS adjusts. */
  setpoint: PointId
  /** If people work there. A room without them is as warm at night as by day. */
  occupied: boolean
}

/** How warm the BMS wants the rooms. */
export type Rooms = {
  mode: RoomsMode
  /** How much higher every setpoint is than that of the room itself, in K. */
  shift_k: number
  /** How much colder the rooms may be while nobody is there, in K. */
  night_setback_k: number
  /** How long before people come the rooms get the setpoints of the day. */
  warm_up_h: number
  rooms: Room[]
}

/** Which setpoints the rooms have now. */
export type RoomsMode =
  | 'day'
  /** Nobody is there, and the rooms may be colder. */
  | 'night'
  /** Nobody is there yet, but the rooms have the setpoints of the day. */
  | 'warm-up'

/** The hours of a week. A day that is left out is closed. */
export type Schedule = {
  monday?: Hours
  tuesday?: Hours
  wednesday?: Hours
  thursday?: Hours
  friday?: Hours
  saturday?: Hours
  sunday?: Hours
}

/** What the BMS sends. */
export type ServerMessage =
  /**
   * What the BMS was told about the building. It is the first message, and is
   * sent once.
   */
  | Project & {
    type: 'project'
  }
  /**
   * What the BMS knows now. The first one has everything, and the others what
   * changed since the last one.
   */
  | State & {
    type: 'state'
  }
  /** The command with this id was accepted. */
  | {
    type: 'accepted'
    id: number
  }
  /** The command with this id was refused, and the BMS goes on as before. */
  | {
    type: 'refused'
    id: number
    reason: string
  }
  /**
   * The stored values that the command with this id asked for, the oldest first.
   * There are none for the time that a device was silent or the BMS was stopped.
   */
  | {
    type: 'trend'
    id: number
    times_ms: number[]
    /** One for each time. A switch is 0 or 1. */
    values: number[]
  }
  /**
   * The devices that the command with this id found, in the order of their numbers. Those
   * that the BMS has already are here too. Each is as its file in the project would be, but
   * the BMS changes no project itself.
   */
  | {
    type: 'found'
    id: number
    devices: AddressList[]
  }
  /**
   * The server that the command with this id asks for has a certificate that nobody has said
   * yes to. After that, the same command can find its points.
   */
  | {
    type: 'untrusted'
    id: number
    certificate: Certificate
  }

/** The names that the standard has for the requests. */
export type Service =
  | 'who-is' | 'read-property' | 'read-property-multiple' | 'subscribe-cov' | 'subscribe-cov-property' | 'write-property'
  /** The device says that a value has changed. */
  | 'cov-notification'

/** What the BMS knows after a reading or a command. */
export type State = {
  /** The time of the last reading. `null` before the first one. */
  time_ms: number | null
  /** The devices that changed. */
  devices: Record<string, DeviceState>
  /** The points that changed, each with all that is known about it. */
  points: Record<string, PointState>
  /**
   * How the BMS runs the building, if that changed. Never there when it only
   * reads.
   */
  control?: Control
  /** The whole alarm list, the oldest first, if anything in it changed. */
  alarms?: Alarm[]
  /**
   * The new requests on the network, the oldest first. Only the last 200 are
   * kept, so at a high speed some are left out.
   */
  requests: Request[]
}

/** A table of Modbus registers. Each has addresses of its own. */
export type Table = 'input' | 'holding'

/** Where a time has to be shown to be the one on the wall of the building. */
export type TimeZone =
  /** In UTC. The time is that of a simulated building, which has no time zone. */
  | 'utc'
  /** In the time zone of this computer. The time is that of its clock. */
  | 'computer'

/** What is stored. */
export type Trends = {
  points: PointId[]
  /** From one stored value to the next. */
  interval_s: number
  keep_days: number
}

/** A value in the unit of its point. */
export type Value = number | boolean

/** The types of OPC UA variables that can be points. */
export type VariableType = 'Boolean' | 'SByte' | 'Byte' | 'Int16' | 'UInt16' | 'Int32' | 'UInt32' | 'Int64' | 'UInt64' | 'Float' | 'Double'
