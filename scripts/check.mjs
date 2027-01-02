// Runs the checks that a change must pass, and stops at the first one that fails.
// The CI workflow calls this script too, so a step added here runs in both places.
//
//   node scripts/check.mjs             all checks
//   node scripts/check.mjs licences    only the licences of code and assets
//   node scripts/check.mjs release     only the version, and the scripts of the release
//   node scripts/check.mjs rust        only the core and the BMS
//   node scripts/check.mjs ashrae140   only the rooms of ASHRAE 140 through a year
//   node scripts/check.mjs boptest     only the whole building of BOPTEST for six weeks
//   node scripts/check.mjs examples    only the example equipment in Python and C
//   node scripts/check.mjs protocols   only the devices, seen by the BMS and by clients from others
//   node scripts/check.mjs templates   only every template through a week in each season
//   node scripts/check.mjs app         only the app

import { spawnSync } from 'node:child_process'
import { join } from 'node:path'

const root = join(import.meta.dirname, '..')
const app = join(root, 'app')

const groups = {
  licences: [
    { name: 'Licences of Rust crates', command: 'cargo deny check licenses', cwd: root },
    {
      name: 'Licences of npm packages',
      command: 'node scripts/check-npm-licences.mjs',
      cwd: root,
    },
    { name: 'Licences of assets', command: 'node scripts/check-assets.mjs', cwd: root },
    {
      name: 'Tests of the licence checks',
      command: 'node --test scripts/tests/licences.test.mjs',
      cwd: root,
    },
  ],
  release: [
    { name: 'Version and list of changes', command: 'node scripts/release.mjs check', cwd: root },
    {
      name: 'Tests of the release scripts',
      command: 'node --test scripts/tests/release.test.mjs',
      cwd: root,
    },
  ],
  rust: [
    {
      name: 'Tests of the limit on build folders',
      command: 'node --test scripts/tests/trim-build.test.mjs',
      cwd: root,
    },
    {
      name: 'Tests of the comparison of speed',
      command: 'node --test scripts/tests/speed.test.mjs',
      cwd: root,
    },
    { name: 'Limit on build folders', command: 'node scripts/trim-build.mjs', cwd: root },
    { name: 'Rust format', command: 'cargo fmt --all -- --check', cwd: root },
    {
      name: 'Rust lint',
      command: 'cargo clippy --workspace --all-targets -- -D warnings',
      cwd: root,
    },
    { name: 'Rust tests', command: 'cargo test --workspace', cwd: root },
    {
      name: 'Deviations from the reference',
      command: 'cargo run -p bsim-core --example deviations -- --check',
      cwd: root,
    },
  ],
  ashrae140: [
    {
      name: 'Rooms of ASHRAE 140',
      command: 'cargo test -p bsim-core --release --test ashrae140 -- --include-ignored',
      cwd: root,
    },
  ],
  boptest: [
    {
      name: 'Whole building of BOPTEST',
      command: 'cargo test -p bsim-core --release --test boptest -- --include-ignored',
      cwd: root,
    },
  ],
  examples: [
    { name: 'Core build', command: 'cargo build -p bsim-core', cwd: root },
    { name: 'Examples in Python and C', command: 'node examples/test.mjs', cwd: root },
  ],
  protocols: [
    { name: 'Core and BMS build', command: 'cargo build -p bsim-core -p bsim-bms', cwd: root },
    { name: 'BMS over every protocol', command: 'node tests/protocols/run.mjs', cwd: root },
    { name: 'BACnet client', command: 'node tests/protocols/bacnet.mjs', cwd: root },
    { name: 'OPC UA client', command: 'node tests/protocols/opcua.mjs', cwd: root },
    {
      name: 'Modbus client behind a gateway',
      command: 'node tests/protocols/modbus-gateway.mjs',
      cwd: root,
    },
  ],
  templates: [
    {
      name: 'Core and BMS release build',
      command: 'cargo build --release -p bsim-core -p bsim-bms',
      cwd: root,
    },
    {
      name: 'Test of the template runs',
      command: 'node --test tests/templates/run.test.mjs',
      cwd: root,
    },
    { name: 'Weeks of every template', command: 'node tests/templates/run.mjs', cwd: root },
    {
      name: 'Weeks of the cold rooms',
      command: 'cargo test -p bsim-core --release --test cold_rooms -- --include-ignored',
      cwd: root,
    },
    {
      name: 'A week of the cabinets',
      command: 'cargo test -p bsim-core --release --test cabinet_control -- --include-ignored',
      cwd: root,
    },
    {
      name: 'Weeks of the goods in the supermarket',
      command: 'cargo test -p bsim-core --release --test supermarket -- --include-ignored',
      cwd: root,
    },
    {
      name: 'A day of the supermarket with boreholes',
      command: 'cargo test -p bsim-core --release --test borehole',
      cwd: root,
    },
  ],
  app: [
    { name: 'App packages', command: 'npm ci', cwd: app },
    { name: 'App lint and format', command: 'npm run lint', cwd: app },
    { name: 'App types', command: 'npm run typecheck', cwd: app },
    { name: 'App unit tests', command: 'npm test', cwd: app },
    { name: 'App build', command: 'npm run build', cwd: app },
    // The end-to-end tests start both.
    { name: 'Core and BMS build', command: 'cargo build -p bsim-core -p bsim-bms', cwd: root },
    {
      name: 'App end-to-end tests',
      command: 'npx playwright test',
      cwd: app,
      // The CI runners have no graphics card, so the 3D view must not ask for WebGPU.
      env: { BSIM_FORCE_WEBGL: '1' },
    },
  ],
}

const wanted = process.argv.slice(2)
const unknown = wanted.filter((name) => !Object.hasOwn(groups, name))
if (unknown.length > 0) {
  console.error(`Unknown group: ${unknown.join(', ')}. Use: ${Object.keys(groups).join(', ')}.`)
  process.exit(2)
}

const onGitHub = process.env.GITHUB_ACTIONS === 'true'
const names = wanted.length > 0 ? wanted : Object.keys(groups)

for (const step of names.flatMap((name) => groups[name])) {
  console.log(
    onGitHub ? `::group::${step.name}: ${step.command}` : `\n> ${step.name}: ${step.command}`,
  )
  const start = performance.now()
  const result = spawnSync(step.command, {
    cwd: step.cwd,
    // CI makes the tools behave as on the runners, for example by refusing `test.only`.
    env: { ...process.env, CI: 'true', ...step.env },
    // npm and npx are .cmd files on Windows, which only start through a shell.
    shell: true,
    stdio: 'inherit',
  })
  if (onGitHub) console.log('::endgroup::')

  if (result.status !== 0) {
    const reason = result.error?.message ?? result.signal ?? `exit code ${result.status}`
    const message = `${step.name} failed (${reason}): ${step.command}`
    console.error(onGitHub ? `::error::${message}` : `\n${message}`)
    process.exit(1)
  }
  console.log(`${step.name} passed in ${((performance.now() - start) / 1000).toFixed(1)} s`)
}

console.log('\nAll checks passed.')
