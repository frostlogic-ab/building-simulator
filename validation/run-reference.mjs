// Creates the reference curves in validation/reference/ with OpenModelica.
// See validation/README.md.

import { execFile } from "node:child_process";
import { cp, mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs, promisify } from "node:util";

import { BUILDINGS, formatValue, readParameters, toModelica } from "./parameters.mjs";

const here = fileURLToPath(new URL(".", import.meta.url));
const repository = join(here, "..");
const modelicaFolder = join(here, "modelica");
const weatherFile = join(repository, "assets", "weather", "stockholm-2019.csv");
const referenceFolder = join(here, "reference");

const BUILDINGS_VERSION = "14.0.0";
const HOUR = 3600;
const DAY = 24 * HOUR;

/** Largest accepted difference from the committed curves, and decimals written, per unit. */
const UNITS = {
  "°C": { tolerance: 0.01, decimals: 4 },
  W: { tolerance: 1, decimals: 2 },
  "kg/s": { tolerance: 1e-5, decimals: 7 },
  "l/s": { tolerance: 0.01, decimals: 3 },
  1: { tolerance: 1e-3, decimals: 5 },
};

const ROOM = [
  ["room_air", "°C", "room.TAir"],
  ["room_mean_radiant", "°C", "room.TRad"],
];
const COIL = [
  ["valve_position", "1", "coil.valvePosition"],
  ["water_flow", "kg/s", "coil.waterFlow"],
  ["return_water", "°C", "coil.TReturn"],
  ["coil_heat", "W", "coil.Q_flow"],
];
const UNIT_INPUTS = [
  ["outdoor_air", "°C", "TOutdoor"],
  ["air_flow", "l/s", "unit.airFlow"],
  ["wheel_speed", "1", "wheel.y"],
  ["shut_off_valve_position", "1", "unit.coil.shutOffValvePosition"],
];
const UNIT_COIL = COIL.map(([name, unit, variable]) => [name, unit, `unit.${variable}`]);
const UNIT = [
  ...UNIT_INPUTS,
  ["after_wheel", "°C", "unit.TAfterWheel"],
  ["supply_air", "°C", "unit.TSupply"],
  ...UNIT_COIL,
  ...ROOM,
];
const RADIATOR = [
  ["room", "°C", "TRoom"],
  ["supply_water", "°C", "TSupply"],
  ["valve_position", "1", "valvePosition"],
  ["water_flow", "kg/s", "radiator.m_flow"],
  ["return_water", "°C", "radiator.TReturn"],
  ["mean_water", "°C", "radiator.TMean"],
];
const DISTRICT_HEATING = [
  ["control_valve_position", "1", "substation.valvePosition"],
  ["district_flow", "kg/s", "substation.districtFlow"],
  ["water_to_building", "°C", "substation.TSupply"],
  ["water_to_network", "°C", "substation.TDistrictReturn"],
];
const SUBSTATION = [
  ["district_supply", "°C", "TDistrict"],
  ["building_flow", "kg/s", "buildingFlow"],
  ["water_from_building", "°C", "TReturn"],
  ...DISTRICT_HEATING,
  ["mean_exchanger", "°C", "substation.TMean"],
  ["heat", "W", "substation.Q_flow"],
];
const FLOOR = [
  ["outdoor_air", "°C", "TOutdoor"],
  ["pump_speed", "1", "pumpSpeed"],
  ["shut_off_valve_position", "1", "shutOffPosition"],
  ["radiator_1_valve_position", "1", "radiatorPosition[1]"],
  ["radiator_2_valve_position", "1", "radiatorPosition[2]"],
  ["radiator_1_heat", "W", "radiatorHeat[1]"],
  ["radiator_2_heat", "W", "radiatorHeat[2]"],
  ["water_from_building", "°C", "TReturn"],
  ...DISTRICT_HEATING,
  ["office_air", "°C", "TOffice"],
  ["corner_office_air", "°C", "TCorner"],
];

const COOLING_COIL = [
  ["coil_air_in", "°C", "TRoom"],
  ["air_flow", "l/s", "coil.airFlow"],
  ["water_in", "°C", "TWaterIn"],
  ["water_flow", "kg/s", "coil.waterFlow"],
  ["supply_air", "°C", "coil.TAirOut"],
  ["return_water", "°C", "coil.TWaterOut"],
  ["coil_heat", "W", "coil.Q_flow"],
];
const TANK = [
  ["around", "°C", "TRoom"],
  ["from_chiller", "°C", "TFromChiller"],
  ["chiller_flow", "kg/s", "chillerFlow"],
  ["from_load", "°C", "TFromLoad"],
  ["load_flow", "kg/s", "loadFlow"],
  ["top", "°C", "TTop"],
  ["bottom", "°C", "TBottom"],
  ["mean_water", "°C", "TMean"],
];

/**
 * Each model is compiled once, and then run for each of its curves. Its values come from
 * `buildings/one-room`, or from `building`, which is a name in `BUILDINGS`.
 */
const MODELS = [
  {
    name: "RoomAlone",
    start: 0,
    stop: 2 * DAY,
    step: 300,
    curves: [
      {
        file: "room-no-air.csv",
        what: "The room alone, without air flow, from the room setpoint in the air and all walls",
        columns: [["outdoor_air", "°C", "TOutdoor"], ...ROOM],
      },
    ],
  },
  {
    name: "WheelStop",
    start: 0,
    stop: 1800,
    step: 10,
    curves: [
      {
        file: "wheel-stop.csv",
        what: "The wheel alone. It slows down from full speed to a stop between 600 s and 660 s",
        columns: [
          ["outdoor_air", "°C", "TOutdoor"],
          ["extract_air", "°C", "TExtract"],
          ["air_flow", "l/s", "airFlow"],
          ["wheel_speed", "1", "wheelSpeed"],
          ["after_wheel", "°C", "TAfterWheel"],
          ["exhaust_air", "°C", "TExhaust"],
        ],
      },
    ],
  },
  {
    name: "ValveStep",
    start: 0,
    stop: 7800,
    step: 10,
    curves: [
      {
        file: "valve-step.csv",
        what: "The coil alone. The valve is told to open to 100% at 600 s, 50% at 3000 s and 0% at 5400 s",
        columns: [
          ["coil_air_in", "°C", "TAirIn"],
          ["air_flow", "l/s", "airFlow"],
          ...COIL,
          ["supply_air", "°C", "TSupply"],
        ],
      },
    ],
  },
  {
    // Starts 60 days early, so that everything has settled at time 0.
    name: "UnitWithRoom",
    start: -60 * DAY,
    stop: 2 * DAY,
    step: 60,
    curves: [
      {
        file: "unit-steady-heating.csv",
        what: "The whole unit with the room, settled at the supply air setpoint",
        until: DAY,
        every: 600,
        columns: UNIT,
      },
      {
        file: "unit-heating-shut.csv",
        what: "As unit-steady-heating, then someone closes the shut-off valve at 0 s. Fans and wheel go on",
        parameters: { heatingShut: 0 },
        every: 300,
        columns: UNIT,
      },
      {
        // The temperatures inside the unit are left out: they are those of
        // still air and water in a casing without heat loss.
        file: "unit-stopped.csv",
        what: "As unit-steady-heating, then the fans and the wheel stop from 0 s to 60 s and the control valve closes",
        parameters: { unitStopped: 0 },
        every: 300,
        columns: [...UNIT_INPUTS, UNIT_COIL[0], ...ROOM],
      },
      {
        file: "unit-wheel-stop.csv",
        what: "As unit-steady-heating, then the wheel stops from 0 s to 60 s. The fans and the heating go on",
        parameters: { wheelStopped: 0 },
        until: 6 * HOUR,
        columns: UNIT,
      },
    ],
  },
  {
    name: "RadiatorSteps",
    building: "two-rooms",
    start: 0,
    stop: 8 * HOUR,
    step: 30,
    curves: [
      {
        file: "radiator-steps.csv",
        what: "A radiator alone, in a room that keeps its temperature. The valve is told to open to 100% at 600 s, 50% at 2 h and 0% at 4 h",
        columns: RADIATOR,
      },
    ],
  },
  {
    // Starts a day early, so that everything has settled at time 0.
    name: "SubstationAlone",
    building: "two-rooms",
    start: -DAY,
    stop: HOUR,
    step: 10,
    curves: [
      {
        file: "substation-load-step.csv",
        what: "The substation alone, settled at half its load. The water from the building gets 5 °C colder from 0 s to 30 s, so that the load doubles",
        parameters: { loadStep: 0 },
        columns: SUBSTATION,
      },
      {
        file: "substation-pump-stop.csv",
        what: "The substation alone, settled at half its load. The pump stops from 0 s to 10 s, and the control valve closes",
        parameters: { pumpStopped: 0 },
        columns: SUBSTATION,
      },
    ],
  },
  {
    // As UnitWithRoom.
    name: "FloorWithRadiators",
    building: "two-rooms",
    start: -60 * DAY,
    stop: DAY,
    step: 60,
    curves: [
      {
        file: "floor-heating-shut.csv",
        what: "The whole floor, settled at the setpoint of its rooms. Someone closes the shut-off valve to the radiators at 0 s",
        parameters: { heatingShut: 0 },
        every: 300,
        columns: FLOOR,
      },
      {
        file: "floor-pump-stopped.csv",
        what: "The whole floor, settled at the setpoint of its rooms. The pump stops from 0 s to 10 s, and the control valve closes",
        parameters: { pumpStopped: 0 },
        until: 6 * HOUR,
        every: 60,
        columns: FLOOR,
      },
    ],
  },
  {
    // Starts on 1 January.
    name: "FloorInRealWeather",
    building: "two-rooms",
    needsWeather: true,
    start: -16 * DAY,
    stop: 5 * DAY,
    step: 600,
    curves: [
      {
        file: "floor-cold-days.csv",
        what: "The whole floor in the weather of Stockholm from 17 to 21 January 2019, with sun. The last two days, from 72 h, are the coldest two in a row of that year. The first three are there so that a comparison can start from the same walls",
        columns: FLOOR,
      },
    ],
  },
  {
    name: "ChilledBeamSteps",
    building: "equipment",
    start: 0,
    stop: 12600,
    step: 10,
    curves: [
      {
        file: "chilled-beam-steps.csv",
        what: "A chilled beam with the data of TROX DID 632A in a room of 24 °C. Its water goes to a half and a third, then its supply air to 71% and 129%, and then the room is 19 °C for half an hour",
        columns: [
          ["room", "°C", "TRoom"],
          ["water_in", "°C", "TWaterIn"],
          ["water_flow", "kg/s", "waterFlow"],
          ["air_flow", "l/s", "airFlow"],
          ["return_water", "°C", "TWaterOut"],
          ["heat_from_room", "W", "Q_flow"],
        ],
      },
    ],
  },
  {
    name: "CoolingCoilSteps",
    building: "equipment",
    start: 0,
    stop: 10200,
    step: 10,
    curves: [
      {
        file: "cooling-coil-dry.csv",
        what: "The coil of a room cooler in dry air. Its water comes at 600 s, goes to a half at 3000 s, back to all at 6600 s and stops at 8400 s. Its fan goes to a half at 4800 s",
        columns: COOLING_COIL,
      },
      {
        file: "cooling-coil-humid.csv",
        what: "As cooling-coil-dry, in air with 13 g of water in each kg, which is about 70% relative humidity. Water settles on the coil",
        parameters: { moisture: 0.013 },
        columns: COOLING_COIL,
      },
    ],
  },
  {
    name: "DryCoolerSteps",
    building: "equipment",
    start: 0,
    stop: 9000,
    step: 10,
    curves: [
      {
        file: "dry-cooler-steps.csv",
        what: "The coil of a dry cooler at 30 °C outdoors. Its fans go to a half at 1800 s and a quarter at 3600 s. At 5400 s they go back to all, with half the brine. At 7200 s it gets 10 °C outdoors",
        columns: [
          ["outdoor_air", "°C", "TOutdoor"],
          ["air_flow", "l/s", "coil.airFlow"],
          ["brine_in", "°C", "TBrineIn"],
          ["brine_flow", "kg/s", "coil.waterFlow"],
          ["exhaust_air", "°C", "coil.TAirOut"],
          ["brine_out", "°C", "coil.TWaterOut"],
          ["coil_heat", "W", "coil.Q_flow"],
        ],
      },
    ],
  },
  {
    name: "ColdWaterTank",
    building: "equipment",
    start: 0,
    stop: 2 * DAY,
    step: 30,
    curves: [
      {
        file: "cold-water-tank-loads.csv",
        what: "A cold water tank of 20 °C. The chiller sends cold water from 900 s to 3600 s. The building takes half the flow from 1800 s, all of it from 2700 s and half again from 3600 s to 5400 s",
        until: 2 * HOUR,
        columns: TANK,
      },
      {
        file: "cold-water-tank-standing.csv",
        what: "A cold water tank of 14.5 °C in a plant room of 25 °C, with no flow for 48 h",
        parameters: { TStart: 14.5, isStanding: 1 },
        every: 900,
        columns: TANK,
      },
    ],
  },
];

const { values: options } = parseArgs({
  options: {
    check: { type: "boolean", default: false },
    local: { type: "boolean", default: false },
  },
});

const parameters = {};
for (const [building, { folder, modelicaPackage }] of Object.entries(BUILDINGS)) {
  parameters[building] = readParameters(repository, building);
  const file = `${modelicaPackage}.mo`;
  const path = join(modelicaFolder, "BuildingSimulatorReference", file);
  const text = toModelica(parameters[building], building);
  if (!options.check) {
    await writeFile(path, text);
  } else if ((await readFile(path, "utf8")) !== text) {
    fail(`${file} differs from ${folder}. Run without --check to create the curves again.`);
  }
}

const tool = options.local ? await localTool() : await dockerTool();
let changed = false;
try {
  await mkdir(referenceFolder, { recursive: true });
  await Promise.all(MODELS.map(createCurves));
} finally {
  await tool.close();
}
if (changed) {
  console.error("Some curves differ from the committed ones by more than the tolerance.");
  if (options.check) process.exitCode = 1;
}

async function createCurves(model) {
  const { executable, versions } = await compile(model);
  if (model.needsWeather) await tool.write(model.name, "weather.txt", await weatherTable());
  await Promise.all(
    model.curves.map(async (curve) => {
      const output = curve.file;
      const overrides = Object.entries(curve.parameters ?? {}).map(([name, value]) => `${name}=${value}`);
      await tool.run(model.name, executable, [
        `-r=${output}`,
        ...(overrides.length ? [`-override=${overrides.join(",")}`] : []),
      ]);
      const rows = selectRows(await tool.read(model.name, output), model, curve);
      const text = [...note(model, curve, versions), header(curve), ...rows].join("\n") + "\n";
      await compareAndWrite(curve, text);
    }),
  );
}

async function compile({ name, start, stop, step, curves }) {
  const variables = new Set(curves.flatMap((curve) => curve.columns.map((column) => column[2])));
  const filter = [...variables].map((variable) => variable.replace(/[.[\]]/g, "\\\\$&")).join("|");
  const script = `
print("OpenModelica=" + getVersion() + "\\n");
loadModel(Buildings, {"${BUILDINGS_VERSION}"});
print("Buildings=" + getVersion(Buildings) + "\\n");
print("Modelica=" + getVersion(Modelica) + "\\n");
loadFile("${tool.modelicaFolder}/BuildingSimulatorReference/package.mo");
built := buildModel(BuildingSimulatorReference.${name}, startTime=${start}, stopTime=${stop},
  numberOfIntervals=${(stop - start) / step}, tolerance=1e-8, outputFormat="csv", variableFilter="${filter}");
print("Executable=" + built[1] + "\\n");
print(getErrorString());
`;
  await tool.write(name, "build.mos", script);
  const log = await tool.run(name, "omc", ["build.mos"]);
  const printed = (key) => log.match(new RegExp(`^${key}=(.*)$`, "m"))?.[1].trim();
  if (printed("Buildings") !== BUILDINGS_VERSION) {
    fail(
      `OpenModelica has no Modelica Buildings Library ${BUILDINGS_VERSION}. Install it in omc with:\n` +
        `  updatePackageIndex(); installPackage(Buildings, "${BUILDINGS_VERSION}", exactMatch = true);`,
    );
  }
  if (!printed("Executable")) fail(`${name} does not compile:\n${log}`);
  return {
    executable: printed("Executable"),
    versions: {
      openModelica: printed("OpenModelica"),
      buildings: printed("Buildings"),
      modelica: printed("Modelica"),
    },
  };
}

/** The weather of the building as a file for CombiTimeTable: seconds, temperature, direct and diffuse sun. */
async function weatherTable() {
  const text = await readFile(weatherFile, "utf8");
  const [names, ...hours] = text.trim().split(/\r?\n/).filter((line) => !line.startsWith("#"));
  const columns = ["temperature_c", "direct_sun_w_m2", "diffuse_sun_w_m2"].map((name) => {
    const at = names.split(",").indexOf(name);
    return at < 0 ? fail(`The weather has no column ${name}`) : at;
  });
  const rows = hours.map((line, hour) => {
    const values = line.split(",");
    return [hour * HOUR, ...columns.map((at) => values[at])].join(" ");
  });
  return `#1\ndouble weather(${rows.length},${columns.length + 1})\n${rows.join("\n")}\n`;
}

function selectRows(csv, model, curve) {
  const [names, ...lines] = csv.trim().split("\n");
  const index = new Map(names.split(",").map((name, i) => [name.replaceAll('"', ""), i]));
  const columns = curve.columns.map(([, unit, variable]) => {
    if (!index.has(variable)) fail(`${model.name} has no variable ${variable}`);
    return { at: index.get(variable), decimals: UNITS[unit].decimals };
  });
  const first = Math.max(0, model.start);
  const last = curve.until ?? model.stop;
  const every = curve.every ?? model.step;

  // At an event the solver writes the time twice. The later one, after the
  // event, wins.
  const rows = new Map();
  for (const line of lines) {
    const values = line.split(",");
    const time = Number(values[0]);
    if (time < first || time > last || time % every !== 0) continue;
    const row = columns.map(({ at, decimals }) => Number(Number(values[at]).toFixed(decimals)) + 0);
    rows.set(time, [time, ...row].join(","));
  }
  const expected = (last - first) / every + 1;
  if (rows.size !== expected) fail(`${curve.file} has ${rows.size} rows instead of ${expected}`);
  return [...rows.values()];
}

function note(model, curve, versions) {
  const building = model.building ?? "one-room";
  const changes = Object.entries(curve.parameters ?? {}).map(([name, value]) => `${name} = ${value}`);
  return [
    `# ${curve.what}.`,
    `# Model: BuildingSimulatorReference.${model.name}${changes.length ? ` with ${changes.join(", ")}` : ""}`,
    `# Library: Modelica Buildings Library ${versions.buildings}, Modelica Standard Library ${versions.modelica}`,
    `# Tool: ${versions.openModelica}`,
    `# Parameters from ${BUILDINGS[building].folder}:`,
    ...parameters[building].map(({ name, unit, value }) => `#   ${name} [${unit}] = ${formatValue(value)}`),
  ];
}

function header(curve) {
  return ["time [s]", ...curve.columns.map(([name, unit]) => `${name} [${unit}]`)].join(",");
}

async function compareAndWrite(curve, text) {
  const path = join(referenceFolder, curve.file);
  const committed = await readFile(path, "utf8").catch(() => undefined);
  const { summary, within } = committed ? compare(committed, text) : { summary: "new file", within: false };
  if (committed && !within) changed = true;
  if (options.check && !committed) changed = true;
  if (!options.check) await writeFile(path, text);
  console.log(`${curve.file}: ${summary}`);
}

function compare(before, after) {
  const [a, b] = [before, after].map((text) => {
    const [head, ...rows] = text.trim().split("\n").filter((line) => !line.startsWith("#"));
    return { head, rows: rows.map((row) => row.split(",").map(Number)) };
  });
  if (a.head !== b.head || a.rows.length !== b.rows.length) {
    return { summary: "other columns or times than the committed file", within: false };
  }
  const units = a.head.split(",").map((name) => name.match(/\[(.*)\]$/)[1]);
  let within = true;
  let largest = 0;
  a.rows.forEach((row, r) =>
    row.forEach((value, c) => {
      const difference = Math.abs(value - b.rows[r][c]);
      if (!(difference <= (UNITS[units[c]]?.tolerance ?? 0))) within = false;
      if (units[c] === "°C") largest = Math.max(largest, difference);
    }),
  );
  return { summary: `largest difference from the committed file ${largest.toFixed(4)} °C`, within };
}

/** OpenModelica in a container. Files are copied, so nothing is shared with it. */
async function dockerTool() {
  const image = "building-simulator-openmodelica";
  try {
    await execute("docker", ["version"]);
  } catch {
    fail("Docker is not running. Start it, or use --local with an installed OpenModelica.");
  }
  console.log("Preparing the OpenModelica image. The first time, this downloads several hundred MB.");
  await execute("docker", ["build", "--quiet", "--tag", image, here]);
  // Stops by itself if this script is interrupted.
  const run = ["run", "--detach", "--rm", "--init", "--network", "none", image, "sleep", "1800"];
  const container = (await execute("docker", run)).trim();
  await execute("docker", ["exec", container, "mkdir", "-p", ...MODELS.map(({ name }) => `/work/${name}`)]);
  await execute("docker", ["cp", modelicaFolder, `${container}:/work/modelica`]);
  const inside = (folder, ...args) =>
    execute("docker", ["exec", "--workdir", `/work/${folder}`, container, ...args]);
  return {
    modelicaFolder: "/work/modelica",
    run: (folder, command, args) => inside(folder, command, ...args),
    read: (folder, file) => inside(folder, "cat", file),
    async write(folder, file, text) {
      const temporary = await mkdtemp(join(tmpdir(), "bsim-reference-"));
      await writeFile(join(temporary, file), text);
      await execute("docker", ["cp", join(temporary, file), `${container}:/work/${folder}/${file}`]);
      await rm(temporary, { recursive: true });
    },
    close: () => execute("docker", ["rm", "--force", container]),
  };
}

/** The OpenModelica on this computer. */
async function localTool() {
  try {
    await execute("omc", ["--version"]);
  } catch {
    fail("OpenModelica was not found: there is no omc on the PATH.");
  }
  const work = await mkdtemp(join(tmpdir(), "bsim-reference-"));
  await cp(modelicaFolder, join(work, "modelica"), { recursive: true });
  await Promise.all(MODELS.map(({ name }) => mkdir(join(work, name))));
  return {
    modelicaFolder: join(work, "modelica").replaceAll("\\", "/"),
    run: (folder, command, args) => execute(command, args, { cwd: join(work, folder) }),
    read: (folder, file) => readFile(join(work, folder, file), "utf8"),
    write: (folder, file, text) => writeFile(join(work, folder, file), text),
    close: () => rm(work, { recursive: true }),
  };
}

async function execute(command, args, settings) {
  const { stdout } = await promisify(execFile)(command, args, { maxBuffer: 2 ** 28, ...settings });
  return stdout;
}

function fail(message) {
  throw new Error(message);
}
