# Third-party software

What ships with the program may only have the licences listed in `deny.toml`, and fonts may also have the Open Font License. The checks are described in [CONTRIBUTING.md](CONTRIBUTING.md#licences). Assets have their own list, [assets/CREDITS.md](assets/CREDITS.md).

## Used only by developers, never shipped

No part of these is in the program or linked to it, so their licences do not have to be on the list.

| Tool | Used for | Licence |
|---|---|---|
| OpenModelica | Runs the reference models in `validation/`. Only the curves it calculates are in the repository, and only tests read them | AGPL-3.0 |
| Modelica Buildings Library, Modelica Standard Library | The parts that the reference models are built from | BSD |
| Weather year TMY3 for Denver, from NREL by way of the Modelica Buildings Library | The ASHRAE 140 cases in `validation/ashrae140/`. Only tests read it | BSD, as the library: see [validation/ashrae140/README.md](validation/ashrae140/README.md) |
| [BOPTEST](https://github.com/ibpsa/project1-boptest) 0.9.0 | Runs its test case `singlezone_commercial_hydronic` for `validation/boptest/`. The curves that it calculates and values from its model are in the repository, and only tests read them | BSD, 3 clauses: see [validation/boptest/README.md](validation/boptest/README.md) |
| PyFMI, with Python, NumPy, pandas and others from conda-forge | BOPTEST runs on them, in the container of `validation/boptest/Dockerfile`. Nothing of them is in the repository | LGPL-3.0 for PyFMI, and open licences for the rest |
| Weather year IWEC for Copenhagen, from ASHRAE by way of BOPTEST | Six weeks of it are in the curves of `validation/boptest/`. Only tests read them | (c) 2001 ASHRAE, all rights reserved: see [validation/boptest/README.md](validation/boptest/README.md) |
| Docker | Runs OpenModelica and BOPTEST | Apache-2.0 for the engine. Docker Desktop has its own terms |
| [CoolProp](https://github.com/CoolProp/CoolProp) 8.1.0 | `scripts/make-refrigerant-tables.py` calculates the tables in `core/data/refrigerants/` and the values that their test compares them with. Only these numbers are in the repository, and only the tables are in the program | MIT |
| cargo-deny | Checks the licences of the Rust crates | MIT or Apache-2.0 |
| bacpypes3 | A client in the BACnet trial, `trials/bacnet/`, and in the test `tests/protocols/bacnet.mjs` | MIT |
| [pymodbus](https://github.com/pymodbus-dev/pymodbus) 3.16.3 | The unrelated Modbus client in the tests of the first slice, `tests/slice-1/client.py`, and of the gateway, `tests/protocols/modbus_gateway_client.py` | BSD-3-Clause |
| [asyncua](https://github.com/FreeOpcUa/opcua-asyncio) 3.0.1 | The unrelated OPC UA client in the test `tests/protocols/opcua.mjs`. It runs as a program of its own | LGPL-3.0-or-later |
| uv | Gets Python, and bacpypes3, pymodbus and asyncua for those tests | MIT or Apache-2.0 |
| npm packages in `DEVELOPER_TOOLS` in `scripts/check-npm-licences.mjs`, and the packages they need | Build, lint and test the app | Mostly MIT. `app/package-lock.json` has the licence of each |

Never move one of these into the program. `validation/tests/independence.test.mjs` checks that nothing in `app/`, `core/` or `bms/` refers to OpenModelica.

## Video

The app exports videos as MP4 with H.264, because the standard players of Windows and macOS play it. Nothing was added for the encoder:

- **The encoder is in Electron already.** The app asks for it with WebCodecs. Chromium uses the encoder of the graphics card or of the system where there is one: Media Foundation on Windows and VideoToolbox on macOS. Otherwise it uses OpenH264, which is compiled into Chromium. Its licence is BSD-2-Clause, and it is in `LICENSES.chromium.html`. FFmpeg is not used to encode.
- **[mediabunny](https://github.com/Vanilagy/mediabunny) writes the MP4 file.** It is in the page, under MPL-2.0. The app uses it unchanged. Whoever changes one of its files must publish that file under the same licence.
- **H.264 has patents, and a software licence does not cover them.** Via LA licenses most of them: [its terms](https://www.via-la.com/licensing-2/avc-h-264/). According to them, videos that everyone can watch on the internet without paying cost nothing. The offer of Cisco to pay for OpenH264 is only for the files that Cisco has built, and not for the copy in Chromium. Before the app is sold or given to very many people, whoever publishes it must check whether it needs a licence of its own.

## What the checks cannot see

The checks read the licence that each package states for itself. Some packages contain other software too:

| Package | Contains | Licence of that part |
|---|---|---|
| `electron` (MIT) | Chromium, Node.js and many libraries, listed in its `LICENSES.chromium.html` | Mostly BSD and MIT. FFmpeg, a separate library file in Electron, is LGPL-2.1 or later, and so are parts of the browser engine |
| `libsqlite3-sys` (MIT) | SQLite | Public domain |

The package therefore includes Electron's own `LICENSE` and `LICENSES.chromium.html`, and leaves FFmpeg as the separate file it is.

Two more things are in the package without being a crate or an npm package:

| What | Licence |
|---|---|
| The Rust standard library, in the core and the BMS | MIT or Apache-2.0. Rust comes with a list of what is in it, `COPYRIGHT-library.html`, which the app shows |
| NSIS, in the installer for Windows and the program that removes the app. electron-builder adds it with its plug-ins, such as `nsis7z.dll` and `StdUtils.dll` | zlib for NSIS. The two plug-ins are LGPL-2.1 or later. They are not part of the app, but are in the file that people download |

`scripts/write-licence-list.mjs` makes the list that the app shows from all of this.
