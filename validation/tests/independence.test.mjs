// OpenModelica is a developer tool. Nothing in the program may need it.

import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../..", import.meta.url));

test("the app, the core and the BMS do not refer to the Modelica models or OpenModelica", () => {
  const files = execFileSync(
    "git",
    ["ls-files", "-z", "--cached", "--others", "--exclude-standard", "app", "core", "bms"],
    { cwd: root, encoding: "utf8" },
  )
    .split("\0")
    .filter(Boolean);
  assert.notEqual(files.length, 0);
  const referring = files.filter((file) =>
    /openmodelica|validation[\\/]+modelica/i.test(readFileSync(join(root, file), "latin1")),
  );
  assert.deepEqual(referring, []);
});
