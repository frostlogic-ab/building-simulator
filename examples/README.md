# Examples: a smart heater in Python and in C

An electric heater of 2 kW, run by a program of its own. The program measures the room and holds it at 21 °C. The first two do exactly the same, so choose the language that you like. The third is the one in Python once more, and [answers on the network itself](#answer-on-the-network-yourself).

| Language | Equipment folder | You need |
|---|---|---|
| Python | [`python/smart_heater/smart-heater-python`](python/smart_heater/smart-heater-python) | Python 3.9 or newer |
| C | [`c/smart_heater/smart-heater-c`](c/smart_heater/smart-heater-c) | A C99 compiler. **Windows:** Visual Studio 2022 or its Build Tools, with "Desktop development with C++". **macOS:** the Xcode command line tools |
| Python, with its own Modbus server | [`python/smart_heater_modbus/smart-heater-modbus`](python/smart_heater_modbus/smart-heater-modbus) | Python 3.9 or newer |

No other packages are needed, also not for Modbus. The first two folders have three files each:

| File | What it is |
|---|---|
| `equipment.json` | The heater itself: its size, sensors, actuator and look, and the program that runs it |
| `smart_heater.py`, `smart_heater.c` | The controller. This is the file to change |
| `equipment_link.py`, `equipment_link.h` | A helper that talks to the simulator. You can use it in your own equipment as it is |

You also need the app: [install it](../docs/install.md), or [start it from the code](../CONTRIBUTING.md#app-electron).

## Start it from the app

### 1. Copy the folder to your own equipment

Run this from the root of the repository.

**Python on Windows,** in PowerShell. `python --version` must print 3.9 or newer:

```powershell
$own = "$env:APPDATA\Building Simulator\equipment"
New-Item -ItemType Directory -Force $own
Copy-Item -Recurse examples\python\smart_heater\smart-heater-python $own
```

**Python on macOS,** in Terminal. The last line is there because Python is called `python3` on a Mac:

```sh
xcode-select --install   # Only if "python3 --version" does not work
own="$HOME/Library/Application Support/Building Simulator/equipment"
mkdir -p "$own"
cp -R examples/python/smart_heater/smart-heater-python "$own"
sed -i '' 's/"python"/"python3"/' "$own/smart-heater-python/equipment.json"
```

**C on Windows.** Copy it in PowerShell:

```powershell
$own = "$env:APPDATA\Building Simulator\equipment"
New-Item -ItemType Directory -Force $own
Copy-Item -Recurse examples\c\smart_heater\smart-heater-c $own
```

Then open **Developer Command Prompt for VS 2022** from the Start menu, and build it there:

```bat
cd /d "%APPDATA%\Building Simulator\equipment\smart-heater-c"
cl smart_heater.c
```

**C on macOS,** in Terminal:

```sh
xcode-select --install   # Only if "cc --version" does not work
own="$HOME/Library/Application Support/Building Simulator/equipment"
mkdir -p "$own"
cp -R examples/c/smart_heater/smart-heater-c "$own"
cd "$own/smart-heater-c"
cc -o smart_heater smart_heater.c
```

### 2. Place the heater

1. Start the app and choose **Add equipment**. The heater is under **Your own**.
2. Choose it, and click the floor where it should stand.
3. The app asks whether the program may start. Choose **Start program**.

Under **Your programs** on the left, the heater is now **In step**. Choose 600× at the bottom. The clock begins on a winter night with the ventilation off: the heater uses a little power, and the room stays at 21 °C.

## Change the code

Work in the folder that you copied, not in this one.

1. Open `smart_heater.py` or `smart_heater.c` there, and change `SETPOINT` to 23. Save it.
2. **C on Windows:** Windows cannot replace a program that runs. Choose the heater under **Your programs**, then **Stop program**.
3. **C:** build it again with the same command.
4. Choose the heater under **Your programs**, then **Restart program** or **Start program**.
5. The app asks again, because the program has changed. Choose **Start program**.

The heater goes to full power, and the room gets warmer.

## Start it from a debugger

The app then waits for a program that you start yourself, and never asks for permission.

1. In the `equipment.json` that you copied, change the line with `"program"` to this, and save it:

   ```json
   "program": {}
   ```

2. Place the heater, if it is not in the building yet. Under **Your programs** it says **Not connected**. Choose it to see its port, such as `127.0.0.1:7021`.
3. Start the program in your debugger, as below. The app says **In step**.

The program connects to port 7021. If the app shows another port, set the environment variable `BSIM_LINK_PORT` to it before you start the program.

When you stop the program, the heater turns off and the building goes on. Start the program again, and it carries on. To let the app start it once more, put the old line back.

## Stop at a breakpoint

Stop in the function `step`. It is called once for each second of the building. While you look around, **the time of the building stands still too**, and the app says **Waiting for it**. Continue, and time goes on.

**Python in Visual Studio Code,** with the Python extension from Microsoft: open the equipment folder and then `smart_heater.py`. Click to the left of the line `err = …` to set a breakpoint. Press F5 and choose **Python File**.

**Python in a terminal,** in the equipment folder. On macOS, write `python3`:

```
python -m pdb smart_heater.py
(Pdb) break step
(Pdb) continue
(Pdb) p s
(Pdb) continue
```

`p s` prints what the sensors measure. `clear 1` removes the breakpoint.

**C on Windows,** in the Developer Command Prompt, in the equipment folder. This needs Visual Studio itself, not only its Build Tools:

```bat
cl /Zi smart_heater.c
devenv /debugexe smart_heater.exe
```

In Visual Studio, open `smart_heater.c`, click to the left of the line `double err = …` and press F5.

**C on macOS,** in the equipment folder:

```
cc -g -o smart_heater smart_heater.c
lldb ./smart_heater
(lldb) breakpoint set --name step
(lldb) run
(lldb) next
(lldb) print err
(lldb) continue
```

`breakpoint delete 1` removes the breakpoint.

## Answer on the network yourself

In the first two examples, the simulator answers for the heater on the network. A real product has a server of its own, and so has the third one. Copy the folder `smart-heater-modbus` in the same way, and place **Smart heater (Modbus)**. Its **Network** tab says that its own program answers.

| File | What is different |
|---|---|
| `equipment.json` | `network` says where the program listens, and has its list of registers. `points` is empty |
| `smart_heater.py` | It starts the server, takes the setpoint from a register, and puts what it measures in others |
| `modbus_server.py` | A small Modbus TCP server on `127.0.0.1`, written for this example. It needs only what comes with Python, so there is no package and no other licence. You can use it in your own equipment as it is |

The setpoint is holding register 40001, in 0.1 °C. Add the heater to the BMS when the app offers that, and change the setpoint there. The BMS then talks to the program itself, and the simulator does not take part. Stop the program, and the BMS says that the heater is silent.

It listens at port 5101. If another program has that port, change it in both `smart_heater.py` and `equipment.json`. [The equipment link](../docs/equipment-link.md#answer-on-the-network-yourself) says more.

## If something is wrong

| You see | Do this |
|---|---|
| The heater is not under **Your own** | Look for `equipment.json` directly in `equipment/smart-heater-python` or `equipment/smart-heater-c`, in the `Building Simulator` folder of step 1 |
| **Stopped**, right after the start | Choose the heater under **Your programs**. It says why, and shows what the program printed |
| Its output says **there is no such program** | **C:** build it first. **Python:** it is not found by the name in `equipment.json`. Write its whole path there, such as `"/opt/homebrew/bin/python3"` |
| `Cannot listen on 127.0.0.1:5101` | Another program has that port, for example the same heater in another building. Close it, or change the port |
| `No building waits for this program` | The app must run with the heater in the building, and show the same port |
| `cl` is not recognized | Use the Developer Command Prompt, not an ordinary one |

## Go on from here

- [New equipment](../docs/new-equipment.md): change the body, the sensors and the look, or calculate physics of your own.
- [The equipment link](../docs/equipment-link.md): every message, free running, and what happens when a program crashes.
- `node examples/test.mjs` tests the examples. Build the core first, with `cargo build -p bsim-core`.
