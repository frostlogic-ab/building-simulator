// Runs a BOPTEST test case in a container and writes the curves that the engine is
// compared with. README.md says which case it is, and how to use this.

import { execFile } from "node:child_process";
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs, promisify } from "node:util";

const here = fileURLToPath(new URL(".", import.meta.url));
const referenceFolder = join(here, "reference");
const IMAGE = "building-simulator-boptest";

/** The two heating periods of the test case, each with the week before it, in days from 1 January. */
const CURVES = [
  { file: "typical-heat-days.csv", scenario: "typical_heat_day", from: 294, days: 21 },
  { file: "peak-heat-days.csv", scenario: "peak_heat_day", from: 28, days: 21 },
];

/** The largest accepted difference from the committed curves, per unit. */
const TOLERANCES = {
  s: 0,
  "°C": 0.02,
  "%": 0.02,
  "W/m²": 0.02,
  ppm: 1,
  "m³/s": 0.02,
  W: 500,
  1: 0.02,
};

const { values: options } = parseArgs({ options: { check: { type: "boolean", default: false } } });

try {
  await docker(["version"]);
} catch {
  throw new Error("Docker is not running. Start it, and run this again.");
}
console.log("Preparing the BOPTEST image. The first time, this downloads several hundred MB.");
await docker(["build", "--quiet", "--tag", IMAGE, here]);
await mkdir(referenceFolder, { recursive: true });
const script = await readFile(join(here, "reference.py"), "utf8");
const agree = await Promise.all(CURVES.map(createCurve));
if (agree.includes(false)) {
  console.error("Some curves differ from the committed ones by more than the tolerance.");
  if (options.check) process.exitCode = 1;
}

/** Returns whether it is as the committed one. */
async function createCurve({ file, scenario, from, days }) {
  const run = ["run", "--rm", "--interactive", "--network", "none", IMAGE, "python", "-"];
  const rows = await docker([...run, String(from), String(days)], script);
  const note = [
    `# BOPTEST 0.9.0, test case singlezone_commercial_hydronic with its own control.`,
    `# The two weeks of the scenario ${scenario}, and the week before them.`,
    `# Time is counted from 1 January. Powers, flows and fan speed are the mean since the row before.`,
    `# Weather: Copenhagen, IWEC, (c) 2001 ASHRAE. See ../README.md for licences.`,
  ];
  const text = [...note, rows.trimEnd()].join("\n") + "\n";
  const path = join(referenceFolder, file);
  const committed = await readFile(path, "utf8").catch(() => undefined);
  const problem = committed === undefined ? "there was none" : difference(committed, text);
  if (!options.check) await writeFile(path, text);
  console.log(`${file}: ${problem ?? "as the committed one"}`);
  return problem === undefined;
}

/** The first value that differs too much, or nothing. */
function difference(before, after) {
  const [a, b] = [before, after].map((text) =>
    text
      .trim()
      .split(/\r?\n/)
      .filter((line) => !line.startsWith("#"))
      .map((line) => line.split(",")),
  );
  if (a[0].join() !== b[0].join() || a.length !== b.length) return "other columns or times";
  const tolerances = a[0].map((name) => TOLERANCES[name.match(/\[(.*)\]$/)[1]]);
  for (let row = 1; row < a.length; row++) {
    const column = a[row].findIndex((value, i) => !(Math.abs(value - b[row][i]) <= tolerances[i]));
    if (column >= 0) {
      return `${a[0][column]} was ${a[row][column]} and is ${b[row][column]} at ${a[row][0]} s`;
    }
  }
}

/** What it prints. `input` is what it reads. */
async function docker(args, input = "") {
  const running = promisify(execFile)("docker", args, { maxBuffer: 2 ** 28 });
  running.child.stdin.end(input);
  return (await running).stdout;
}
