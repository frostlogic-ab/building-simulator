// The reference curves are only a proof if they were made with the values of
// the building the engine simulates.

import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

import { formatValue, parametersOf, readParameters, toModelica } from "../parameters.mjs";

const root = fileURLToPath(new URL("../..", import.meta.url));
const buildingFolder = join(root, "buildings", "one-room");
const referenceFolder = join(root, "validation", "reference");
const modelicaFile = join(root, "validation", "modelica", "BuildingSimulatorReference", "Building.mo");

const again = "run `node validation/run-reference.mjs` and commit the result";
const written = (parameters) =>
  parameters.map(({ name, unit, value }) => `${name} [${unit}] = ${formatValue(value)}`);

test("the Modelica models use the values of buildings/one-room", () => {
  const constants = readFileSync(modelicaFile, "utf8").matchAll(
    /constant Real (\w+)(?:\[\d+\])?\((?:each )?unit = "([^"]*)"\) = ([^\n]*)/g,
  );
  assert.deepEqual(
    [...constants].map(([, name, unit, value]) => `${name} [${unit}] = ${value}`),
    written(readParameters(buildingFolder)),
    again,
  );
});

test("every curve was made with the values of buildings/one-room", () => {
  const files = readdirSync(referenceFolder).filter((file) => file.endsWith(".csv"));
  assert.notEqual(files.length, 0);
  for (const file of files) {
    const lines = readFileSync(join(referenceFolder, file), "utf8").split("\n");
    const noted = lines.filter((line) => line.startsWith("#   ")).map((line) => line.slice(4));
    assert.deepEqual(noted, written(readParameters(buildingFolder)), `${file}: ${again}`);
  }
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

test("each value comes from its own place in the building files", () => {
  const values = Object.fromEntries(
    readParameters(buildingFolder).map(({ name, value }) => [name, value]),
  );
  const { building, rooms, constructions, window_types, equipment } = readBuilding();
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

test("a changed building no longer fits the committed models", () => {
  const committed = readFileSync(modelicaFile, "utf8");
  const changes = {
    "outdoor temperature": (b) => (b.building.settings["outdoor-temperature"].value = -9),
    "room depth": (b) => (b.rooms[0].size.depth_m = 8.1),
    "a window": (b) => b.rooms[0].sides.south.windows.pop(),
    "a wall layer": (b) => (b.constructions[0].layers[1].thickness_m = 0.2),
    "a window pane": (b) => (b.window_types[0].panes[2].emissivity_outside = 0.84),
    "coil power": (b) => (b.equipment[0].sizes["coil-power"].value = 5),
  };
  assert.equal(toModelica(parametersOf(readBuilding())), committed);
  for (const [what, change] of Object.entries(changes)) {
    const building = readBuilding();
    change(building);
    assert.notEqual(toModelica(parametersOf(building)), committed, what);
  }
});

test("a building that the models do not describe is refused", () => {
  const refused = {
    "a second outside wall": (b) => (b.rooms[0].sides.east.faces = "outdoor"),
    "a ceiling unlike the floor": (b) => b.constructions.find(({ id }) => id === "ceiling").layers.pop(),
    "another unit": (b) => (b.equipment[0].sizes["air-flow"].unit = "m³/h"),
  };
  for (const [what, change] of Object.entries(refused)) {
    const building = readBuilding();
    change(building);
    assert.throws(() => parametersOf(building), /The reference models only fit/, what);
  }
});

function readBuilding() {
  const read = (file) => JSON.parse(readFileSync(join(buildingFolder, file), "utf8"));
  return {
    building: read("building.json"),
    rooms: read("rooms.json").rooms,
    ...read("constructions.json"),
    equipment: read("equipment.json").equipment,
  };
}
