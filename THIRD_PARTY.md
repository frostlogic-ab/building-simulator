# Third-party software

What ships with the program may only have the licences listed in `deny.toml`, and fonts may also have the Open Font License. The checks are described in [CONTRIBUTING.md](CONTRIBUTING.md#licences). Assets have their own list, [assets/CREDITS.md](assets/CREDITS.md).

## Used only by developers, never shipped

No part of these is in the program or linked to it, so their licences do not have to be on the list.

| Tool | Used for | Licence |
|---|---|---|
| OpenModelica | Runs the reference models in `validation/`. Only the curves it calculates are in the repository, and only tests read them | AGPL-3.0 |
| Modelica Buildings Library, Modelica Standard Library | The parts that the reference models are built from | BSD |
| Docker | Runs OpenModelica | Apache-2.0 for the engine. Docker Desktop has its own terms |
| [CoolProp](https://github.com/CoolProp/CoolProp) 8.1.0 | `scripts/make-refrigerant-tables.py` calculates the tables in `core/data/refrigerants/` and the values that their test compares them with. Only these numbers are in the repository, and only the tables are in the program | MIT |
| cargo-deny | Checks the licences of the Rust crates | MIT or Apache-2.0 |
| bacpypes3 | A client in the BACnet trial, `trials/bacnet/` | MIT |
| uv | Gets Python and bacpypes3 for that trial | MIT or Apache-2.0 |
| npm packages in `DEVELOPER_TOOLS` in `scripts/check-npm-licences.mjs`, and the packages they need | Build, lint and test the app | Mostly MIT. `app/package-lock.json` has the licence of each |

Never move one of these into the program. `validation/tests/independence.test.mjs` checks that nothing in `app/`, `core/` or `bms/` refers to OpenModelica.

## What the checks cannot see

The checks read the licence that each package states for itself. Some packages contain other software too:

| Package | Contains | Licence of that part |
|---|---|---|
| `electron` (MIT) | Chromium, Node.js and many libraries, listed in its `LICENSES.chromium.html` | Mostly BSD and MIT. FFmpeg, a separate library file in Electron, is LGPL-2.1 or later, and so are parts of the browser engine |
| `libsqlite3-sys` (MIT) | SQLite | Public domain |

An installer must therefore include Electron's own `LICENSE` and `LICENSES.chromium.html`, and leave FFmpeg as the separate file it is.
