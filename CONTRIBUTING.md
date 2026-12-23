# Contributing

Building Simulator is source-available under the [PolyForm Noncommercial License 1.0.0](LICENSE).

## Folders

Folders that do not exist yet are added when they are first needed.

| Folder | Content |
|---|---|
| `core/` | Engine, equipment, protocols, equipment link |
| `bms/` | The BMS |
| `app/` | Desktop app and 3D |
| `templates/office/`, `templates/supermarket/` | The two templates. Your own buildings are saved outside the program |
| `equipment/` | Equipment descriptions |
| `examples/` | Example equipment software in Python and C |
| `validation/` | Reference curves and published deviations |
| `assets/` | Materials, with source and licence for each |
| `scripts/` | Scripts for working on the code |

## Check a change

Set up [Rust](#core-and-bms-rust) and [Node.js](#app-electron) first. Then run this from the root of the repository before you push:

```
node scripts/check.mjs
```

It runs every check below in order and stops at the first one that fails, with a non-zero exit code. To run only one part, add `rust` or `app`. Close the app first: the script reinstalls the packages in `app/node_modules`, and Windows cannot replace files that are in use.

| Part | Checks |
|---|---|
| `rust` | Format, linter, tests |
| `app` | `npm ci`, linter and format, types, unit tests, build, end-to-end tests |

GitHub runs the same script on Windows and on macOS (Apple Silicon), for every pull request and every push to `main`. The workflow is `.github/workflows/ci.yml`. All its jobs must pass before a change is merged. To add or change a check, edit `scripts/check.mjs`; the workflow follows.

The script starts the end-to-end tests with `BSIM_FORCE_WEBGL=1`, because the computers at GitHub have no graphics card. The 3D view must then use WebGL instead of WebGPU.

When an end-to-end test fails on GitHub, the run has an artifact `playwright-traces-<system>` with a trace and a screenshot for each failed test. Unzip it and open a trace from `app/` with `npx playwright show-trace <path to trace.zip>`. On your own computer they are in `app/test-results/`.

## Core and BMS (Rust)

### Before you start

1. Install [rustup](https://rustup.rs). It installs the Rust version pinned in `rust-toolchain.toml` the first time you run `cargo` here.
2. Install a linker:
   - **Windows:** Visual Studio Build Tools with the "Desktop development with C++" workload.
   - **macOS:** the Xcode command line tools, with `xcode-select --install`.

### Commands

Run these from the root of the repository.

| Task | Command |
|---|---|
| Build | `cargo build --workspace` |
| Format | `cargo fmt --all` |
| Check the format | `cargo fmt --all -- --check` |
| Lint | `cargo clippy --workspace --all-targets -- -D warnings` |
| Test | `cargo test --workspace` |
| Show the version of the core | `cargo run -p bsim-core -- --version` |
| Show the version of the BMS | `cargo run -p bsim-bms -- --version` |

The format check, the linter and the tests must pass before a change is merged. Commit `Cargo.lock` when it changes.

### The BMS never depends on the core

The BMS reaches the equipment only over the network protocols, as a real one does. `bsim-bms` may therefore never depend on `bsim-core`, directly or through another crate. The test in `bms/tests/independence.rs` fails if it does.

## App (Electron)

### Before you start

1. Install [Node.js](https://nodejs.org) 22.12 or later.
2. In `app/`, run `npm ci`. It also downloads Electron.

### Commands

Run these in `app/`.

| Task | Command |
|---|---|
| Start the app with hot reload | `npm run dev` |
| Build | `npm run build` |
| Format | `npm run format` |
| Lint and check the format | `npm run lint` |
| Check the types | `npm run typecheck` |
| Unit tests | `npm test` |
| Build and run the end-to-end tests | `npm run e2e` |
| Run the end-to-end tests on the last build | `npx playwright test` |
| Run one end-to-end test on the last build | `npx playwright test e2e/start.spec.ts` |

The linter, the type check and all tests must pass before a change is merged. Commit `package-lock.json` when it changes.

### Where the code goes

| Folder | Content |
|---|---|
| `src/main/` | The main process: windows and access to the computer |
| `src/preload/` | The only bridge between the page and the main process. `api.ts` lists what the page can reach |
| `src/renderer/` | The page: 3D view and panels |
| `tests/unit/` | Unit tests (Vitest) |
| `e2e/` | Tests that start the built app (Playwright) |

The page runs in a sandbox without Node. To give it something new, add it to `src/preload/api.ts` as one narrow function, never a general one such as "read any file".
