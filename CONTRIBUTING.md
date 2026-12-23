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
