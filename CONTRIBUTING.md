# Contributing

Building Simulator is source-available under the [PolyForm Noncommercial License 1.0.0](LICENSE).

## Folders

Folders that do not exist yet are added when they are first needed.

| Folder | Content |
|---|---|
| `core/` | Engine, equipment, protocols, equipment link |
| `bms/` | The BMS |
| `local-api/` | What the local APIs of the core and the BMS share: who may connect, and the types for the app |
| `app/` | Desktop app and 3D |
| `templates/office/`, `templates/supermarket/` | The two templates: see [templates/README.md](templates/README.md). Your own buildings are saved outside the program |
| `buildings/` | Small test buildings, and the JSON Schemas of the building files in `buildings/schema/` |
| `equipment/` | One folder for each built-in type of equipment, and the JSON Schema of its file in `equipment/schema/` |
| `examples/` | Example equipment software in Python and C |
| `validation/` | Reference curves and published deviations |
| `assets/` | Materials, fonts and weather, with source and licence for each |
| `scripts/` | Scripts for working on the code |
| `tests/` | Tests of the whole program: with software from others, and of [every template](templates/README.md#the-test-of-every-template) through a week in each season |
| `tests/slice-1/` | One test for each point that the first slice must meet, with the real programs. Results are in `docs/slice-1.md` |
| `trials/` | Trials of a risky part before it is built, each a Cargo workspace of its own. Their results are in `docs/trials/` |
| `trials/` | Programs that try out a library before the product uses it, each with its own Cargo workspace. Results are in `docs/trials/` |

## Check a change

Set up [Rust](#core-and-bms-rust), [Node.js](#app-electron) and [cargo-deny](#licences) first. Then run this from the root of the repository before you push:

```
node scripts/check.mjs
```

It runs every check below in order and stops at the first one that fails, with a non-zero exit code. To run only one part, add `licences`, `release`, `rust`, `ashrae140`, `boptest`, `examples`, `protocols`, `templates` or `app`. Close the app first: the script reinstalls the packages in `app/node_modules`, and Windows cannot replace files that are in use.

| Part | Checks |
|---|---|
| `licences` | Licences of the Rust crates, the npm packages and the assets |
| `release` | The version is the same everywhere and has its changes, and the scripts of the [release](docs/release.md) |
| `rust` | Format, linter, tests, deviations from the reference curves |
| `ashrae140` | The rooms of ASHRAE 140 through a year, in a release build |
| `boptest` | A whole building against one of BOPTEST for six weeks, in a release build. It does not need BOPTEST itself |
| `examples` | The [examples](examples/README.md) in Python and C, run by the core. It needs Python 3 and a C compiler |
| `protocols` | The BMS against the office over all three protocols, which must give the same values. Then clients from other authors: `bacpypes3` over BACnet and `asyncua` over OPC UA against the office, and `pymodbus` against 40 devices behind a Modbus gateway. It needs [uv](https://docs.astral.sh/uv/getting-started/installation/), which gets Python and the clients by itself |
| `templates` | Every template through a week from each of its saved moments, with its BMS, in a release build: energy balance and normal temperatures. Then the cold rooms of the office for some weeks, the cabinets of the library for one, and those of the supermarket for one in each season: goods, frost and defrost. It takes more than an hour on a fast computer, most of it for the supermarket. See [templates/README.md](templates/README.md#the-test-of-every-template) |
| `app` | `npm ci`, linter and format, types, unit tests, build, build of the core and the BMS, end-to-end tests |

GitHub runs the same script on Windows and on macOS (Apple Silicon), and the licence checks on Linux, for every pull request. A push to a branch without a pull request, or to `main`, starts nothing. The workflow is `.github/workflows/ci.yml`. Of the part `templates`, it runs only one day of each template, and leaves out the weeks of the goods in the supermarket. Each night, `.github/workflows/nightly.yml` runs all of that part on what is on `main`. All its jobs must pass before a change is merged. To add or change a check, edit `scripts/check.mjs`; the workflow follows.

The script starts the end-to-end tests with `BSIM_FORCE_WEBGL=1`, because the computers at GitHub have no graphics card. The 3D view must then use WebGL instead of WebGPU.

When an end-to-end test fails on GitHub, the run has an artifact `playwright-traces-<system>` with a trace and a screenshot for each failed test. Unzip it and open a trace from `app/` with `npx playwright show-trace <path to trace.zip>`. On your own computer they are in `app/test-results/`.

### The whole office

[docs/office.md](docs/office.md) shows that the office works as a whole. Run this after a change that several systems of it depend on:

```
node scripts/office.mjs
```

It runs the weeks of the office with its BMS, the dependencies between its systems, every device over all three protocols, and the end-to-end tests of the app with a release build of the core. It leaves out the tests that only look at the supermarket. The test with 72 people runs alone, because it measures frames per second. At the end it makes the package, and goes through section 3 of the spec in it. All of it takes about 50 minutes, and ends with one table. A part that fails does not stop the others. When a test only passed on another try, or the frame rate was not judged because there is no graphics card, the result says so. To run only some parts, add `weeks`, `dependencies`, `protocols`, `app`, `people` or `package`. It needs `npm ci` in `app/` and [cargo-deny](https://github.com/EmbarkStudios/cargo-deny) first. Without a graphics card, set `BSIM_FORCE_WEBGL=1`. GitHub runs it each night on both systems.

- **`app/e2e/packaged-office.spec.ts`** goes through section 3 of the spec in the packaged app. It is skipped without a package, so run `npm run package` in `app/` before it.
- **The known limits are written once,** in [docs/office.md](docs/office.md#known-limits). The app shows them under **Help** > **Known Limits**, and `scripts/changes.mjs` makes that page with the package. Use only smaller headings, paragraphs, lists of one level, bold text and code there.

### The first slice

[docs/slice-1.md](docs/slice-1.md) shows that the first slice does what section 12 of the spec asks. Run its tests after a change to the physics, a controller, the BMS or how the app follows the core:

```
node scripts/slice-1.mjs
```

It also needs [uv](https://docs.astral.sh/uv/getting-started/installation/), which gets Python and `pymodbus` by itself, and `npm ci` in `app/`. It takes about eleven minutes, because one point is about real time, and ends with a table of the ten points. Add numbers to run only those points, such as `node scripts/slice-1.mjs 5 8`. On a computer without a graphics card, set `BSIM_FORCE_WEBGL=1`: the test in real time then runs by itself, and all of it takes about 25 minutes. GitHub runs it for every pull request, and shows the table on the page of the run.

- **Each point has a file in `tests/slice-1/`.** Some run the building themselves, with `Building` in `building.mts`. The others run a test that exists elsewhere, and take what it prints after `measured: ` or, in the app, its annotations of the type `measured`. A test that is renamed or measures nothing fails there.
- **`client.py` is the outside program.** It may use nothing of ours but the address list that the core exports.
- **Points 5 and 8 are tested in the app,** in `app/e2e/slice-1/`. The other end-to-end tests leave that folder out, because point 5 needs uv.

## Licences

No GPL, AGPL or noncommercial code may be in the program, and every asset must be allowed in marketing videos. [THIRD_PARTY.md](THIRD_PARTY.md) says what is used only by developers, and what the checks cannot see.

Install [cargo-deny](https://github.com/EmbarkStudios/cargo-deny) once, after Rust:

```
cargo install --locked cargo-deny@0.22.3
```

| Task | Command |
|---|---|
| Check the Rust crates | `cargo deny check licenses` |
| Check the npm packages that ship with the app | `node scripts/check-npm-licences.mjs` |
| Check the files in `assets/` | `node scripts/check-assets.mjs` |
| Test the two scripts | `node --test scripts/tests/licences.test.mjs` |

- **The accepted licences** are in `deny.toml`, for Rust and npm alike. If a package fails, use another package. Do not add a licence to the list without asking.
- **A new npm package counts as shipped,** also in `devDependencies`. If only developers use it, add it to `DEVELOPER_TOOLS` in `scripts/check-npm-licences.mjs`.
- **A new asset** needs a row in `assets/CREDITS.md` in the same commit. Only CC0, the Open Font License for fonts, and our own work are accepted. Weather may also be CC BY 4.0, if its credit text is in `assets/CREDITS.md`: see [Weather](#weather).

## Core and BMS (Rust)

### Before you start

1. Install [rustup](https://rustup.rs). It installs the Rust version pinned in `rust-toolchain.toml` the first time you run `cargo` here.
2. Install a linker:
   - **Windows:** Visual Studio Build Tools with the "Desktop development with C++" workload.
   - **macOS:** the Xcode command line tools, with `xcode-select --install`.

### Commands

Run these from the root of the repository.

- **`target/` is emptied when it is larger than 12 GB,** on Windows, because Cargo never removes old builds. `npm start`, the checks of oIDE and `node scripts/check.mjs rust` do it before they build, with `scripts/trim-build.mjs`. A folder in use is kept. The next build then takes about two minutes.
- **Leave out `-p` where you can,** such as in `cargo test --test office`. With `-p`, Cargo gives the dependencies fewer features, and builds and keeps most crates a second time: about 1 GB and 45 seconds.
- **Each work tree needs its own `target/`.** With a shared one, Cargo can give you the program of another work tree without an error.

| Task | Command |
|---|---|
| Build | `cargo build --workspace` |
| Format | `cargo fmt --all` |
| Check the format | `cargo fmt --all -- --check` |
| Lint | `cargo clippy --workspace --all-targets -- -D warnings` |
| Test | `cargo test --workspace` |
| Test one file of the core. A file that runs the whole office for hours belongs in `core/tests/whole_office.rs` too, so that it does not hold up the others | `cargo test -p bsim-core --test office` |
| Measure how long a step of the whole office takes, and in which part of the physics | `cargo bench -p bsim-core --bench office` |
| Compare that with `main`, on this computer | `node scripts/speed.mjs` |
| Run a week of the office in batch, which must take less than 20 minutes | `node scripts/speed.mjs --week` |
| Measure how long the air network takes in each step | `cargo bench -p bsim-core --bench air_network` |
| Measure how long a water network of 200 branches takes in each step | `cargo bench -p bsim-core --bench water_network` |
| Measure the same for an electrical network with 200 loads | `cargo bench -p bsim-core --bench electric_network` |
| Run a building for 30 simulated days without a window | `cargo run --release -p bsim-core -- run buildings/one-room --batch --days 30 --out run.csv` |
| Run it for one day and record chosen points every minute | `cargo run --release -p bsim-core -- run buildings/one-room --batch --days 1 --record outdoor/temperature --interval 60 --out run.csv` |
| Run it for a week with real weather, from a day in July | `cargo run --release -p bsim-core -- run buildings/one-room --batch --days 7 --weather stockholm-2019 --weather-from 2019-07-22 --out july.csv` |
| Run it for a week and write whether the heat adds up, and how warm each room was in each hour. With `--followers`, its BMS runs along: `--help` says how | `cargo run --release -p bsim-core -- run buildings/one-room --batch --days 7 --report report.json` |
| Run every template for a day from each saved moment, with its BMS | `node tests/templates/run.mjs --days 1` |
| Check a building folder | `cargo run -p bsim-core -- check buildings/one-room` |
| Check that a building can go on from a saved moment, and list what does not match | `cargo run -p bsim-core -- check BUILDING --moment FILE` |
| Test the room model through a year against ASHRAE 140 | `cargo test -p bsim-core --release --test ashrae140 -- --include-ignored` |
| Test a whole building for six weeks against BOPTEST. Takes about two minutes | `cargo test -p bsim-core --release --test boptest -- --include-ignored` |
| Test the cold room and the freezer room of the office for a week in winter and in summer, and for weeks without defrost. Takes about ten minutes | `cargo test -p bsim-core --release --test cold_rooms -- --include-ignored` |
| Test that every cabinet and cooler of the library holds its goods for a week. Takes about four minutes | `cargo test -p bsim-core --release --test cabinet_control -- --include-ignored` |
| Write the JSON Schemas again after a change to the building model or the equipment format | `cargo run -p bsim-core --example write_schemas` |
| Write `validation/deviations.md` again after a change to the physics, a controller, the equipment or `buildings/one-room` | `cargo run --release -p bsim-core --example deviations` |
| Run a building for an app that connects to it. `--help` says how | `cargo run -p bsim-core -- serve buildings/one-room` |
| List the templates and what can be chosen, or copy one. `--help` says how | `cargo run -p bsim-core -- templates --templates templates` |
| Make the saved moments of a template again after a change to it: see [templates/README.md](templates/README.md) | `cargo run --release -p bsim-core -- make-moments templates/office` |
| Run it from a saved moment | `cargo run -p bsim-core -- serve BUILDING --moment FILE` |
| Print how to reach each device over the network. `--out` writes a CSV and a JSON file for each | `cargo run -p bsim-core -- addresses buildings/one-room` |
| Make a folder for a new type of equipment of your own, which every building and the app then find | `cargo run -p bsim-core -- new-equipment "Smart heater"` |
| Copy an example to your own equipment, as the app does when you choose one | `cargo run -p bsim-core -- copy-equipment examples/python/smart_heater/smart-heater-python` |
| Run a building with a type of equipment of your own, and its program | `cargo run -p bsim-core -- serve BUILDING --equipment FOLDER` |
| Test for a whole minute that three Modbus clients at once get correct answers | `cargo test -p bsim-core --test modbus -- --ignored` |
| Write the table of a refrigerant again, after `pip install CoolProp==8.1.0` | `python scripts/make-refrigerant-tables.py propane`, or `carbon-dioxide` |
| Write the TypeScript types of the local API again after a change to its messages | `cargo run -p bsim-core --example write_api_types` |
| Show the version of the core | `cargo run -p bsim-core -- --version` |
| Print what the BMS reads from each device, while the building runs | `cargo run -p bsim-bms -- list buildings/one-room/bms` |
| Run the BMS, while the building runs | `cargo run -p bsim-bms -- run buildings/one-room/bms` |
| Allow the programs of that equipment to start, as the app asks | `cargo run -p bsim-core -- allow BUILDING --equipment FOLDER` |
| Run the BMS in step with the simulated time. `--help` of both programs says how | `cargo run -p bsim-bms -- run buildings/one-room/bms --follow PORT` |
| Run the BMS for an app that connects to it. `--help` says how | `cargo run -p bsim-bms -- run buildings/one-room/bms --api` |
| Write the TypeScript types of the local API of the BMS again after a change to its messages | `cargo run -p bsim-bms --example write_bms_api_types` |
| Test that the BMS holds the room at 21 °C, from Sunday evening to Tuesday evening at 600x and for ten minutes at 1x. Takes ten minutes | `cargo test --release -p bsim-bms --test with_core -- --include-ignored` |
| Test for a whole simulated day at 600x that the BMS polls at exactly its interval | `cargo test -p bsim-core --test followers -- --ignored for_a_day` |
| Measure the speed that one room reaches with the BMS | `cargo test --release -p bsim-core --test followers -- --ignored --nocapture speed` |
| Write the device list of the BMS in a template again after a change to points or addresses. Each device gets the usual protocol of its type | `cargo run -p bsim-core -- addresses templates/office --for-bms templates/office/bms/devices` |
| The same for `buildings/one-room`, where everything is over Modbus TCP | `cargo run -p bsim-core -- addresses buildings/one-room --protocol modbus-tcp --out buildings/one-room/bms/devices` |
| The same for `buildings/modbus-gateway`, with 40 room units behind a gateway | `cargo run -p bsim-core -- addresses buildings/modbus-gateway --for-bms buildings/modbus-gateway/bms/devices` |
| Show the version of the BMS | `cargo run -p bsim-bms -- --version` |

The format check, the linter and the tests must pass before a change is merged. Commit `Cargo.lock` when it changes.

### The same run twice

The same building and the same commands must always give the same run. In everything that is simulated:

- Take the time from `clock::Moment`, never from the computer.
- Take random numbers from the `Random` that the clock hands to each step. Its seed is in `building.json`.
- Use `BTreeMap` and `BTreeSet`. The order of a `HashMap` differs between runs.

The linter refuses the computer's time and unordered collections in `core/`. Code outside the simulation may use them with an `#[expect]` that says why.

### It must stay fast

The whole office has to hold 60×, so a step of the core may take 8.3 ms. [docs/performance.md](docs/performance.md) has the numbers for each computer, and what limits them.

- **On each pull request,** the job **Speed** gives a warning when a step of the office takes 20% longer than before. It does not fail. Look at the table on the page of the run to see which part of the physics it is.
- **Measure first.** The bench `office` splits a step into the parts in `core/src/physics/domain.rs`.
- **What did not change is not calculated again.** A branch of a network keeps its losses until its flow, its size or what flows in it changes. When a branch gets a new number that its losses depend on, say so: see `forget` in `core/src/physics/network/solver.rs`.
- **The results stay the same, bit for bit.** Run a day before and after with `run --batch --interval 60`, and compare the two CSV files.

### Heat must add up

Heat in, heat out and heat stored must agree within 0.5% in every test of the physics:

- Each part that holds or moves heat returns a `HeatReport` for every step, in `Simulation::heat_reports`.
- Tests run the building with `assert_balance` from `core/tests/common/mod.rs`. It names the part that loses heat.

### The engine must follow the reference

`core/tests/validation.rs` runs each curve in `validation/reference/` in the engine, and [validation/deviations.md](validation/deviations.md) has the result. The cases and their limits are in `core/tests/common/deviations.rs`, and those of the heating and the cooling in `heating_deviations.rs` and `cooling_deviations.rs` beside it. `buildings/one-room` and `buildings/two-rooms` are the buildings of the curves, and the cooling has the usual sizes of the room cooler, the dry cooler and the buffer tank in `equipment/`. So [create the curves again](validation/README.md#create-the-curves) after a change in one of them.

- **When a limit is broken,** fix the cause in `core/src/physics/`. A wider limit needs a reason, which is written in the file.
- **A new curve needs a case.** The test fails when a curve is not compared.
- **Choose the limit before you compare,** and write down why in `validation/README.md`. If it has to be widened, say so there.
- **The speed in `deviations.md`** is not checked. After a change that can make the engine slower, measure it again as that part of the file says.
- **Rooms with sun have no curves either.** `core/tests/ashrae140.rs` runs the cases in [validation/ashrae140/](validation/ashrae140/README.md) through a year, and compares them with published ranges. A value outside its range needs a cause in `core/tests/common/ashrae140.rs`, and one that is inside again must lose it.
- **The whole building of BOPTEST** is in [validation/boptest/](validation/boptest/README.md), with its curves and limits. `core/tests/boptest.rs` runs it. A debug build of the example `deviations` leaves that part of the file as it is.
- **The refrigerant circuit has no curves either.** `refrigeration_deviations.rs` compares it with published data of real machines, which are in [validation/refrigeration/](validation/refrigeration/README.md) with their sources. The app shows some of these numbers, and takes them from `deviations.md` when it is built.
- **A new part that nothing can check** gets a row in `cooling_coverage.rs` that says so.
- **The electrical network has no curves.** It is compared with the hand calculations in `core/tests/common/hand_calculations.rs`, which may not use any code of the engine for the expected values.

### Rooms, sun and people

`buildings/four-rooms` has several rooms, with a hand calculation for each part in `core/tests/rooms.rs`. `buildings/one-room` keeps equal neighbours, no sun and no hours of use, because the reference curves are made for it.

- **Heat goes through a side to the next room** when the side names that room, and the next room names this one on its opposite side. Both sides need the same size, and the same construction with its layers the other way round. A side has one room behind it.
- **One open hall can be several rooms,** so that each part has its own temperature. `openings` of a room says to which others it is open. Air that is blown into one part can then leave from another, and warm and cold air flow past each other as through an open door. The sides there face `same-temperature`, because air and not a wall carries the heat.
- **The sun shines only on a building with a `location`.** It comes from the real weather, or from a clear sky when the building has none. Each window needs a `g_value`, and a side can have an overhang or a blind in front.
- **People, lighting and equipment follow the hours in `in_use` of a room.** A room without them starts empty. `core/src/model/occupancy.rs` has the numbers and where they come from.
- **The number of people is the point `<room>/people`.** It is changed as a physical part is, and the network cannot see it. In a room with hours, they are there only in those hours.
- **CO₂ and moisture go with the air,** in `core/src/physics/air_content.rs`. The air of several rooms mixes where their ducts meet. The room unit measures the CO₂.
- **Water settles on cold metal:** on a coil with cold water, on an evaporator as frost, and on a heat recovery wheel, which gives most of it back to the other air. `Simulation::water` and `Simulation::outdoor_exchange` have all water in the building and what comes and goes, and `core/tests/entrance.rs` checks that nothing is lost. A new part that takes water from the air must be in both.
- **The doors of an entrance** are in `core/src/physics/entrance.rs`. Everyone in the rooms that are open to each other uses them, so more people bring in more outdoor air.
- **A new point of the equipment comes last,** so that the addresses of the others stay the same. A sensor with noise takes random numbers and so changes the run of every building that has it.

### Equipment

A type of equipment is a folder with an `equipment.json`: body, connections, sensors, actuators, controller, points and look. Built-in types and your own use the same format and the same code.

- **To add a built-in type,** make its folder in `equipment/` and add it to `BUILT_IN` in `core/src/equipment.rs`. The program contains a copy of the file, so it needs no folder when it runs.
- **To add a kind of part** that bodies can use, add it to `core/src/equipment/parts.rs`. Everything there can also be used in own equipment. The rest of the code may not know any type of equipment by name.
- **[docs/new-equipment.md](docs/new-equipment.md) is for those who describe their own.** `core/tests/user_equipment.rs` loads its example, and `e2e/user-equipment.spec.ts` runs it, so that needs Python 3.
- **Own equipment is read again when its file changes.** `core/src/equipment/own.rs` does that. A mistake never stops the building: it keeps the last version that worked, and `equipment_problems` in the local API says what is wrong. So a message about a mistake must say what can be there instead.
- **A type can change while its equipment is in the building.** A new kind of part must therefore cope with another kind of part under the same id when the plant is built again.
- **To add a 3D part,** add it to `app/src/renderer/equipment/parts/` and to `ShapeName` in `core/src/equipment/description.rs`, so that a wrong name is found.
- **A `custom` part is calculated by a program.** `core/src/physics/custom.rs` keeps count of the heat that it holds, so that it cannot make energy without a report in the balance.
- **To add a kind of controller function,** add it to `core/src/equipment/controller.rs` and give it a file in `controller/`. A function sees only what is measured and asked for, never a true value.
- **To let the library offer a type,** set `placeable` to true. The type then needs a default for every size and setting, so that one can be placed without any questions. For several lengths or kinds, add `versions`, and let the other sizes be so many `times` the length.
- **Give a water port its `line`,** such as `heating-supply`. The app then offers only ports on the same line. A valve needs none: it is on the line of what it is connected to.
- **To let the room unit move a motor,** give the motor `follows_room` with the name of a status. It follows the first equipment in the same room that has that status, and is asked for 0% if there is none. The radiator, the ceiling panel and the chilled beam work this way.
- **To let it need electricity,** give it a port for a cable, and `power` with what its electronics use. What its parts use is added by itself. Without `power` it runs as if it always had some. Its controller then stops with a breaker: say in `restart` of each [function](core/src/equipment/controller.rs) what a real one still knows when the power comes back.
- **In a building without an `electricity-supply` everything has power,** as in those from before there was electricity. In one with a supply, equipment without a cable is dead. What is added from the library is plugged in at the nearest place.
- **Radiators and hand valves have no cable.** The room unit feeds the small motor of a radiator valve through its signal wire, so the valve shuts when the room unit has no power.
- **To test heating water in a room,** use `buildings/radiator-room`. `buildings/one-room` stays as it is, because the reference curves are made for it.

### Weather

`core/src/physics/weather.rs` reads a year of real weather and gives smooth values between the hours. The program contains a copy of each file in `assets/weather/`, so it never downloads anything. `core/src/outdoors.rs` decides between that and a temperature that is set by hand.

- **To add a place or a year,** run `node scripts/fetch-weather.mjs NAME LATITUDE LONGITUDE YEAR`. It takes SMHI's measurements from the nearest stations that have nearly every hour, and the sun from SMHI's model. Then add the file to `YEARS` in `weather.rs`, and to `assets/CREDITS.md` with the credit text that the script prints.
- **The credit text must be shown** wherever the weather is, also in a video. The app takes it from the file.
- **Clouds and lying snow are calculated** once for each hour of the year, from the sun and from what fell and melted. What falls is snow below 0 °C, rain above 2 °C, and some of each between. A file may leave out its last column, `precipitation_mm`: then it never rains or snows there.
- **A temperature set by hand wins** until it is let go with `follow-weather`, also when the start date changes. The humidity, the wind and the sun stay real. With real weather, nothing outdoors jumps: every change takes the ten minutes of `SWITCH_TIME`, and so does undoing it. Without real weather, a change by hand is there at once. The sky is then clear over a building with a `location`, and there is no sun on any other. Whether snow lies follows a temperature that is set by hand, because it fell in other weather.
- **The weather has a date of its own.** July weather can run on a January day. The sun stands as it does at `Weather::time`, not at the time of the building.
- **In `building.json`,** `weather` has the year and the day to begin with. Without it, the outdoor temperature is set by hand.

### Refrigerants

`core/src/physics/refrigerant.rs` says how a refrigerant circuit is calculated. It knows no refrigerant: everything it needs is in a table in `core/data/refrigerants/`, which a script makes from CoolProp. The table says which version of CoolProp it comes from, and which pressures and temperatures it covers. The script also writes what CoolProp says between the points of the table, and `core/tests/refrigerant.rs` checks that the table differs by less than 0.5% there.

To add a refrigerant, add it to `REFRIGERANTS` in the script and run that. Its lowest temperature must be above the melting point at the highest pressure. Then add it to `RefrigerantName` in `core/src/equipment/refrigeration.rs`, let the test compare its table too, and write the JSON Schemas again. The pressure at which the table begins must be below every pressure that the circuit can get.

- **To test a CO₂ plant,** use `buildings/co2-plant`: the `co2-plant` with its `gas-cooler`, and evaporators in a chilled store and a freezer store. `core/tests/co2_plant.rs` says how far the pressures may be from their setpoints, and compares the plant with the [trial](docs/trials/co2-trial.md). Its numbers come from `cargo run --release --manifest-path trials/co2/Cargo.toml -- loads`.
- **To test cabinets and coolers,** use `buildings/cabinets`: one refrigerated cabinet of each kind and three cold rooms with a small CO₂ plant, without a BMS. `core/tests/cabinet_control.rs` checks that each holds its goods for a week.
- **All cabinets have the same controller,** `core/src/equipment/controller/cabinet.rs`, and so has the `ceiling-cooler`. How warm the goods get in a cabinet is in `core/src/physics/display_case.rs`. It also says how much cold air comes out over the floor and how much mist is on the glass, which the app gets in `cases` of the state. It has no coil: `core/src/physics/cabinet.rs` gives it a simple one, to compare it with measurements, and equipment has an `air-evaporator`.
- **A `safety-valve` is the only way out of a circuit.** What it lets out is lost. A change of the pipes or of the charge fills the circuit again.
- **Oil and the heat in the motors are not calculated.** A person sets them, and a sensor that measures a `setting` tells the controller. The protection then does what a real one would.

### Changing the building while it runs

- **To add a command** that changes the building, add it to `Edit` in `core/src/model/commands.rs`. It makes a new building, which is checked as a loaded one is. Undo then works by itself.
- **Equipment can wait for its connections.** With an open port that is `required`, it is in the building but not in the physics: `Building::at_work` leaves it out with its pipes, and what is connected only to it. Everything else then has exactly the values that it has without it. `bsim-core check` gives a warning.
- **A change that cuts off equipment in use is refused.** In use is what `at_work` has. So it counts too when equipment is connected only to something that waits. Equipment that is removed or replaced by another type may stop itself, but not what depends on it.
- **`core/src/model/joining.rs` says what a port can be connected to,** and `routing.rs` lays the pipe or duct along the floor and the walls. Its length is that of the route, so the pressure loss and the 3D view follow from one line. Equipment that moves gets its routes laid again.
- **Equipment that is added or moved must fit in its room.** `check_place` in `core/src/model/check.rs` uses `look.size` from the `equipment.json`, so that box must be around all of its 3D model. A building that is loaded is not checked for this, so that older ones still open. Equipment of another type keeps its back where the old one had it, so what stands against a wall still does.
- **A breaker is a setting that a hand changes,** so opening one is an `Edit::MoveByHand` that can be undone. When it switches itself off, only its point changes. The building in the files still has it on.
- **After a change, the networks are built again** and everything that was there keeps its state, found by id. A new kind of part that holds heat or anything else from step to step must take it over in `Lists::continue_from` in `core/src/equipment/plant.rs`, or in `continue_from` of its network.

### Saved buildings and moments

A building is saved by `core/src/model/file.rs`, and holds what someone has built. A moment is one JSON file with the complete state of a run: physics, controllers, sensors, random source and clock. `core/src/model/moment.rs` writes and reads it.

- **Saving writes only the files that have changed.** An unchanged building stays byte-identical, so Git sees no change.
- **Going on from a moment must give the same data as a run that never stopped.** `core/tests/moments.rs` compares the two. State that is missing from the moment makes it fail, if a building in the test uses it.
- **To keep the state of something new,** list its fields with `keep!` or `stored!` from `core/src/model/moment/keep.rs`. `keep!` is for a part that the building makes, and puts the state back in it. `stored!` is for a plain value. Leave out what follows from the building or from the points.
- **A moment belongs to one building,** which it knows by the `id` in `building.json`. When the building has changed since, state goes back to what still matches, by id. The rest starts from normal values, and `Simulation::differences` lists it.
- **When the building has other weather than the moment,** the weather goes over from one to the other as after a change in a run. See `Outdoors::restored`.
- **Raise `FORMAT_VERSION`** in `moment.rs` when an older moment can no longer be read correctly. A moment of another version is refused.
- **Opening is no command of the local API.** Another building or moment is another run, with a `bsim-core serve` of its own.

### Back to a kept moment

`keep-moment` and `return-to-moment` of the local API put a run back without starting another one. The film view does that before each shot, and when it closes, and so does a tour of the building.

- **What is kept is a saved moment,** with what that leaves out: the building, the activity list, the trend logs, what can be undone, and what passed through the ducts and pipes, also of the refrigerant. State that is missing from the moment is therefore wrong here too.
- **Whoever holds the clock hears the time anew.** `Hold::run_until` does nothing when the clock has gone back since the holder last waited. The BMS goes back to the alarms and decisions that it had at that moment, which it keeps in `bms/src/past.rs`. If it only forgot them, it would decide anew and write over what people have set. A program of your own gets a `reset`.
- **Whoever remembers something of the run must begin anew** when `Simulation::returns` is another number. The next state in the local API has everything, and says `went_back`.
- **Until the run goes back, saving saves the kept moment and its building,** so nothing that a shot does gets into the files. Only the shots themselves do.
- **It is refused while the run is recorded,** because a recording has one line of time.
- **When the client that has kept a moment leaves,** the core puts the run back itself. So a window that closes in the middle of a shot leaves nothing behind.

### Templates and older buildings

[templates/README.md](templates/README.md) says what a template is and how to make one. `core/src/model/template.rs` copies them, and saves a building as one.

- **The code may not know a template by name,** and neither its rooms nor its equipment. A test in `core/tests/template.rs` searches for the names. What a new template needs is a new kind of option, or something in the shared library.
- **When the format of the building files changes,** raise `FORMAT_VERSION` in `core/src/model/file.rs`, and add an `Upgrade` from the version before to `UPGRADES` in `core/src/model/upgrade.rs`. A field that may be left out needs no new version.
- **An older building is converted when it is read,** and its files stay as they are. When it is saved, the old ones are kept in a folder beside the new ones, such as `version-1`.

### The local API

The app reaches the core over a WebSocket on 127.0.0.1. `core/src/api/protocol.rs` is the one definition of its messages, and `app/src/shared/api.ts` is made from it.

A client offers two subprotocols: `building-simulator` and the key that the core got on standard input. The core refuses every connection with an `Origin` header, because a browser adds one for each web page. `local-api/` decides this for the core and the BMS alike.

- **Every change can be taken back with `undo`,** one step for each command. `set-hand-all` and `set-auto-all` therefore change several actuators in one step, or none of them. `can_undo` in the state says whether there is anything to take back.
- **Only changes over this API can be undone,** and not those of the BMS or of other programs.

### Recordings

A recording is one `.bsimrun` file with a run of the building. `core/src/recorder/run_file.rs` has the format, and is the only code that reads or writes it. The recordings are in `recordings` in the user's own folder: `%APPDATA%/Building Simulator`, or `BSIM_USER_FOLDER`.

- **A file has the model, samples at a chosen interval, the changes of the model and the activity list.** The samples have what the 3D view and the panels show. When you add something to `State` that they show, add it to `Sample` as well.
- **It can be read from any time.** The samples are in parts of 60. The first sample of a part has every value, and so has the first one after a change of the model. The others have only what changed. To jump, read the part that has the time.
- **A file that was cut off opens up to its last full sample.** Each sample is written out at once with a checksum.
- **When you change the format, raise `FORMAT_VERSION`.** An app that is too old then says so.
- **A day of the office takes about 82 MB** with a sample every 10 seconds. A test in `core/tests/run_file.rs` measures it, and allows 200 MB.
- **A page never gets a path.** It asks the core for the name of a file in the list, and the core reads only those.

### The network protocols

`bsim-core serve` gives each device with points a Modbus TCP port of its own, from 5021 up in the order of `equipment.json`. `core/src/protocols/modbus.rs` says how the registers work. Those of a type with `"protocol": "bacnet-ip"` also answer over BACnet/IP, behind one router at port 47808. A person can choose other protocols for each device, which is `protocols` in the `equipment.json` of the building. `core/src/protocols/bacnet.rs` says how.

- **The servers follow the building.** A device that is added gets the next free port, and keeps it for the rest of the run. One that is removed stays silent there, because a closed port would slow down the BMS, and so the building. `AddressBook` in `core/src/protocols.rs` says where each device is now.
- **Devices behind a Modbus gateway have no port of their own.** The gateway has `devices` in the `equipment.json` of the building, with a unit number for each, and `Units` in `modbus.rs` answers for them. Its serial line is a lock, so requests wait in turn. It is held in the time of the building, but in real time while that stands still for the BMS. The clock would otherwise wait for itself.
- **The point list of the equipment type decides the addresses.** Add new points last in `equipment.json`, or the registers of the others move.
- **Every device has a BACnet number,** from 1001 up, also when it does not speak BACnet. No other number then changes when it begins to.
- **Priorities belong to the points,** in `core/src/points/commands.rs`, so that every protocol and the app see the same. Whoever cannot choose one has the lowest, `Priority::LOWEST`.
- **The trend logs are taken in the step,** in `core/src/points/trend_log.rs`. The BACnet server only shows them. The library has a log of its own, which would follow the clock of the computer.
- **The library sends the notices of changes.** The device only tells it when a point shows something else, in `core/src/protocols/bacnet/device.rs`.
- **Every device has an OPC UA port,** from 4840 up, for the same reason. `core/src/protocols/opcua.rs` says how it works.
- **The server of an OPC UA device only runs while somebody is connected,** because each takes [12 MB](docs/trials/opcua-memory.md). `core/src/protocols/opcua/front.rs` stands before it. It passes on the messages, and is the only one that knows the address of a client.
- **The certificate and the password of OPC UA are in the user's own folder.** Never write them anywhere else, and set `BSIM_USER_FOLDER` in a test that serves OPC UA.
- **`rusty-bacnet` is pinned to one version.** Run [its trial](docs/trials/bacnet-trial.md) again before you take another one.
- **`node tests/protocols/run.mjs` compares the protocols.** Three BMSes read and write the same office, one over each. It finds new equipment types of the office by itself.
- **`tests/protocols/` also has clients from others.** `node tests/protocols/bacnet.mjs` and `node tests/protocols/opcua.mjs` run them against `templates/office`, and `node tests/protocols/modbus-gateway.mjs` one against `buildings/modbus-gateway`. `building.mjs` starts the office for them.
- **To add a protocol,** add it to `ProtocolName` in `core/src/equipment/description.rs`, and implement `Protocol` from `core/src/protocols.rs` in a file of its own. It gets the devices and a `Network`, which cannot tell a true value. Give it to `Servers::start` in `core/src/main.rs`. In the app, the type check then says what is missing in `src/renderer/ui/details/network.ts`, and the switches need nothing more.
- **`Serving::follow` is called for every change:** of the building, of what a device speaks, and of who may connect. It may not disturb a connection that the change is not about. `core/tests/network_access.rs` checks that with Modbus and BACnet.
- **A program can answer in place of the simulator,** with `network` in its `equipment.json`. The device then has an `own_server`, and no port is opened for it. For a new protocol, add its server to `OwnServer` in `core/src/equipment/description.rs`. The compiler then says what is missing: its rules in `check.rs`, its address list, and how `core/src/protocols/own.rs` asks whether it answers. When such a program has stopped, its port is closed, which slows down the BMS on Windows. Keep `timeout_s` of the BMS short.
- **[docs/connect.md](docs/connect.md) is for those who connect a program.** `e2e/network.spec.ts` runs its example, so it needs Python 3 but no packages.
- **Listen on 127.0.0.1 only,** because these protocols take commands from anyone who reaches them. The one exception is the `open_on` that `Serving::follow` gets, when a person has let the local network in. Listen at that address too then, and never at 0.0.0.0. `core/src/protocols/access.rs` has the rules. Never store it, and never open the local API or the connection of the clock.
- **Tests play the local network with 127.0.0.2.** At the address of a real network card, the firewall of Windows would ask the person at the computer.

### The equipment link

Equipment can have a program of your own as its controller. [docs/equipment-link.md](docs/equipment-link.md) is for those who write one, and `core/src/link/message.rs` has the same messages in code. Change both together, and raise the version when an older program would no longer work.

- **The program is a controller.** Except for a `custom` part, whose physics it is, it sees only what is measured, and its answer is carried out at the same point of the step as that of a built-in one.
- **The clock waits without a time limit,** unless the equipment sets one, so that a breakpoint stops the building too. Never wait for a program on the thread of the clock.
- **A program that has ended or is late is a dead controller.** `Program::is_alive` in `core/src/equipment/controller.rs` decides. Then the actuators are not driven, and `Network` in `core/src/protocols.rs` gives `NoAnswer::Silent`. A new protocol must then not answer at all.
- **Only `--equipment` and the user's own folder bring in equipment of your own.** A building cannot start a program by itself.
- **The links follow the building.** Equipment that is added gets its program too. `Terms` in `session.rs` has all that a program was told: when it changes, the program is started again.
- **The core starts no program that a person has not allowed.** `core/src/link/permissions.rs` keeps that. Never add a way to allow one to the local API: any program that knows the key could then do it. The app writes the permission to the standard input of the core.
- **Set `BSIM_USER_FOLDER`** to another folder in every test that allows a program. The permissions of the person who runs it are then left alone.

### The BMS never depends on the core

The BMS reaches the equipment only over the network protocols, as a real one does. `bsim-bms` may therefore never depend on `bsim-core`, directly or through another crate. The test in `bms/tests/independence.rs` fails if it does.

A BMS project is a folder, such as `buildings/one-room/bms/`. `project.json` says how often devices are read, `devices/` has the address list of each one, as the core exports it, and `control.json` has the schedule, how the supply air is adjusted, the pressure in the ducts, the heating curve, the cold water and the setpoints of the rooms. `alarms.json` and `trends.json` say what raises an alarm and what is stored. `bms/src/config.rs` has the details.

- **All times come from the caller.** `Poller::poll` gets the time of the BMS, so that it can follow the simulated time. Only the time limit for an answer is real time.
- **One interface to all protocols.** `bms/src/poller.rs` asks all devices, and `bms/src/points.rs` knows only values and what to write. `bms/src/modbus_client.rs`, `bms/src/bacnet_client.rs` and `bms/src/opcua_client.rs` do the rest, each for its protocol. An address list says which one a device has.
- **Devices at the same address are asked in turn, over one connection.** They are behind a gateway, which can only ask one at a time. Others are asked at the same time. Exception 10 or 11 makes only that device silent.
- **Another protocol changes only the file in `devices/`.** Everything else names a device and its points by their ids, so trends, schedules and alarms go on. The ids must stay the same.
- **Over BACnet, the devices say what changes.** The BMS reads every point once and subscribes to each. After that it reads one point at every poll, another one each time, to know that the device is there. A device that refuses to send notices is read as a whole at every poll.
- **The clock of the building waits for the notices too.** A device sends all that it has before it answers the next request. When a poll has its answers, nothing is on its way any more. `a_notice_of_a_change_is_there_before_the_answer_to_a_later_question` in `core/tests/bacnet_cov.rs` checks that.
- **Over OPC UA it is the same, but only up to the speed of real time.** A notice needs up to half a second, and at 600× that is five minutes in the building. The BMS then reads every point at each poll, and the clock waits for the answers. `bms/tests/with_core.rs` checks at 600× that every value is from the time of its reading.
- **The BMS trusts an OPC UA device by its certificate.** `Security` in `bms/src/opcua_client/security.rs` keeps those that a person has said yes to, in `bms/opcua` in the folder of the user. `--trust FILE` adds one that nobody is asked about: the app gives that of the core. Set `BSIM_USER_FOLDER` in a test that runs the BMS too.
- **The BMS writes at priority 16,** or at `write_priority` under `bacnet` in `project.json`. `Points::let_go` writes NULL there, and what the next level says is in force. Modbus and OPC UA cannot do that.
- **The BMS writes a value once,** when its own decision changes. Use `Points::decide`, never a write of your own. A change by someone else then stays until the next decision, and `Point::difference` shows it.

### How the BMS holds the room at its temperature

`bms/src/schedule.rs` starts and stops the unit, and `bms/src/control/supply_air.rs` adjusts its supply air setpoint once a minute from what the room unit measures. The room unit also holds the setpoint of the room.

- **`control.json` can be changed while the BMS runs.** It counts from the next reading. With a mistake in it, the BMS prints the problem and goes on with the last settings. The other files are only read at the start.
- **The unit starts early, and does not run through the night.** That is `unit_start` for each day. While it runs at −10 °C, the outdoor air costs about 1.1 kW even with 80% heat recovery, which is twice the 0.5 kW that is lost through the wall and windows. Nights also need no fans then.
- **It starts at 04:00, and at 03:00 on Mondays.** In simulated runs the room was back at 20.5 °C within an hour, also after a night and a day and a half without heating at −13.3 °C. The rest is a margin, because the walls take longer than the air. A day after a longer closing, or a building that loses more, can need an earlier start.
- **Schedules follow the clock on the wall.** `Clock::on_the_wall` gives it. The simulated time is like that already, and the clock of the computer is not.
- **`bms/tests/with_core.rs` starts both programs.** It reads the true temperature from the local API of the core, never through the BMS.

### How the BMS holds a building with radiators

With `heating_curve` and `rooms` in `control.json`, as in `templates/office/bms/`, the radiators heat the rooms, and the unit only gives them fresh air in working hours.

- **The heating curve** is in `bms/src/control/heating_curve.rs`. It sets the water of the substation from the outdoor temperature that the weather station measures. When the station is silent, the last value counts, and the silent device is an alarm.
- **The setpoints of the rooms** are in `bms/src/control/rooms.rs`. At night they are `night_setback_k` lower, and `warm_up_h` before people come they are back. A room with `"occupied": false` keeps its setpoint at night.
- **The BMS writes these setpoints to the room units,** so the ones in `equipment.json` only count until its first reading. `bms/tests/office.rs` checks that they are the same.
- **The supply air follows the room that is most too warm.** It is therefore cooler than the rooms when the sun shines, but it cannot replace a cooling machine: the office gets too warm on sunny days until it has one.
- **The pressure in the ducts** is in `bms/src/control/duct_pressure.rs`. The BMS asks for a little less while no damper is nearly open, and for a little more when one is wide open. A damper that is silent counts as wide open, so that its room does not lose its air. This works with a unit whose setting `pressure-control` is on. Without it, as in `buildings/one-room`, the fans keep the speed that they are asked for.
- **`on_when_open` in `control.json`** lists switches that are on while the unit runs, such as that of the air curtain at an entrance.
- **An alarm limit can be `compared_to` another point.** The water of the substation has no fixed lowest temperature when its setpoint moves with the weather.
- **`every_occupied_room_of_the_office` in `bms/tests/with_core.rs`** runs the office through two cloudy winter workdays. It takes about three minutes, and is ignored unless you ask for it.

### How cold water is made

The chiller, the cold water tank and the dry cooler each have a controller of their own, and `cold_water` in `control.json` only gives the setpoint. `core/tests/chiller.rs` runs them with a cooling load of the tests, from 18 to 100%, and the values that say "Tuned on core/tests/chiller.rs" come from there.

- **`cooling-compressor`** sets the speed of the compressor from the water that leaves. Below its lowest speed the compressor can only stop, and the tank covers the time until it starts again.
- **`compressor-protection`** comes after it, and decides last. It lets the compressor rest after a stop and after a power cut, because nobody then knows how long it has rested.
- **`superheat`** sets the expansion valve, and **`cooling`** the fans of the dry cooler. The fans stop when no brine flows, because still brine says nothing about the rest.
- **The brine counts as water,** also in its freezing point: it never freezes here.
- **The two circuits of a `layered-tank` share the water, but not the pressure.** Only the first one, `up`, gives its expansion vessel the water of the tank.

### Alarms, trends and the feed for the app

- **Alarms** are in `bms/src/alarms.rs`. An alarm stays in the list until its cause is gone and a person has acknowledged it. If the device wants to know about that, name its switch as `acknowledge` in `alarms.json`. The list is not stored: a BMS that starts finds the alarms anew.
- **Trends** are in `data/trends.sqlite` in the project folder. The BMS makes the folder `data` with a `.gitignore`, so that the trends are no change to the building wherever it is saved. Only values that were just read are stored, so a silent device leaves a gap.
- **There is one line of time.** When the time goes back, as when a simulated building starts again from its beginning, the values after it are removed. Do not use one project both with `--follow` and with the clock of the computer, because values older than `keep_days` are removed too.
- **The local API** is started with `--api`. `bms/src/api/protocol.rs` is the one definition of its messages, and `app/src/shared/bms-api.ts` is made from it. It works as that of the core does, with the subprotocol `building-simulator-bms` and a key of its own.
- **It tells only what the BMS has read.** Never add anything that comes from the core another way.
- **Each request says which address it came `from`.** The core knows the BMS by this address only, as any other program, and gives it no special treatment. The app compares the addresses, and names the BMS in the activity list: see `knowBms` in `src/renderer/state/store.ts`.

### The clock waits for the BMS

With `bsim-core serve --followers` and `bsim-bms run --follow`, the BMS gets the simulated time over a connection of its own on 127.0.0.1. The core tells the time and stands still. The BMS polls, and answers with the time of its next poll. The core then runs freely until that time.

- **Nothing but the time goes this way.** Values travel over the network protocols. Both sides refuse a message with any other field.
- **The messages are defined twice,** in `core/src/clock/followers.rs` and `bms/src/time.rs`, because the BMS may not depend on the core. Change both together. `core/tests/followers.rs` runs the two programs against each other.
- **The BMS has a key of its own.** The key of the app would also open the local API.
- **The core waits 5 seconds of real time at most.** Then it lets go of the BMS, which goes on with the clock of the computer and tries to follow again. A poll, with the `timeout_s` of a silent device, must stay well below that.

## App (Electron)

To only open the app, run `npm start` in the root of the repository, after installing Rust and Node.js. It installs the packages, builds the core and the BMS, and starts the app with hot reload. If another program has a port that the Modbus devices of the office need, it gives them others and says which. `cargo run` alone cannot open the app, because the core and the BMS are two programs without a window.

### Before you start

1. Install [Node.js](https://nodejs.org) 22.12 or later.
2. In `app/`, run `npm ci`. It also downloads Electron.
3. In the root of the repository, run `cargo build`. The app starts the core and the BMS from `target/debug`. Run it again after a change to either.

### Commands

Run these in `app/`.

| Task | Command |
|---|---|
| Start the app with hot reload | `npm run dev` |
| Open the [3D trial](docs/trials/3d-trial.md) | `npm run trial` |
| Look at [each 3D part](#equipment-in-3d) alone in a browser | `npm run parts` |
| Build | `npm run build` |
| Format | `npm run format` |
| Lint and check the format | `npm run lint` |
| Check the types | `npm run typecheck` |
| Unit tests | `npm test` |
| Build and run the end-to-end tests | `npm run e2e` |
| Run the end-to-end tests on the last build | `npx playwright test` |
| Run one end-to-end test on the last build | `npx playwright test e2e/start.spec.ts` |
| Measure the speed and the frame rate of the office, for [docs/performance.md](docs/performance.md) | `node ../scripts/speed-in-app.mjs` |
| [Make a package](#make-a-package) for the system you are on | `npm run package` |
| [Record the messages of the core](#test-without-the-core) for the unit tests again | `node tests/fixtures/record.ts` |

The linter, the type check and all tests must pass before a change is merged. Commit `package-lock.json` when it changes.

The app from source starts the core and the BMS that `cargo build` has made. Those are slower than the ones in the package. With `BSIM_RELEASE=1` it starts those of `cargo build --release`.

### Where the code goes

| Folder | Content |
|---|---|
| `src/main/` | The main process: windows and access to the computer |
| `src/preload/` | The only bridge between the page and the main process. `api.ts` lists what the page can reach |
| `src/renderer/` | The page: 3D view and panels |
| `src/renderer/scene/` | The 3D stage: light, materials, shapes, camera and fading |
| `src/renderer/building/` | The building in 3D, drawn from the building file |
| `src/renderer/people/` | The people in it, and the ways on which they walk |
| `src/renderer/equipment/` | The equipment in 3D with its ducts and pipes, and the parts that it is made of |
| `src/renderer/flows/` | The air and the water that move, and the colours of temperatures |
| `src/renderer/placing/` | Choosing where equipment is to stand |
| `src/renderer/film/` | The [film view](#the-film-view): shots, captions, their editor, and the [export of a video](#how-a-video-is-exported) |
| `src/renderer/state/` | What the page knows of the building, and the commands to the core |
| `src/renderer/ui/` | The frame around the 3D view, and its panels |
| `src/renderer/ui/bms/` | The screens of the BMS, and what the BMS tells the page |
| `trial/` | The 3D trial, built apart from the app |
| `parts-page/` | The page that shows each 3D part alone. It is not in the app |
| `tests/unit/` | Unit tests (Vitest) |
| `e2e/` | Tests that start the built app (Playwright) |

The page runs in a sandbox without Node. To give it something new, add it to `src/preload/api.ts` as one narrow function, never a general one such as "read any file".

### How the app follows the core

`src/main/core-process.ts` starts `bsim-core serve` with a new key and stops it with the app. The page gets the port and the key, and nothing else about the process. It connects by itself, in `src/renderer/state/connection.ts`.

- **Everything that the page shows comes from the one `Store`** in `src/renderer/state/store.ts`. Panels read `building`, which has the newest values. The 3D view reads `smoothed`, which moves evenly between two messages.
- **`store.commands.send` never fails.** It gives what came of the command. Show the `reason` when it was refused.
- **The core refuses an `Origin` header,** which Chromium adds to every connection of a page. `src/main/without-origin.ts` takes it away, only on the way to the port of the core. Never loosen the rule in the core instead.
- **When the core cannot start,** the main process shows why in a window of the system. The page only learns that it did not start.
- **Two apps cannot run at once,** because the devices have fixed ports. Set `BSIM_MODBUS_PORT`, `BSIM_BACNET_PORT` and `BSIM_OPCUA_PORT` to give one of them other ports. With 0, they get any that are free. The end-to-end tests do that, with `launchApp` from `e2e/launch.ts`.
- **The app starts with a building** when `BSIM_BUILDING` has its folder, and otherwise with the start page. `BSIM_EQUIPMENT` has folders with equipment of your own, separated as in `PATH`. The core finds those in the user's own folder by itself.
- **Only the main process can allow a program to start.** The page asks the user in `src/renderer/ui/permission.ts`. `allowProgram` in the preload API passes a yes on, and `CoreProcess` writes it to the standard input of the core. Call it for nothing else.
- **The examples come with the app.** `src/main/examples.ts` lists them, and copies one to the user's own folder with `bsim-core copy-equipment`. The page can only ask for one of those by its id. `e2e/program.spec.ts` runs the Python one, also in a debugger, so that needs Python 3. It prints how long the longest frame took.

### How a recording is played

`src/renderer/state/replay.ts` turns the samples into the same messages as the core sends, and gives them to the store. The panels and the 3D view therefore need to know nothing of it. `store.status` is `replay` in the meantime.

- **The building that runs stands still,** and goes on as before when the recording is closed. `store.live` still has it.
- **Nothing can be changed.** `store.commands` refuses every command but those that read recordings. Also turn the control itself off: `changes.areOff` says when.
- **After a jump, the past is another one.** `store.past` then has another number. Whoever collects values over time must begin anew.

### The film view

`src/renderer/film/` has the film view. `film-view.ts` is what the user sees, `player.ts` plays the shots, `run.ts` is the building behind them, and `editor.ts` changes them. The shots are in `film.json` of the building, and `core/src/model/film.rs` says what they contain.

- **A caption has no numbers of its own.** `{ahu-1/air-flow}` in the text stands for the true value of that point now. `captions.ts` has the few other names.
- **The label with the speed** is there whenever time runs faster than 1×, unless the user turns it off. It has the true speed when the computer cannot keep up.
- **With a recording, each shot begins at the time that was shown when the film view opened.** Events that would change the building are left out, and those of the type `show` are not. The shots can still be changed, because they belong to the building that runs.
- **A shot can name something that is gone.** Then its value is a dash, and an event says that it was left out. The core does not refuse such a shot, or equipment could not be removed any more.
- **The credit of the weather is in the picture,** also without captions. Its licence asks for that.
- **While `view.isFilming`,** no other part of the page may react to the keyboard, or remember the speed or the values. What happens in a shot is put back.

### Guided tours

A tour goes from stop to stop, with a text that has live numbers in it. **All of its texts and places for the camera are data,** in `equipment/` and `templates/`, and never in the app.

- **A type of equipment has its tour in `tour` in its `equipment.json`.** It is in the tab "How it works", above the list of all parts. A stop names parts of the body and the side to look from. The app works out where that is, because a larger unit is drawn larger.
- **A building has its tours in `tours.json`:** one of the building, and one of its BMS. [templates/README.md](templates/README.md#how-to-make-one) says how to write them. `core/src/model/tour.rs` has the format of both kinds.
- **`src/renderer/ui/tour.ts` plays them.** It knows nothing of the page. `tour-list.ts` puts the stops on the page, and `building-tour.ts` has what only a tour of the building needs.
- **The tour of a piece of equipment changes nothing.** It sets `tourStop` in `View`, and the camera follows that.
- **A tour of the building may change it,** so it keeps a moment as the film view does, with the same `LiveRun`. It goes back before each stop, and at the end. While `view.isBorrowed`, in a film or in such a tour, no other part of the page may remember what happens, and the user can change nothing.
- **The camera flies with `rig.fly`,** which cuts when the user wants less motion.

### How a video is exported

`exportFilm` in `src/renderer/film/export.ts` plays the shots over a recording and writes an MP4. The computer may be as slow as it likes, because nothing in it follows the real time.

- **The film has a clock of its own.** Each frame is exactly 1/30 or 1/60 of a second after the one before it. `stage.now` is that time while the film is exported. Whatever moves in the 3D view must use it, and never `performance.now()`, or it jumps in the video. It must also ask `stage.lessMotion`, and never the browser: a video has all of its movement, whatever the user has chosen for the app.
- **It needs a recording,** so that the same shot can be exported again and shows the same. `replay.advance` waits for the parts of the file that a frame needs. Each shot begins with a cut, `Stage.settle`: what fades or moves to its place arrives there, and what goes on all the time, such as a fan or the streaks in a duct, begins again with `stage.onCut`.
- **Film quality is in `QUALITY` in `src/renderer/scene/picture.ts`,** and the shadows are in `daylight.ts`. Each frame is drawn several times, a part of a pixel apart. The live view must never use it.
- **What is written in the picture comes from the film view itself.** `overlay.ts` makes an image of its elements, with the styles in `picture.css` and `labels.css` and nothing else. The names of the rooms stand in an element with the id `labels` there too, because `labels.css` asks for it. In `picture.css`, give sizes in `cqw` and `cqh`, which are parts of the picture, and never in `vw`, which are parts of the window.
- **The page never sees a path.** `createVideo` in the preload API asks the user where to save the video, and gives functions that only write in that file. `src/main/videos.ts` calls it `.part` until it is whole. Whatever goes wrong before that, `discard` leaves nothing of it. A whole video is never removed: when it cannot replace the file that has its name, it gets another one.
- **Nobody can change the film while it is exported.** The bar, the picture and the shot editor are `inert` behind the panel, also for the keyboard.
- **The encoder is the one in Electron,** which uses that of the system or of the graphics card where there is one. [THIRD_PARTY.md](THIRD_PARTY.md#video) says what that means for licences.
- **Tests can make drafts.** With `BSIM_DRAFT_VIDEOS=1`, the frames are small and in the quality of the live view. `e2e/export.spec.ts` uses that only on computers without a graphics card, where a frame in Film quality takes many seconds. It answers the window of the system by itself.

### The start page

`src/renderer/ui/start/` has the list of templates and recent buildings: on a page of its own when no building is open, and in the chooser under the name of the building. `src/shared/start-api.ts` has what the page and the main process tell each other.

- **Templates come from the core,** with `bsim-core templates` and `bsim-core copy-template`, because no core with a local API runs yet. The picture, the text and the options are those in `template.json`. Never name a template or an option in the code.
- **The page has a control for each kind of option,** in `options-form.ts`. What can be chosen is worked out in `options.ts`.
- **A building that is left keeps its state.** `keepState` in `src/main/index.ts` saves a moment, also when the app closes, and `src/main/recent.ts` has where. That is in the user data of the app, and not in the building. The recent list goes on from there, and **Open…** begins from the start.
- **One building runs at a time.** `changeBuilding` stops the BMS and the core before the next ones start.
- **Tests keep their files apart** with `BSIM_BUILDINGS_FOLDER`, for copies of templates, and `--user-data-dir`. `launchApp` sets both, and opens a copy of `buildings/one-room` unless `BSIM_BUILDING` is given. With an empty one, the app begins at the start page.

### Opening and saving

The File menu is in `src/main/file-menu.ts`, and `src/main/files.ts` has what it does. The page can only choose from the lists of the start page, and never names a file.

- **To open is to start again.** `bsim-core check` first says whether the building or the moment can run. If not, what is open goes on. Otherwise the main process starts another core and reloads the page.
- **Saving goes through the core,** which knows the building. `withCore` in `src/main/core-link.ts` connects to it for one task.
- **The app asks before changes are lost:** when another building or moment opens, and when the window closes. `launchApp` answers "Don’t Save" when an end-to-end test closes the app.
- **Buildings go to `Building Simulator` in the documents of the user,** unless they choose another folder. Moments go to `moments` in the folder of the building. A moment beside a building opens that building, and any other one opens in the building that is open.
- **"Save As" also takes along `bms` and `moments`.** The app then goes on in the new folder.
- **`e2e/files.spec.ts` answers the windows of the system.** Playwright cannot click in them.

### How the app follows the BMS

`src/main/bms-process.ts` starts `bsim-bms run --follow --api` for the core that runs, and stops it with that core. The page can also stop it and start it again. It gets a port and a key of its own, and connects in `src/renderer/ui/bms/connection.ts`.

- **The screens show what the BMS knows, never the truth.** They read `BmsFeed` in `src/renderer/ui/bms/feed.ts` and nothing else. The linter refuses an import of the state of the core in that folder, and `tests/unit/bms.test.ts` follows the imports of the imports.
- **The screens are built from the project of the BMS.** The heating curve and the tiles of the rooms come from `control`, and are not there when the building has none. Never name a room or a device in the code.
- **`known` stays when the BMS stops,** and so do the trends that were read, in `feed.trend`. Mark them as old wherever they are shown: `status` is then not `running`.
- **A change of the schedule, the heating curve or the setpoints of the rooms is written to `control.json`** in the folder of the building, also under `npm run dev`. Do not commit it by accident when that is one of the repository.
- **When the building is gone, the BMS reads the devices once more** before the app stops it. The Traffic screen then shows that none answers.
- **The project of the BMS is the folder `bms` of the building.** Without it, the page says that the building has no BMS.
- **Nobody tells the BMS about a new device by itself,** as in a real building. The user can add it to the project from the page of the device, or search for it in the BMS. `BmsProject` then writes the address list, which the core has exported or the BMS has found, and the BMS starts again. The same goes for that list.
- **With other ports,** as with `BSIM_MODBUS_PORT`, the BMS runs in a copy of its project folder, which goes with the app. Its settings and trends are put in the building when that is saved, and its trends also when a moment is. The end-to-end tests therefore change nothing in the repository.

### The frame

`createFrame` in `src/renderer/ui/frame.ts` makes the bars and panels. The 3D view belongs in the `stage` that it gives back, which fills the window behind them. The padding of that element is the room that the bars take, and the camera keeps the building out of it.

- **What a panel says is worked out apart from the page,** as in `time.ts` and `systems.ts`. Unit tests can then check it without a browser. Only files that use `dom.ts` touch the page.
- **`View` has what the user looks at:** the chosen system and screen, the selected room or equipment, and how the building is cut open. The 3D view and the panels both follow it.
- **The systems list comes from the points of the building,** by the name of the point. To add a system, add it to `systemsOf`.
- **Everything must fit in a window 860 pixels wide,** which is the smallest one. `e2e/frame.spec.ts` checks that, and that every control works from the keyboard and has a name.
- **The space bar pauses,** except on a control that uses it itself. A slider does not. `USES_SPACE` in `time-bar.ts` has the list.

### How to put something on the 3D stage

- **Build it with `Parts`** from `src/renderer/scene/geometry.ts`. It merges the shapes that share a material, which keeps the view fast. Use `Pieces` for what repeats. The materials are in `materials.ts`.
- **Give it to `stage.show`.** That makes all shaders at once, so that nothing freezes later. Call `stage.refreshLight` when something that casts a shadow has moved.
- **Fade a group with `stage.fades.fade(group, 'glass')`,** or to nothing with `'gone'`, or everything but some of it with `fadeAllBut`. Never change `transparent` or `depthWrite` of a material that is in use: Three.js then builds its shaders again, and the picture freezes.
- **Images go in `assets/`,** with a row in `assets/CREDITS.md`.

### Selecting and labels

A click in the picture, on a tag or in the list on the left only sets `selected` in `View`. `stage-view.ts` follows it: it moves the camera, opens the equipment and fades the rest.

- **`scene/pick.ts` decides what is under the pointer** from boxes, not from the shapes. Around open equipment only other equipment can be hit, so a click beside it goes back to the whole building.
- **`ui/labels.ts` writes in the picture.** `placeTags` and `placeSensors` work out the places as plain numbers, and never put one label on top of another. A tag without room is not shown, and one that is wider than its room leaves out the name.
- **Sensors show what is measured,** as everything on the network does. The tag of a room shows its true temperature, because the picture shows the true state. The core sends it in `room_temperatures`, also for a room that nothing measures.
- **The sensors come from `equipment.json`.** `equipment/sensors.ts` finds where each one is from what it measures, so a new type of equipment needs no code for its labels.
- **What a mouse can choose must be in the list too,** for those who use the keyboard. The tags cannot be reached with Tab.

### Placing equipment

The library in `ui/add-equipment.ts` has every type in `equipment/` that is `placeable`. They are in groups by the kinds of parts that they have, from `GROUPS` in `equipment/library.ts`. A type that does not stand in a room is shown but cannot be chosen yet. A click there sets `placing` in `View`, and anything else that the user looks at ends it.

- **`placing/place.ts` decides where equipment would stand,** as plain numbers in the coordinates of the building file. Close to a wall it gets its back against it, and it never reaches into one. The core checks the place again.
- **`placing/placing-view.ts` follows the pointer and the arrow keys.** The model is the same as in the building, drawn by `scene/guide.ts`.
- **`ui/placement.ts` sends the commands** to add, move and remove, and offers to tell the BMS. The page of the building lists the devices that the BMS looks for in vain, whatever has taken them away.
- **To show a new type in 3D,** add it to `TYPES` in `equipment/type.ts`, and to `createEquipment` in `equipment/installation.ts` if it needs more than a plain box.

### The details panel

`src/renderer/ui/details/` is the panel on the right, for the whole building, a room or a piece of equipment. `panel.ts` and `pages.ts` put it on the page. The other files work out what it says.

- **It is built from the point list of the equipment,** so a new type needs no code here. `points.ts` finds the setpoint of a sensor by its name: `supply-air-setpoint` belongs to `supply-air`.
- **"Off by schedule" means that the BMS wrote Off last,** as the activity list has it. When anyone else did, it is "Off".
- **`controls.ts` works out what can be changed,** from the points and the parts of the equipment, and which command each control sends. `control-panel.ts` puts the controls on the page. What to look for after a change is in `hints.ts`.
- **Every change goes through `Changes`** in `ui/changes.ts`, which says what to look for or why it was refused. `Asked` lets a control show what was asked for until the core has answered. After a refusal it goes back.
- **A slider sends once,** when it is let go or half a second after the last key. One drag is then one entry in the activity list, and one step to undo.
- **Changes of both fans are one entry in the activity list.** `groups.ts` finds the entries that one command made. Sizes are in percent of what they were when the building started.
- **A cabinet is found by its parts too,** never by its type: `cabinetOf` in `cabinets.ts`. That file works out its status, its facts, its controls, its steps in "How it works" and how long its goods stay good. `cabinets-list.ts` puts the list of all cabinets on the page of the building.
- **"How it works" has a text for each kind of part,** in `how.ts`. Add one there with a new kind of part. A type with a [tour](#guided-tours) shows that first. Without the equipment.json, the points take the place of the parts.
- **The Network tab shows what a program reads in each register,** which is never a true value. The core writes the files of the export, with the same code as `bsim-core addresses`.
- **`connection-choices.ts` asks the core what each open port can be connected to,** nearest first, and `replace-form.ts` which type and size to put in the same place.
- **A chart has its past from the moment it is opened,** because `trends.ts` remembers what all charts show. `ui/chart.ts` draws it.

### How the building is drawn

`src/renderer/building/` draws any building from the model that the core sends. Nothing in it may know `buildings/one-room` by name.

- **`plan.ts` works out what to draw,** as plain numbers: walls with the thickness of their layers, windows, doors, floors, stairs and the plant space. The side from which most rooms can be seen is open, and of those the one opposite the most glass. `building-view.ts` builds everything again only when the plan has changed.
- **The floors come from the heights of the rooms.** The ground is at 0. `floorsOf` names them, and skips the number of a floor that the file does not describe. Under a room above the ground with nothing below it, an empty storey is drawn.
- **The file does not say where doors are.** `addDoors` puts one in each wall between two rooms, where no equipment hangs. Equipment that is moved to a door later does not move the door, because the whole building would have to be built again.
- **The furniture follows the `use` of the room,** with one set for each use in `rooms/`. To add one, write a `FurnitureSet` and add it to `rooms/index.ts`. It gives the places for people, and says with `visit` where they walk to. A room with a use that has no set gets only lamps.
- **What repeats is drawn in one go.** `Pieces` in `scene/geometry.ts` draws all pieces of the same `kind` together, for a whole floor. So give two pieces the same `kind` only when they look the same.
- **Small things are left out from far away.** Give a piece that nobody misses there `isDetail`, such as a cup. `NEAR` and `FAR` in `building-view.ts` say from where.
- **The cut is one height,** which `Fades.cutAbove` gives to all materials. It moves down smoothly, and what is above it is then taken out of the picture. The shadows and the light inside stay as they are. `keepUncut` is for what the cut must not reach, such as trees.
- **The light in the rooms** is worked out in `scene/daylight.ts` from a table with all rooms, so a new room needs nothing there. One photo lights them all. `viewpointIn` takes it in the largest room that gets daylight, never in an empty storey. As the sun moves on, a new one is taken, one side in each frame.
- **Directions differ.** The building file has y to the north and z up. The stage has x to the east, y up and z to the south. A plan has z towards the viewer, and `toStage` turns it.
- **The plant space** is drawn around the equipment that stands in no room, on the roof or beside the building, wherever the file puts it.
- **The outside comes from `shell` and `surroundings` in `building.json`.** `core/src/model/exterior.rs` lists the choices, and `Plan.exterior` holds them. To add a wall or roof cover, add it there, give it a material in `plan.ts`, and generate the schemas and the types again. No building may need code of its own.
- **What covers the walls is drawn outside them,** so the rooms and the heat through the walls do not change. `facade.ts` draws the glass front, the edge of the roof and the roof over the doors, and `roof.ts` sloping roofs. A roof with equipment on it is always flat.
- **A glass front closes only what is above the ground.** A basement stays open below it, with the soil and the rock around it.
- **`surroundings.ts` draws the ground around any building,** cut off along its open side, with `trees.ts` and `city.ts`. Take every random number there from `random.ts`, so that a building always looks the same.
- **`conditions.ts` says what the state looks like.** `weatherLook` takes snow, rain and clouds from the weather that the core has calculated, never from the temperature. The season follows the date of the weather. `peopleIn` gives the people that the core has calculated for a room. The lamps follow their power, and the screens and what cooks the hours of the room, as long as its sockets have power: see `light.ts`.
- **In an end-to-end test,** `goToTime` from `e2e/core-clock.ts` takes the building to a time of the day.

### People in 3D

`src/renderer/people/` draws the people, and knows nothing of offices, so that a store can use it for its customers.

- **There are exactly as many as the core has calculated,** in each room and at each moment. It sends them in `people_in_rooms`, from the hours and the point `<room>/people`. When all places of the furniture are taken, the others stand where there is room. `tests/unit/people.test.ts` counts what is drawn, for each hour of a recorded workday. After a change of the hours in the office template, record it again with `node tests/fixtures/record-workday.ts`.
- **`figure.ts` has the poses, and `outfits.ts` the clothes.** All who do the same on a floor are drawn in one go, whatever they wear. Each pose has a figure with fewer corners for far away.
- **`floor.ts` knows where someone can stand and walk.** It takes what is in the way from the shapes of the furniture themselves, so a new piece needs nothing for that.
- **`round.ts` lets someone walk from stop to stop,** around everything on the floor. Where they are follows only from the time, so a film looks the same each time. For a customer, give `Round.through` the stops from the entrance to the checkout, and `pushing` for a trolley.
- **In the office, one person in each room at a time** goes somewhere and back. Nobody walks while the time stands still, or when the user wants less motion.

### Air, water and temperatures in 3D

**The 3D view never shows an effect that the engine did not calculate.** The core sends what truly passes each duct, pipe and part in `flows` of its state, and `src/renderer/flows/` draws only that.

- **Speed and strength** come from the flow, and the colour from the temperature: see `lookOf` and `colourStream` in `streams.ts`. Never add a movement or a colour of your own, not even while a valve closes.
- **Tap water and heating water are two systems.** `tapWaterOf` in `src/renderer/equipment/tap-water.ts` follows the pipes from each water main to the taps, and never looks at a name. The Water view, the colour of the cold pipes and the switch for the water supply all come from it.
- **The lines** along which air and water move come from the connections in the model. What draws a duct, a pipe or a part also gives the middle of it as a `Way`.
- **A route** in `connections.json` says where a duct or a pipe goes. `src/renderer/building/routes.ts` draws it, with its bends, insulation and clips, and brings it to the ports of the equipment, wherever that is now. The core lays the route of what is connected or moved in the app. Without a route, `connections.ts` finds a simple way itself.
- **A `Way` can have branches,** as in a radiator: each says how much of the change in temperature is done where it starts and where it ends. Warm air rises from what a way `warms`, and heat falls from what it `radiates`, by how much warmer the water is than the room.
- **Cooling is a system of its own.** `coolingOf` in `src/renderer/equipment/cooling.ts` finds it as `tapWaterOf` finds the tap water: from the parts that cool, along the pipes. What it finds is no part of the heating.
- **Refrigerant** has the colour of its state, and not of its temperature: see `src/renderer/flows/refrigerant.ts`. The core sends the state in each place of a circuit, and in each section of an exchanger. How fast it moves follows the mass that passes, not the speed of the gas, which nobody could follow. Above the critical point it has a colour of its own, which the legend only has for a refrigerant that gets there on a hot day.
- **Pipes with refrigerant that go the same way are one thick pipe.** The building file has a route for each cabinet, all the way from the plant. `shareOf` in `building/routes.ts` makes pieces of them, `mixedWith` says which pipes are in a piece, and the picture shows the flow of all of them together.
- **The streams are in two textures in `flows/drawing.ts`,** many beside each other in a row, because some graphics cards take no texture that is larger than 2048 each way. They are as large as the building needs, and hold up to 32,768 streams. `co2-plant.test.ts` checks that a store of twice the size fits.
- **The cold air of a cabinet** is in `flows/cold-air.ts`: down the front, back at the bottom and up behind the goods, as much as its fans move. What comes out over the floor is only what the core has calculated in `cases`.
- **The pressure–enthalpy diagram** is `src/renderer/ui/ph-diagram.ts`. `flows/cycle.ts` finds the cycles in the parts and pipes of a circuit, one for each temperature at which a compressor takes its gas, and `flows/saturation.ts` reads the curve from the tables in `core/data/refrigerants/`. A new table is used without a change here. The scale follows from the refrigerant and not from the cycle, so that a cycle can be seen to grow. A corner has the text of the sensor label in 3D where there is a sensor, and else the calculated value, as a gauge would show it. `pointedPart` of `View` is the part that the user points at, in the diagram or in 3D.
- **Cold air** sinks from what a way `cools`, and fans throw the air of a room from where a way `blows`.
- **In a room** the core mixes all air. The streams there show how much air passes and how warm it is, and not where exactly it goes.
- **The colours** are in `scales.ts`, for the 3D view and the legend alike. The streams are drawn after the light and the exposure, so they look the same at night. `tests/unit/flows.test.ts` simulates three forms of colour blindness, and fails when two temperatures of a scale can no longer be told apart.

### Equipment in 3D

`src/renderer/equipment/` draws the equipment from the building that the core sends. `look` in an `equipment.json` names the parts and says where they are. The parts are in `parts/`.

- **All parts work the same way.** `parts/part.ts` has the interface: a part is made for its sizes and its space, and `show` gives it its state. To add a part, make it in a file of its own and add it to `PARTS` in `parts/index.ts`.
- **Sizes come from the building file.** A part calculates how large it is from what it is made for, such as an air flow or a power. When it is longer than usual, it says so in `longerBy`, and the unit grows.
- **Pipes inside equipment** follow from `body` in its equipment.json, for everything that stands on a `frame`: see `piped.ts`.
- **Cooling equipment is put together by hand,** with `Assembly` in `assembly.ts`, because its pipes follow the 3D design. The parts of a refrigerant circuit are in `parts/`: `compressor.ts`, `piston-compressor.ts`, `evaporator.ts`, `expansion-valve.ts`, `oil-separator.ts` and `receiver.ts`. Use them again for a plant of another kind.
- **Frost is drawn thicker than it is.** On a usual day it is thinner than paper. `lookOfFrost` in `parts/evaporator.ts` takes the root of the share of the gap that the core has calculated, so more frost is always thicker.
- **All cabinets have one body,** in `cabinet.ts`. `cabinet-looks.ts` has what differs between a tall cabinet, a counter, an island and so on, and `cabinet-machine.ts` the coil, the fans and the drain. The goods are in `cold-goods.ts`, with the colours of `GOODS` in `flows/scales.ts`.
- **The water under a coil,** in `melt-water.ts` for cabinets and for the coolers of cold rooms, is `drains` in `frost` of the state: what the core lets run off now, as dew or melted. Less frost alone is no water, because dry air takes some of it back.
- **Cabinets far away are drawn together,** by `Crowd` in `crowd.ts`: their goods and doors share a few meshes for the whole store. A part that can be drawn so says it with `fromAfar`. Without this, a store with 40 cabinets had nearly twice as many draw calls. From there, a cabinet also follows the state only ten times a second, except for its doors. So what moves far away in another way must set `hasMoved`.
- **Each mesh costs time in every frame,** whatever its size. `mergePaint` in `src/renderer/scene/paint.ts` makes one mesh of all plain colours in a machine. What moves must be made with `addMoving`, and what fades or disappears by itself marked with `keepApart`, or it is merged with what stands still. What fades by itself but never moves is marked with `keepFading`, and can still be drawn together with others.
- **All fixed parts of a floor are drawn together,** the solid ones and those of glass. `joinPaint` makes a few meshes that look like hundreds of them, and `Together` in `scene/together.ts` draws those of the parts that do not fade just now. It follows the same marks as `mergePaint`.
- **What is simple in furniture is merged by itself.** `Pieces` in `scene/geometry.ts` makes one mesh for each material of all pieces with fewer than 150 triangles of it, and repeats the rest. What moves is left out below 5 pixels. What tells a state must stay: a lamp with its colour in `userData.signal` does by itself. Make needles, flags and marks that move with `addTelling`, and set `seenFromAfar` in the `userData` of any other mesh.
- **What is too small to be seen is left out:** a solid part below 1.5 pixels, and the details of a larger one. `scene/details.ts` finds small shapes by itself. A shape that only looks small, such as the clip around a pipe, says so with `markDetail`.
- **What stands still says so** with `keepStill`, or its place is worked out again in every frame. Do not move it later, or add something to it. `Stage` works out the places once for each frame, and not in each of its passes.
- **A text for screen readers that changes all the time** is written four times a second, with `Pace` in `src/renderer/ui/dom.ts`. In every frame, a long one costs more time than all people in the office.
- **`npx playwright test e2e/life.spec.ts` measures the frame rate** with 72 people at full resolution, and with the page slowed down. Its annotations have the numbers.
- **Parts show true values,** never commanded or measured ones. Fans turn slower than real ones, because the eye could not follow those.
- **`seen` says in words what a part shows.** Screen readers and the end-to-end tests read it, so take it from the shapes and not from the state that came in.
- **Look at a part with `npm run parts`.** The page has sliders for its state and its size. The address can hold them too, for example `?part=damper&position=60` or `?part=controller-box&status=frost`. `from=0.5,0.2,1` is where to look from, `zoom=2` comes closer, and `at=-0.9,0,0` moves what is in the middle. `/cabinets.html` shows whole cabinets at a recorded moment, for example `?look=tall-freezer-1&moment=defrosting`.

### Make a package

`npm run package` makes an installer on Windows x64 and a disk image on Apple Silicon, in `app/dist/`. It needs [cargo-deny](#licences). [docs/install.md](docs/install.md) is for those who install it.

- **What is packed** is in `app/electron-builder.config.mjs`. `scripts/prepare-package.mjs` first builds the core and the BMS for release, and makes the list of licences.
- **`src/main/index.ts` knows where things are,** in the source folder and in the package. In the package, everything beside the app itself is in `process.resourcesPath`.
- **Never write to the packed files.** An update replaces them, and on macOS a change breaks the signature. The user works in a copy of a template.
- **The list of licences** in the Help menu is made by `scripts/write-licence-list.mjs`, from the packages that `check-npm-licences.mjs` checks and the crates that are built into the programs. It stops when a licence is not accepted. Run it to open the list from the source folder.
- **`npx playwright test e2e/packaged.spec.ts`** tests the last package, from a copy outside the source folder. Without a package it is skipped. An old package can fail after a change: make it again, or delete `app/dist/`.
- **What is new** in the Help menu is made from `CHANGELOG.md` by `scripts/write-changes.mjs`.
- **A crate without its licence text** stops the package. Take the text from its repository, put it in `scripts/licences/` and add it to `TEXTS_FROM_SOURCE` in `scripts/write-licence-list.mjs`.

The workflow `.github/workflows/package.yml` makes both packages, installs them, tests them and keeps them as downloads. Start it by hand on the Actions page of GitHub. A version tag starts `.github/workflows/release.yml` instead, which signs them and makes a draft release: see [docs/release.md](docs/release.md).

### Test without the core

`tests/fixtures/one-room.jsonl` is a recording of what the core and the app said to each other in 4 seconds of `buildings/one-room`. `readRecording` in `tests/fixtures/recording.ts` reads it. Give the messages to a `Store` to test a panel or a part of the 3D view.

Record it again after a change to the messages, the building or its equipment: run `cargo build` in the root, and then `node tests/fixtures/record.ts` in `app/`. It needs Node.js 22.18 or later. To have something else happen in it, add a command to `STEPS` in `record.ts`. Values differ a little between recordings, so a test should compare with what is in the recording, not with fixed numbers.

`tests/fixtures/office-water.jsonl` has the tap water of `templates/office` at four moments: at night, when someone uses a tap, with taps held open, and with the supply shut. `node tests/fixtures/record-water.ts` records it again, in about a minute.

`tests/fixtures/office-cooling.jsonl` has the cooling of `templates/office` at three moments: while the compressors run, during a defrost, and after the chiller has stopped. `node tests/fixtures/record-cooling.ts` records it again, in about a minute.

`tests/fixtures/cabinets.jsonl` has the cabinets of `buildings/cabinets` at four moments: in normal use, during a defrost, just after one was switched off, and when its goods are too warm. `node tests/fixtures/record-cabinets.ts` records it again, in about a minute.
