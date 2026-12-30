// Takes the values the reference models need from a building folder or from the
// equipment library, in the units of those files, and writes them as a Modelica package.

import { readFileSync } from "node:fs";
import { join } from "node:path";
import { isDeepStrictEqual } from "node:util";

/**
 * @typedef {object} Parameter
 * @property {string} name name in the Modelica package
 * @property {string} unit
 * @property {number | number[]} value
 * @property {string} from file and place in the building folder
 */

/** What has reference models, its folder, and the Modelica package that holds its values. */
export const BUILDINGS = {
  "one-room": { folder: "buildings/one-room", modelicaPackage: "Building", parametersOf },
  "two-rooms": { folder: "buildings/two-rooms", modelicaPackage: "TwoRooms", parametersOf: parametersOfTwoRooms },
  // Not a building: what each piece of equipment that cools has before someone changes it.
  equipment: { folder: "equipment", modelicaPackage: "CoolingEquipment", parametersOf: parametersOfCooling },
};

/** @returns {Parameter[]} */
export function readParameters(repository, name) {
  return BUILDINGS[name].parametersOf(readBuilding(repository, name));
}

/** The files of a building in `buildings/`, with the types of equipment that the models need. */
export function readBuilding(repository, name) {
  const readJson = (...path) => JSON.parse(readFileSync(join(repository, ...path), "utf8"));
  if (name === "equipment") {
    const type = (id) => [id, readJson("equipment", id, "equipment.json")];
    return { types: Object.fromEntries(["room-cooler", "dry-cooler", "buffer-tank"].map(type)) };
  }
  const read = (file) => readJson("buildings", name, file);
  const type = (id) => [id, readJson("equipment", id, "equipment.json")];
  return {
    building: read("building.json"),
    rooms: read("rooms.json").rooms,
    ...read("constructions.json"),
    equipment: read("equipment.json").equipment,
    types: Object.fromEntries(["radiator", "district-heating-substation"].map(type)),
  };
}

/** @returns {Parameter[]} */
export function parametersOf({ building, rooms, constructions, window_types, equipment }) {
  need(rooms.length === 1, "the building has exactly one room");
  const room = rooms[0];
  const { floor, ceiling, north, east, south, west } = room.sides;
  need(south.faces === "outdoor", "the south wall faces the outdoors");
  const inner = [floor, ceiling, north, east, west];
  need(
    inner.every((side) => side.faces === "same-temperature" && !side.windows?.length),
    "every side but the south wall faces a space with the same temperature and has no windows",
  );
  need(
    [east, west].every((side) => side.construction === north.construction),
    "the three inner walls have the same construction",
  );

  needSymmetry(constructions, room);
  const windowType = theWindowType(window_types, south.windows);

  return [
    {
      name: "outdoorTemperature",
      unit: "degC",
      value: valueOf(building.settings["outdoor-temperature"], "°C"),
      from: "building.json outdoor-temperature",
    },
    ...["width", "depth", "height"].map((size) => ({
      name: `room${size[0].toUpperCase()}${size.slice(1)}`,
      unit: "m",
      value: room.size[`${size}_m`],
      from: `rooms.json ${room.id} ${size}_m`,
    })),
    ...["width", "height"].map((size) => ({
      name: `window${size[0].toUpperCase()}${size.slice(1)}`,
      unit: "m",
      value: south.windows.map((window) => window[`${size}_m`]),
      from: `rooms.json ${room.id} south windows ${size}_m`,
    })),
    ...layers(constructions, "outsideWall", south.construction),
    ...layers(constructions, "innerWall", north.construction),
    ...layers(constructions, "floor", floor.construction),
    ...glazing(windowType),
    device(equipment, "airFlow", "l/s", "ahu-1", "sizes", "air-flow"),
    device(equipment, "heatRecovery", "%", "ahu-1", "sizes", "heat-recovery"),
    device(equipment, "coilPower", "kW", "ahu-1", "sizes", "coil-power"),
    device(equipment, "coilAirIn", "°C", "ahu-1", "sizes", "coil-air-in"),
    device(equipment, "coilWaterIn", "°C", "ahu-1", "sizes", "coil-water-in"),
    device(equipment, "coilWaterOut", "°C", "ahu-1", "sizes", "coil-water-out"),
    device(equipment, "coilWaterVolume", "l", "ahu-1", "sizes", "coil-water-volume"),
    device(equipment, "coilMetalMass", "kg", "ahu-1", "sizes", "coil-metal-mass"),
    device(equipment, "supplyAirSetpoint", "°C", "ahu-1", "settings", "supply-air-setpoint"),
    device(equipment, "roomSetpoint", "°C", "room-unit-1", "settings", "setpoint"),
    device(equipment, "heatingSupplyTemperature", "°C", "heat-source-1", "settings", "supply-temperature"),
  ];
}

/** Two rooms in a row with a radiator each, and the substation that warms them. */
function parametersOfTwoRooms({ building, rooms, constructions, window_types, equipment, types }) {
  need(rooms.length === 2, "the building has exactly two rooms");
  const [office, corner] = rooms;
  for (const room of rooms) needSymmetry(constructions, room);
  need(
    office.sides.east.faces.room === corner.id && corner.sides.west.faces.room === office.id,
    "the second room is east of the first",
  );
  const outside = [office.sides.south, corner.sides.south, corner.sides.east];
  need(
    outside.every(({ faces }) => faces === "outdoor"),
    "the south walls and the east wall of the second room face the outdoors",
  );
  const inner = (room, ...names) => names.map((name) => room.sides[name]);
  need(
    [...inner(office, "floor", "ceiling", "north", "west"), ...inner(corner, "floor", "ceiling", "north")].every(
      ({ faces, windows }) => faces === "same-temperature" && !windows?.length,
    ),
    "all other sides face a space with the same temperature and have no windows",
  );
  const same = (sides) => new Set(sides.map((side) => side.construction)).size === 1;
  need(same(outside), "the outside walls have the same construction");
  need(
    same([...inner(office, "north", "west", "east"), ...inner(corner, "north", "west")]) &&
      same([office.sides.floor, corner.sides.floor]),
    "the inner walls have the same construction, and the floors too",
  );
  need(!inner(office, "east")[0].windows?.length, "the wall between the rooms has no windows");
  need(
    rooms.every((room) => !room.in_use),
    "nobody is in the rooms, and nothing gives heat there but the radiators",
  );
  const windowType = theWindowType(window_types, outside.flatMap((side) => side.windows));
  need(
    outside.flatMap((side) => side.windows).every((window) => !window.shading),
    "no window has a blind or an overhang",
  );
  need(
    rooms.every((room, i) => byId(equipment, `radiator-${i + 1}`).room === room.id),
    "radiator-1 is in the first room and radiator-2 in the second",
  );

  const size = (name, unit, id, key) => device(equipment, name, unit, id, "sizes", key);
  const setting = (name, unit, id, key) => device(equipment, name, unit, id, "settings", key);
  /** A size that every piece of equipment of a type has. */
  const typical = (name, unit, type, part, key) => ({
    name,
    unit: MODELICA_UNITS[unit],
    value: valueOf(byId(types[type].body, part).sizes[key], unit),
    from: `equipment/${type}/equipment.json ${part} ${key}`,
  });
  const ofRooms = (name, field) => ({
    name,
    unit: "m",
    value: rooms.map((room) => room.size[field]),
    from: `rooms.json ${field} of each room`,
  });
  const ofWindows = (name, room, side, field) => ({
    name,
    unit: "m",
    value: room.sides[side].windows.map((window) => window[field]),
    from: `rooms.json ${room.id} ${side} windows ${field}`,
  });
  const ofRadiators = (name, unit, key) => ({
    name,
    unit: MODELICA_UNITS[unit],
    value: rooms.map((_, i) => valueOf(byId(equipment, `radiator-${i + 1}`).sizes[key], unit)),
    from: `equipment.json ${key} of each radiator`,
  });
  const placed = (name, unit, key) => ({
    name,
    unit,
    value: building.location[key],
    from: `building.json location ${key}`,
  });
  const from = building.weather.from;

  return [
    {
      name: "outdoorTemperature",
      unit: "degC",
      value: valueOf(building.settings["outdoor-temperature"], "°C"),
      from: "building.json outdoor-temperature",
    },
    placed("latitude", "deg", "latitude_deg"),
    placed("longitude", "deg", "longitude_deg"),
    placed("hoursAheadOfUtc", "h", "utc_offset_h"),
    {
      name: "weatherStart",
      unit: "d",
      value: (Date.parse(from) - Date.parse(`${from.slice(0, 4)}-01-01`)) / 86_400_000,
      from: "building.json weather from, in days after 1 January",
    },
    ofRooms("roomWidth", "width_m"),
    ofRooms("roomDepth", "depth_m"),
    ofRooms("roomHeight", "height_m"),
    ofWindows("officeSouthWindowWidth", office, "south", "width_m"),
    ofWindows("officeSouthWindowHeight", office, "south", "height_m"),
    ofWindows("cornerSouthWindowWidth", corner, "south", "width_m"),
    ofWindows("cornerSouthWindowHeight", corner, "south", "height_m"),
    ofWindows("cornerEastWindowWidth", corner, "east", "width_m"),
    ofWindows("cornerEastWindowHeight", corner, "east", "height_m"),
    ...layers(constructions, "outsideWall", office.sides.south.construction),
    ...layers(constructions, "innerWall", office.sides.north.construction),
    ...layers(constructions, "floor", office.sides.floor.construction),
    ...glazing(windowType),
    {
      name: "gValue",
      unit: "1",
      value: windowType.g_value,
      from: `constructions.json ${windowType.id} g_value`,
    },
    setting("roomSetpoint", "°C", "room-unit-1", "setpoint"),
    ofRadiators("radiatorPower", "kW", "power"),
    ofRadiators("radiatorValveKvs", "m³/h", "valve-kvs"),
    typical("radiatorWaterIn", "°C", "radiator", "radiator", "water-in"),
    typical("radiatorWaterOut", "°C", "radiator", "radiator", "water-out"),
    typical("radiatorRoom", "°C", "radiator", "radiator", "room"),
    typical("radiatorPressureDrop", "kPa", "radiator", "radiator", "water-pressure-drop"),
    typical("radiatorExponent", "1", "radiator", "radiator", "exponent"),
    typical("radiatorRadiation", "%", "radiator", "radiator", "radiation"),
    typical("radiatorWaterContent", "l/kW", "radiator", "radiator", "water-content"),
    typical("radiatorMetalContent", "kg/kW", "radiator", "radiator", "metal-content"),
    size("heatingPower", "kW", "substation-1", "heating-power"),
    size("districtWaterIn", "°C", "substation-1", "district-water-in"),
    size("districtWaterOut", "°C", "substation-1", "district-water-out"),
    size("buildingWaterIn", "°C", "substation-1", "building-water-in"),
    size("buildingWaterOut", "°C", "substation-1", "building-water-out"),
    size("exchangerWaterVolume", "l", "substation-1", "exchanger-water-volume"),
    size("exchangerMetalMass", "kg", "substation-1", "exchanger-metal-mass"),
    ...["primary", "secondary"].map((side) =>
      typical(
        `${side}PressureDrop`,
        "kPa",
        "district-heating-substation",
        "heat-exchanger",
        `${side}-pressure-drop`,
      ),
    ),
    size("controlValveKvs", "m³/h", "substation-1", "control-valve-kvs"),
    size("districtValveKvs", "m³/h", "substation-1", "shut-off-valve-kvs"),
    size("heatMeterKvs", "m³/h", "substation-1", "heat-meter-kvs"),
    size("pumpFlow", "l/s", "substation-1", "pump-flow"),
    size("pumpPressure", "kPa", "substation-1", "pump-pressure"),
    setting("supplySetpoint", "°C", "substation-1", "supply-setpoint"),
    setting("districtHighest", "°C", "district-heating-1", "highest-temperature"),
    setting("districtColdestOutdoor", "°C", "district-heating-1", "coldest-outdoor"),
    setting("districtLowest", "°C", "district-heating-1", "lowest-temperature"),
    setting("districtMildestOutdoor", "°C", "district-heating-1", "mildest-outdoor"),
    setting("districtPressure", "kPa", "district-heating-1", "pressure"),
    size("shutOffValveKvs", "m³/h", "shut-off-valve-1", "kvs"),
    size("bypassKvs", "m³/h", "bypass-1", "kvs"),
  ];
}

/**
 * The room models join the floor with the ceiling of the same-temperature room below, and halve
 * the inner walls (see Room.mo).
 */
function needSymmetry(constructions, { sides }) {
  const layersOf = (side) => byId(constructions, side.construction).layers;
  const [floor, ceiling, wall] = [sides.floor, sides.ceiling, sides.north].map(layersOf);
  need(sameLayers(floor, ceiling.toReversed()), "the ceiling is the floor from below");
  need(sameLayers(wall, wall.toReversed()), "the inner wall is the same from both sides");
}

function theWindowType(types, windows) {
  const ids = new Set(windows.map((window) => window.window_type));
  need(ids.size === 1, "all windows have the same type");
  const type = byId(types, [...ids][0]);
  need(
    type.gaps.every((gap) => gap.gas === "argon"),
    "the window gaps are filled with argon",
  );
  return type;
}

/** @returns {Parameter[]} */
function layers(constructions, name, id) {
  const column = (suffix, unit, field) => ({
    name: name + suffix,
    unit,
    value: byId(constructions, id).layers.map((layer) => layer[field]),
    from: `constructions.json ${id} ${field}`,
  });
  return [
    column("Thickness", "m", "thickness_m"),
    column("Conductivity", "W/(m.K)", "conductivity_w_mk"),
    column("Density", "kg/m3", "density_kg_m3"),
    column("HeatCapacity", "J/(kg.K)", "heat_capacity_j_kgk"),
  ];
}

/** @returns {Parameter[]} */
function glazing(windowType) {
  const column = (name, unit, part, field) => ({
    name,
    unit,
    value: windowType[part].map((item) => item[field]),
    from: `constructions.json ${windowType.id} ${part} ${field}`,
  });
  return [
    column("paneThickness", "m", "panes", "thickness_m"),
    column("paneConductivity", "W/(m.K)", "panes", "conductivity_w_mk"),
    column("paneEmissivityOutside", "1", "panes", "emissivity_outside"),
    column("paneEmissivityInside", "1", "panes", "emissivity_inside"),
    column("gapThickness", "m", "gaps", "thickness_m"),
    column("gapArgonShare", "1", "gaps", "gas_share"),
    {
      name: "frameAreaShare",
      unit: "1",
      value: windowType.frame.area_share,
      from: `constructions.json ${windowType.id} frame area_share`,
    },
    {
      name: "frameUValue",
      unit: "W/(m2.K)",
      value: windowType.frame.u_value_w_m2k,
      from: `constructions.json ${windowType.id} frame u_value_w_m2k`,
    },
  ];
}

/** @returns {Parameter} */
function device(equipment, name, unit, id, group, key) {
  return {
    name,
    unit: MODELICA_UNITS[unit],
    value: valueOf(byId(equipment, id)[group][key], unit),
    from: `equipment.json ${id} ${key}`,
  };
}

/** The coil of a room cooler, that of a dry cooler, and the tank for cold water. */
function parametersOfCooling({ types }) {
  const usual = (name, unit, type, key) => ({
    name,
    unit: MODELICA_UNITS[unit],
    value: valueOf(types[type].defaults.sizes[key], unit),
    from: `equipment/${type}/equipment.json default ${key}`,
  });
  const ofCoil = (name, type, key) => ({
    name,
    unit: "degC",
    value: valueOf(byId(types[type].body, "coil").sizes[key], "°C"),
    from: `equipment/${type}/equipment.json coil ${key}`,
  });
  const coil = (name, type) => [
    usual(`${name}Power`, "kW", type, "power"),
    usual(`${name}AirFlow`, "l/s", type, "air-flow"),
    ofCoil(`${name}AirIn`, type, "air-in"),
    ofCoil(`${name}WaterIn`, type, "water-in"),
    ofCoil(`${name}WaterOut`, type, "water-out"),
    usual(`${name}WaterVolume`, "l", type, "coil-water-volume"),
    usual(`${name}MetalMass`, "kg", type, "coil-metal-mass"),
  ];
  return [
    ...coil("roomCooler", "room-cooler"),
    ...coil("dryCooler", "dry-cooler"),
    usual("tankVolume", "l", "buffer-tank", "volume"),
    usual("tankHeight", "m", "buffer-tank", "height"),
    usual("tankHeatLoss", "W/K", "buffer-tank", "heat-loss"),
    usual("tankWaterFlow", "l/s", "buffer-tank", "water-flow"),
  ];
}

/** The Modelica package of a building, with the values as constants. */
export function toModelica(parameters, name) {
  const { folder, modelicaPackage } = BUILDINGS[name];
  const constants = parameters.map(({ name, unit, value, from }) => {
    const size = Array.isArray(value) ? `[${value.length}]` : "";
    const each = size && "each ";
    return `  constant Real ${name}${size}(${each}unit = "${unit}") = ${formatValue(value)}\n    "${from}";`;
  });
  return `within BuildingSimulatorReference;
package ${modelicaPackage} "Values from ${folder}. Written by validation/run-reference.mjs, do not edit"
${constants.join("\n")}
end ${modelicaPackage};
`;
}

export function formatValue(value) {
  return Array.isArray(value) ? `{${value.join(", ")}}` : String(value);
}

const MODELICA_UNITS = {
  "°C": "degC",
  "l/s": "l/s",
  "%": "%",
  kW: "kW",
  l: "l",
  kg: "kg",
  "m³/h": "m3/h",
  kPa: "kPa",
  "l/kW": "l/kW",
  "kg/kW": "kg/kW",
  m: "m",
  "W/K": "W/K",
  1: "1",
};

function need(condition, what) {
  if (!condition) throw new Error(`The reference models only fit a building where ${what}.`);
}

function byId(items, id) {
  const item = items.find((candidate) => candidate.id === id);
  need(item, `there is a "${id}"`);
  return item;
}

function valueOf(entry, unit) {
  need(entry?.unit === unit, `every used value has its expected unit, here ${unit}`);
  return entry.value;
}

function sameLayers(a, b) {
  const physical = (layers) => layers.map(({ material, source, ...values }) => values);
  return isDeepStrictEqual(physical(a), physical(b));
}
