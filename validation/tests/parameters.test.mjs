// The reference curves are only a proof if they were made with the values of
// the building the engine simulates.

import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

import { BUILDINGS, formatValue, readBuilding, readParameters, toModelica } from "../parameters.mjs";

const root = fileURLToPath(new URL("../..", import.meta.url));
const referenceFolder = join(root, "validation", "reference");
const names = Object.keys(BUILDINGS);
const modelicaFile = (name) =>
  join(root, "validation", "modelica", "BuildingSimulatorReference", `${BUILDINGS[name].modelicaPackage}.mo`);

const again = "run `node validation/run-reference.mjs` and commit the result";
const written = (parameters) =>
  parameters.map(({ name, unit, value }) => `${name} [${unit}] = ${formatValue(value)}`);

for (const name of names) {
  test(`the Modelica models use the values of ${BUILDINGS[name].folder}`, () => {
    const constants = readFileSync(modelicaFile(name), "utf8").matchAll(
      /constant Real (\w+)(?:\[\d+\])?\((?:each )?unit = "([^"]*)"\) = ([^\n]*)/g,
    );
    assert.deepEqual(
      [...constants].map(([, constant, unit, value]) => `${constant} [${unit}] = ${value}`),
      written(readParameters(root, name)),
      again,
    );
  });
}

test("every curve was made with the values of its building", () => {
  const files = readdirSync(referenceFolder).filter((file) => file.endsWith(".csv"));
  const used = new Set();
  for (const file of files) {
    const lines = readFileSync(join(referenceFolder, file), "utf8").split("\n");
    const folder = lines.map((line) => line.match(/^# Parameters from (.+):$/)?.[1]).find(Boolean);
    const building = names.find((name) => BUILDINGS[name].folder === folder);
    assert.ok(building, `${file} names no folder with models`);
    used.add(building);
    const noted = lines.filter((line) => line.startsWith("#   ")).map((line) => line.slice(4));
    assert.deepEqual(noted, written(readParameters(root, building)), `${file}: ${again}`);
  }
  assert.deepEqual([...used].sort(), [...names].sort());
});

test("every curve names its model, library version and units", () => {
  for (const file of readdirSync(referenceFolder)) {
    const lines = readFileSync(join(referenceFolder, file), "utf8").split("\n");
    assert.ok(lines.some((line) => /^# Model: BuildingSimulatorReference\.\w+/.test(line)), file);
    assert.ok(lines.some((line) => /^# Library: Modelica Buildings Library 14\.0\.0,/.test(line)), file);
    const header = lines.find((line) => !line.startsWith("#"));
    for (const column of header.split(",")) assert.match(column, /^\w+ \[[^\]]+\]$/, file);
  }
});

const valuesOf = (name) =>
  Object.fromEntries(readParameters(root, name).map((parameter) => [parameter.name, parameter.value]));

test("each value comes from its own place in buildings/one-room", () => {
  const values = valuesOf("one-room");
  const { building, rooms, constructions, window_types, equipment } = readBuilding(root, "one-room");
  const layers = (id, field) =>
    constructions.find((item) => item.id === id).layers.map((layer) => layer[field]);
  const device = (id) => equipment.find((item) => item.id === id);
  const { sizes, settings } = device("ahu-1");
  const [glass] = window_types;

  const expected = {
    outdoorTemperature: building.settings["outdoor-temperature"].value,
    roomWidth: rooms[0].size.width_m,
    roomDepth: rooms[0].size.depth_m,
    roomHeight: rooms[0].size.height_m,
    windowWidth: rooms[0].sides.south.windows.map((window) => window.width_m),
    windowHeight: rooms[0].sides.south.windows.map((window) => window.height_m),
    paneThickness: glass.panes.map((pane) => pane.thickness_m),
    paneConductivity: glass.panes.map((pane) => pane.conductivity_w_mk),
    paneEmissivityOutside: glass.panes.map((pane) => pane.emissivity_outside),
    paneEmissivityInside: glass.panes.map((pane) => pane.emissivity_inside),
    gapThickness: glass.gaps.map((gap) => gap.thickness_m),
    gapArgonShare: glass.gaps.map((gap) => gap.gas_share),
    frameAreaShare: glass.frame.area_share,
    frameUValue: glass.frame.u_value_w_m2k,
    airFlow: sizes["air-flow"].value,
    heatRecovery: sizes["heat-recovery"].value,
    coilPower: sizes["coil-power"].value,
    coilAirIn: sizes["coil-air-in"].value,
    coilWaterIn: sizes["coil-water-in"].value,
    coilWaterOut: sizes["coil-water-out"].value,
    coilWaterVolume: sizes["coil-water-volume"].value,
    coilMetalMass: sizes["coil-metal-mass"].value,
    supplyAirSetpoint: settings["supply-air-setpoint"].value,
    roomSetpoint: device("room-unit-1").settings.setpoint.value,
    heatingSupplyTemperature: device("heat-source-1").settings["supply-temperature"].value,
  };
  for (const [name, id] of [
    ["outsideWall", "outside-wall"],
    ["innerWall", "inner-wall"],
    ["floor", "floor"],
  ]) {
    expected[`${name}Thickness`] = layers(id, "thickness_m");
    expected[`${name}Conductivity`] = layers(id, "conductivity_w_mk");
    expected[`${name}Density`] = layers(id, "density_kg_m3");
    expected[`${name}HeatCapacity`] = layers(id, "heat_capacity_j_kgk");
  }
  assert.deepEqual(values, expected);
});

test("each value comes from its own place in buildings/two-rooms", () => {
  const values = valuesOf("two-rooms");
  const { building, rooms, constructions, window_types, equipment, types } = readBuilding(root, "two-rooms");
  const layers = (id, field) =>
    constructions.find((item) => item.id === id).layers.map((layer) => layer[field]);
  const device = (id) => equipment.find((item) => item.id === id);
  const windows = (room, side, field) => rooms[room].sides[side].windows.map((window) => window[field]);
  const radiators = (size) => ["radiator-1", "radiator-2"].map((id) => device(id).sizes[size].value);
  const sizeOf = (type, id) => types[type].body.find((part) => part.id === id).sizes;
  const radiator = sizeOf("radiator", "radiator");
  const exchanger = sizeOf("district-heating-substation", "heat-exchanger");
  const { sizes, settings } = device("substation-1");
  const network = device("district-heating-1").settings;
  const [glass] = window_types;

  const expected = {
    outdoorTemperature: building.settings["outdoor-temperature"].value,
    latitude: building.location.latitude_deg,
    longitude: building.location.longitude_deg,
    hoursAheadOfUtc: building.location.utc_offset_h,
    // 17 January is 16 days after the first.
    weatherStart: Number(building.weather.from.match(/^2019-01-(\d\d)$/)[1]) - 1,
    roomWidth: rooms.map((room) => room.size.width_m),
    roomDepth: rooms.map((room) => room.size.depth_m),
    roomHeight: rooms.map((room) => room.size.height_m),
    officeSouthWindowWidth: windows(0, "south", "width_m"),
    officeSouthWindowHeight: windows(0, "south", "height_m"),
    cornerSouthWindowWidth: windows(1, "south", "width_m"),
    cornerSouthWindowHeight: windows(1, "south", "height_m"),
    cornerEastWindowWidth: windows(1, "east", "width_m"),
    cornerEastWindowHeight: windows(1, "east", "height_m"),
    paneThickness: glass.panes.map((pane) => pane.thickness_m),
    paneConductivity: glass.panes.map((pane) => pane.conductivity_w_mk),
    paneEmissivityOutside: glass.panes.map((pane) => pane.emissivity_outside),
    paneEmissivityInside: glass.panes.map((pane) => pane.emissivity_inside),
    gapThickness: glass.gaps.map((gap) => gap.thickness_m),
    gapArgonShare: glass.gaps.map((gap) => gap.gas_share),
    frameAreaShare: glass.frame.area_share,
    frameUValue: glass.frame.u_value_w_m2k,
    gValue: glass.g_value,
    roomSetpoint: device("room-unit-1").settings.setpoint.value,
    radiatorPower: radiators("power"),
    radiatorValveKvs: radiators("valve-kvs"),
    radiatorWaterIn: radiator["water-in"].value,
    radiatorWaterOut: radiator["water-out"].value,
    radiatorRoom: radiator.room.value,
    radiatorPressureDrop: radiator["water-pressure-drop"].value,
    radiatorExponent: radiator.exponent.value,
    radiatorRadiation: radiator.radiation.value,
    radiatorWaterContent: radiator["water-content"].value,
    radiatorMetalContent: radiator["metal-content"].value,
    heatingPower: sizes["heating-power"].value,
    districtWaterIn: sizes["district-water-in"].value,
    districtWaterOut: sizes["district-water-out"].value,
    buildingWaterIn: sizes["building-water-in"].value,
    buildingWaterOut: sizes["building-water-out"].value,
    exchangerWaterVolume: sizes["exchanger-water-volume"].value,
    exchangerMetalMass: sizes["exchanger-metal-mass"].value,
    primaryPressureDrop: exchanger["primary-pressure-drop"].value,
    secondaryPressureDrop: exchanger["secondary-pressure-drop"].value,
    controlValveKvs: sizes["control-valve-kvs"].value,
    districtValveKvs: sizes["shut-off-valve-kvs"].value,
    heatMeterKvs: sizes["heat-meter-kvs"].value,
    pumpFlow: sizes["pump-flow"].value,
    pumpPressure: sizes["pump-pressure"].value,
    supplySetpoint: settings["supply-setpoint"].value,
    districtHighest: network["highest-temperature"].value,
    districtColdestOutdoor: network["coldest-outdoor"].value,
    districtLowest: network["lowest-temperature"].value,
    districtMildestOutdoor: network["mildest-outdoor"].value,
    districtPressure: network.pressure.value,
    shutOffValveKvs: device("shut-off-valve-1").sizes.kvs.value,
    bypassKvs: device("bypass-1").sizes.kvs.value,
  };
  for (const [name, id] of [
    ["outsideWall", "outside-wall"],
    ["innerWall", "inner-wall"],
    ["floor", "floor"],
  ]) {
    expected[`${name}Thickness`] = layers(id, "thickness_m");
    expected[`${name}Conductivity`] = layers(id, "conductivity_w_mk");
    expected[`${name}Density`] = layers(id, "density_kg_m3");
    expected[`${name}HeatCapacity`] = layers(id, "heat_capacity_j_kgk");
  }
  assert.deepEqual(values, expected);
});

test("each value of the cooling comes from its own place in equipment/", () => {
  const { types } = readBuilding(root, "equipment");
  const coil = (name, type) => {
    const { sizes } = types[type].defaults;
    const built = types[type].body.find((part) => part.id === "coil").sizes;
    return {
      [`${name}Power`]: sizes.power.value,
      [`${name}AirFlow`]: sizes["air-flow"].value,
      [`${name}AirIn`]: built["air-in"].value,
      [`${name}WaterIn`]: built["water-in"].value,
      [`${name}WaterOut`]: built["water-out"].value,
      [`${name}WaterVolume`]: sizes["coil-water-volume"].value,
      [`${name}MetalMass`]: sizes["coil-metal-mass"].value,
    };
  };
  const tank = types["buffer-tank"].defaults.sizes;
  assert.deepEqual(valuesOf("equipment"), {
    ...coil("roomCooler", "room-cooler"),
    ...coil("dryCooler", "dry-cooler"),
    tankVolume: tank.volume.value,
    tankHeight: tank.height.value,
    tankHeatLoss: tank["heat-loss"].value,
    tankWaterFlow: tank["water-flow"].value,
  });
});

/** The building files with a change, as a Modelica package. */
function changed(name, change) {
  const building = readBuilding(root, name);
  change(building);
  return toModelica(BUILDINGS[name].parametersOf(building), name);
}

const device = ({ equipment }, id) => equipment.find((item) => item.id === id);

test("a changed building no longer fits the committed models", () => {
  const changes = {
    "one-room": {
      "outdoor temperature": (b) => (b.building.settings["outdoor-temperature"].value = -9),
      "room depth": (b) => (b.rooms[0].size.depth_m = 8.1),
      "a window": (b) => b.rooms[0].sides.south.windows.pop(),
      "a wall layer": (b) => (b.constructions[0].layers[1].thickness_m = 0.2),
      "a window pane": (b) => (b.window_types[0].panes[2].emissivity_outside = 0.84),
      "coil power": (b) => (b.equipment[0].sizes["coil-power"].value = 5),
    },
    "two-rooms": {
      "the weather": (b) => (b.building.weather.from = "2019-01-18"),
      "a window to the east": (b) => (b.rooms[1].sides.east.windows[0].width_m = 2),
      "the size of a radiator": (b) => (device(b, "radiator-2").sizes.power.value = 0.7),
      "every radiator": (b) => (b.types.radiator.body[1].sizes.exponent.value = 1.2),
      "the pump": (b) => (device(b, "substation-1").sizes["pump-pressure"].value = 30),
      "the bypass": (b) => (device(b, "bypass-1").sizes.kvs.value = 0.2),
    },
    equipment: {
      "the fan of a room cooler": (b) => (b.types["room-cooler"].defaults.sizes["air-flow"].value = 1000),
      "the coil of a dry cooler": (b) => (b.types["dry-cooler"].body[0].sizes["water-in"].value = 45),
      "the tank": (b) => (b.types["buffer-tank"].defaults.sizes.volume.value = 1000),
    },
  };
  for (const name of names) {
    const committed = readFileSync(modelicaFile(name), "utf8");
    assert.equal(changed(name, () => {}), committed);
    for (const [what, change] of Object.entries(changes[name])) {
      assert.notEqual(changed(name, change), committed, `${name}: ${what}`);
    }
  }
});

test("a building that the models do not describe is refused", () => {
  const refused = {
    "one-room": {
      "a second outside wall": (b) => (b.rooms[0].sides.east.faces = "outdoor"),
      "a ceiling unlike the floor": (b) => b.constructions.find(({ id }) => id === "ceiling").layers.pop(),
      "another unit": (b) => (b.equipment[0].sizes["air-flow"].unit = "m³/h"),
    },
    "two-rooms": {
      "a third room": (b) => b.rooms.push(b.rooms[0]),
      "a room that is not beside the other": (b) => (b.rooms[0].sides.east.faces = "same-temperature"),
      "a window between the rooms": (b) =>
        (b.rooms[0].sides.east.windows = b.rooms[0].sides.south.windows),
      "people": (b) => (b.rooms[0].in_use = {}),
      "a blind": (b) => (b.rooms[0].sides.south.windows[0].shading = {}),
      "a radiator in the wrong room": (b) => (device(b, "radiator-2").room = "office"),
    },
    equipment: {
      "a dry cooler without a coil": (b) => (b.types["dry-cooler"].body[0].id = "heater"),
      "a tank in another unit": (b) => (b.types["buffer-tank"].defaults.sizes.volume.unit = "m³"),
    },
  };
  for (const name of names) {
    for (const [what, change] of Object.entries(refused[name])) {
      assert.throws(() => changed(name, change), /The reference models only fit/, `${name}: ${what}`);
    }
  }
});
