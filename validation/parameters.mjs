// Takes the values the reference models need from a building folder, in the
// units of the building files, and writes them as a Modelica package.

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

/** @returns {Parameter[]} */
export function readParameters(buildingFolder) {
  const read = (file) => JSON.parse(readFileSync(join(buildingFolder, file), "utf8"));
  return parametersOf({
    building: read("building.json"),
    rooms: read("rooms.json").rooms,
    ...read("constructions.json"),
    equipment: read("equipment.json").equipment,
  });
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

  // The room model joins the floor with the ceiling of the same-temperature
  // room below, and halves the inner walls (see Room.mo).
  const floorLayers = byId(constructions, floor.construction).layers;
  const ceilingLayers = byId(constructions, ceiling.construction).layers;
  const wallLayers = byId(constructions, north.construction).layers;
  need(sameLayers(floorLayers, ceilingLayers.toReversed()), "the ceiling is the floor from below");
  need(sameLayers(wallLayers, wallLayers.toReversed()), "the inner wall is the same from both sides");

  const windowTypes = new Set(south.windows.map((window) => window.window_type));
  need(windowTypes.size === 1, "all windows have the same type");
  const windowType = byId(window_types, [...windowTypes][0]);
  need(
    windowType.gaps.every((gap) => gap.gas === "argon"),
    "the window gaps are filled with argon",
  );

  const layers = (name, id) => {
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
  };
  const windowTypeColumn = (name, unit, part, field) => ({
    name,
    unit,
    value: windowType[part].map((item) => item[field]),
    from: `constructions.json ${windowType.id} ${part} ${field}`,
  });
  const device = (name, unit, id, group, key) => ({
    name,
    unit: MODELICA_UNITS[unit],
    value: valueOf(byId(equipment, id)[group][key], unit),
    from: `equipment.json ${id} ${key}`,
  });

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
    ...layers("outsideWall", south.construction),
    ...layers("innerWall", north.construction),
    ...layers("floor", floor.construction),
    windowTypeColumn("paneThickness", "m", "panes", "thickness_m"),
    windowTypeColumn("paneConductivity", "W/(m.K)", "panes", "conductivity_w_mk"),
    windowTypeColumn("paneEmissivityOutside", "1", "panes", "emissivity_outside"),
    windowTypeColumn("paneEmissivityInside", "1", "panes", "emissivity_inside"),
    windowTypeColumn("gapThickness", "m", "gaps", "thickness_m"),
    windowTypeColumn("gapArgonShare", "1", "gaps", "gas_share"),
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
    device("airFlow", "l/s", "ahu-1", "sizes", "air-flow"),
    device("heatRecovery", "%", "ahu-1", "sizes", "heat-recovery"),
    device("coilPower", "kW", "ahu-1", "sizes", "coil-power"),
    device("coilAirIn", "°C", "ahu-1", "sizes", "coil-air-in"),
    device("coilWaterIn", "°C", "ahu-1", "sizes", "coil-water-in"),
    device("coilWaterOut", "°C", "ahu-1", "sizes", "coil-water-out"),
    device("coilWaterVolume", "l", "ahu-1", "sizes", "coil-water-volume"),
    device("coilMetalMass", "kg", "ahu-1", "sizes", "coil-metal-mass"),
    device("supplyAirSetpoint", "°C", "ahu-1", "settings", "supply-air-setpoint"),
    device("roomSetpoint", "°C", "room-unit-1", "settings", "setpoint"),
    device("heatingSupplyTemperature", "°C", "heat-source-1", "settings", "supply-temperature"),
  ];
}

/** The Modelica package `Building`, with the values as constants. */
export function toModelica(parameters) {
  const constants = parameters.map(({ name, unit, value, from }) => {
    const size = Array.isArray(value) ? `[${value.length}]` : "";
    const each = size && "each ";
    return `  constant Real ${name}${size}(${each}unit = "${unit}") = ${formatValue(value)}\n    "${from}";`;
  });
  return `within BuildingSimulatorReference;
package Building "Values from buildings/one-room. Written by validation/run-reference.mjs, do not edit"
${constants.join("\n")}
end Building;
`;
}

export function formatValue(value) {
  return Array.isArray(value) ? `{${value.join(", ")}}` : String(value);
}

const MODELICA_UNITS = { "°C": "degC", "l/s": "l/s", "%": "%", kW: "kW", l: "l", kg: "kg" };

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
