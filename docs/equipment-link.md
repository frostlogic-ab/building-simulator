# The equipment link

Your own program can be the controller of a piece of equipment. It runs as a program of its own, in any language, and talks to the simulator over a local TCP connection. The building waits for its answers. If you stop at a breakpoint in your debugger, the time of the building stops too. It can also [run freely](#timing), as with real hardware.

This is version **1** of the link. [New equipment](new-equipment.md) says how to describe the equipment itself.

## Name the program in the equipment

A type of equipment is a folder with an `equipment.json`. Its controller has a `program` in place of `functions`:

```json
"controller": {
  "interval_s": 1,
  "program": { "command": ["python", "controller.py"] }
}
```

| Field | Meaning |
|---|---|
| `interval_s` | The simulated seconds from one step message to the next: 0.5 to 3600, in whole steps of 0.5 |
| `command` | The program, and then each of its arguments. Leave it out to start the program yourself |
| `timing` | `in-step` or `free-running`: see [Timing](#timing). `in-step` when it is left out |
| `time_limit_s` | How many real seconds the program may take for an answer: 0.1 to 3600. See [Timing](#timing) |

- A program that lies in the equipment folder is taken from there. Any other is found as in a terminal. On Windows, `.exe` can be left out.
- The program runs in the equipment folder.
- What it prints is shown in the app, in the tab **Program** of its equipment: the last 200 lines. It also goes to the standard error of the simulator.
- A program that writes files should do that in a folder `data` in the equipment folder. See [Permission](#permission).
- `points` lists what the simulator offers on the network: sensors, actuators, and [setpoints and statuses](#setpoints-and-statuses) of your program. When the program [answers on the network itself](#answer-on-the-network-yourself), it is empty.

Every type in your own [equipment folder](new-equipment.md#begin-with-a-folder-that-works) is found by itself. Give any other folder to the simulator with `--equipment`:

```
bsim-core serve my-building --equipment my-heater
```

## Answer on the network yourself

There are two ways to be on the network, and `network` in `equipment.json` chooses one:

| `network` | Who answers |
|---|---|
| `"simulator"`, or left out | The simulator offers the `points` over Modbus TCP. Your program needs to know nothing of networks |
| `{ "own": … }` | Your program has a server of its own, as the real product will |

With `own`, say which protocol the program speaks, where it listens, and what it offers there:

```json
"network": {
  "own": {
    "modbus-tcp": {
      "address": "127.0.0.1:5101",
      "points": [
        {
          "id": "setpoint",
          "table": "holding",
          "address": 0,
          "kind": { "number": { "unit": "°C", "min": 5, "max": 30 } },
          "scale": 0.1,
          "writable": true
        }
      ]
    }
  }
},
"points": []
```

| Field of a point | Meaning |
|---|---|
| `table`, `address` | `input` or `holding`, and the number that is sent, from 0 in each table |
| `kind` | A number with its unit and range, or `"switch"` for 0 and 1 |
| `scale` | The value is the number in the register times this. 1 when it is left out. Each register is 16 bits with a sign |
| `writable` | Whether a program on the network may write it. Only for `holding`, and false when it is left out |

- **The simulator opens no port for it.** It gives the port to no other device either.
- **The BMS finds it as it finds every device,** because the points are in the [address list](connect.md#find-the-addresses). The simulator cannot see what your program really has, so keep the two the same.
- **The simulator asks for the first point once a second,** and shows in the app whether the program answers. Any answer counts, also an exception.
- **Listen on 127.0.0.1 only.** Modbus has no password.
- **The program must know its port itself.** A building can therefore have only one piece of equipment for each address. Copy the folder and change the port to have two.
- **It still uses the link** for its sensors and actuators.
- **What others write to your program is not in the activity list,** because the simulator does not see it.

So far the protocol is Modbus TCP. [One of the examples](../examples/README.md#answer-on-the-network-yourself) works this way.

## Permission

A program can do on your computer whatever you can. So the simulator starts one only when you have allowed that exact program. The app asks before the first start, and shows the path and the command. Without the app, use `bsim-core allow`, which asks the same:

```
bsim-core allow my-building --equipment my-heater
```

- You are asked again when the command, or any file in the equipment folder, has changed. So are you while you write the program: this is the price of being sure. Start the program yourself then, as described below.
- Files in the folder `data` do not count, so the program can write there. Do not name a file there in the command: such a file does count.
- Code outside the equipment folder does not count either, such as the packages of Python. Only the program that is started and files that the command names are looked at there.
- One permission is enough for all equipment of the same type.
- Permissions are kept in `allowed-programs.json` in your own folder: `%APPDATA%\Building Simulator` on Windows, `~/Library/Application Support/Building Simulator` on macOS and `~/.config/Building Simulator` on Linux. They are never in a building or in equipment. Delete the file to take all of them back.
- The local API can tell which program is asked about, but it cannot allow one.

A program that you start yourself needs no permission.

## Connect

The simulator listens on 127.0.0.1 only, with one port for each piece of equipment. Your program connects to it.

- **Started by the simulator:** the port is in the environment variable `BSIM_LINK_PORT`.
- **Started by you,** for example from a debugger: the port is 7021 for the first piece of equipment, 7022 for the next, and so on in the order of the building. `--link-port` chooses another first port. `bsim-core serve` prints a line for each, such as `heater-1 equipment-link 127.0.0.1:7021`.

To start a program yourself that the simulator has started until now, choose **Wait for a debugger** in the tab **Program** of its equipment. The simulator ends its own, and the building stands still until yours has connected. **Start program** gives it back to the simulator. This changes nothing in `equipment.json`, and is forgotten when the building is closed.

The building does not take its first step until every program that runs in step has connected. Equipment that is added while the building runs gets its program in the same way, and the building stands still until that has connected. The app shows the port of each program that you start yourself. When a change of `equipment.json` gives a program other sensors, actuators, setpoints, statuses or parts, it gets a `stop`, and is started again with a new `hello`.

## Timing

**In step** is for writing and testing a program. In each round the building stands still until the program has answered. Two runs are then the same, and you can stop at a breakpoint. There is no time limit unless you set `time_limit_s`. With one, the building goes on without a program that is late. The start has 10 seconds even when the limit is shorter.

**Free running** is for a program that must keep up, as with real hardware. The building runs on and never waits. The program gets a `step` every `interval_s`, and the newest answer counts. It still sends one answer to each message, in order. After `time_limit_s` without an answer, or 5 seconds when that is left out, the program counts as dead.

Use free running in real time. Faster than that, the program has less time for each round, and above 100 messages without an answer it gets no more until it answers.

Late answers are not used, but the first one shows that the program is alive again.

`timing` in `equipment.json` is where a program begins. The tab **Program** in the app changes it while the program runs, until the building is closed.

## Messages

Each message is one line of JSON in UTF-8 that ends with a line feed, and has a `type`. A line from your program can have 65,536 bytes at most.

The simulator always speaks first. **Send exactly one answer to each message,** and nothing in between. An `error` is the only message without an answer.

| The simulator sends | Your program answers |
|---|---|
| `hello` | `ready` |
| `step` | `commands` |
| `reset` | `done` |
| `stop` | `done` |
| `error` | Nothing |

### Hello

The first message says what the equipment has.

```json
{"type":"hello","version":1,"equipment":"heater-1","step_s":1.0,"sensors":[{"id":"room-temperature","unit":"°C","min":0.0,"max":50.0}],"actuators":[{"id":"heater","unit":"%","min":0.0,"max":100.0}]}
```

| Field | Meaning |
|---|---|
| `version` | The version of the link that the simulator speaks |
| `equipment` | The id of the equipment in the building |
| `step_s` | The simulated seconds from one step message to the next |
| `sensors` | Each sensor with its unit and range |
| `actuators` | Each actuator that has a motor. All are in %, from 0 to 100 |
| `points` | Only when the equipment has [setpoints or statuses](#setpoints-and-statuses): each of them with its kind |
| `parts` | Only when the program calculates [physics of its own](new-equipment.md#physics-of-your-own): each such part, with the `inputs` that it is told and the `outputs` that it can answer with |

One of the `parts` looks like this:

```json
{"id":"store","inputs":[{"id":"room-temperature","unit":"°C"}],"outputs":[{"id":"power","unit":"kW","min":0.0,"max":2.0},{"id":"room-heat","unit":"kW","min":-3.0,"max":3.0}]}
```

Answer with the version that your program speaks:

```json
{"type":"ready","version":1}
```

If the answer is wrong or has another version, the simulator sends an `error` and closes the connection. It then waits for a program that you start yourself to connect again. One that the simulator started is ended, and its equipment has a dead controller.

### Step

It is time for a round of your controller. In step, the building stands still until you answer.

```json
{"type":"step","time_ms":1768176001000,"sensors":{"room-temperature":21.3},"positions":{"heater":12.0}}
```

| Field | Meaning |
|---|---|
| `time_ms` | The simulated date and time in milliseconds since 1970-01-01 00:00, both on the clocks of the building |
| `sensors` | What each sensor measures, with its delay, noise, offset and rounding, and never the true value |
| `positions` | Where each actuator reports that it is. Only those with a position sensor are here |
| `setpoints` | Only when the equipment has [setpoints](#setpoints-and-statuses): the value of each at the end of the last step |
| `parts` | Only when the program calculates physics of its own: what truly reaches each such part, such as `{"store":{"room-temperature":20.4}}`. These are the only true values, because here the program is the physics |

Answer with what each actuator should do:

```json
{"type":"commands","actuators":{"heater":45.0}}
```

- The actuators move at their real speed. If one takes 60 seconds from 0 to 100%, you see it on its way in `positions`.
- An actuator that you leave out keeps its last command. Until you have commanded it once, it is in its safe position.
- `statuses` has what the program reports for its [statuses](#setpoints-and-statuses), such as `"statuses":{"alarm":true}`. `actuators` can then be left out.
- `parts` has what each part does whose physics the program calculates, such as `"parts":{"store":{"power":1.5,"room-heat":0.8}}`. `actuators` can then be left out.
- A person can put an actuator in Hand in the app. It then follows your commands again when it is back in Auto.

### Setpoints and statuses

With a `setpoint` in `points` of `equipment.json`, the BMS can ask your program for something. With a `status`, the program can report something, such as an alarm:

```json
"points": [
  { "sensor": { "id": "room-temperature" } },
  {
    "setpoint": {
      "id": "setpoint",
      "kind": { "number": { "unit": "°C", "min": 5, "max": 30 } },
      "start": { "value": 21, "unit": "°C" }
    }
  },
  { "status": { "id": "alarm", "kind": "switch" } }
]
```

The simulator offers them on the network, and three messages have a field more. `hello` lists them in `points`, in the same form but without `start`:

```json
{"type":"hello","version":1,"equipment":"heater-1","step_s":1.0,"sensors":[{"id":"room-temperature","unit":"°C","min":0.0,"max":50.0}],"actuators":[{"id":"heater","unit":"%","min":0.0,"max":100.0}],"points":[{"setpoint":{"id":"setpoint","kind":{"number":{"unit":"°C","min":5.0,"max":30.0}}}},{"status":{"id":"alarm","kind":"switch"}}]}
```

`step` has the value of each setpoint in `setpoints`:

```json
{"type":"step","time_ms":1768176001000,"sensors":{"room-temperature":21.3},"positions":{"heater":12.0},"setpoints":{"setpoint":22.5}}
```

`commands` can have a value for each status in `statuses`:

```json
{"type":"commands","actuators":{"heater":45.0},"statuses":{"alarm":false}}
```

- **A `switch` is `true` or `false`.** A `number` has a unit and a range. One with `states` is a [choice](new-equipment.md#sensors-and-actuators): 1 for the first, 2 for the second and so on.
- **A setpoint has the value from the end of the last step.** What someone writes while the building stands still for your program is in the next `step`. Two runs are then the same, whoever is first.
- **A status that you leave out keeps its last value,** also when the program is started again. Until the first report, a switch is `false` and a number is at its smallest.
- **A wrong status gives an [`error`](#error)** with a `field` such as `statuses.alarm`, as a wrong command does.
- **The program cannot change a setpoint.** Only others can.
- **Without setpoints and statuses, the messages have none of these fields,** so a program from before they existed works as it did.

### Reset

The equipment starts anew, for example because it was removed from the building and has come back. Forget everything from before, such as the integral of a controller.

```json
{"type":"reset"}
```

```json
{"type":"done"}
```

### Stop

The building is being closed. It can come at any time, also while the simulator waits for your answer to a step.

```json
{"type":"stop"}
```

```json
{"type":"done"}
```

Then end the program. After 3 seconds the simulator closes the connection. A program that it started is ended 3 seconds after that. If the simulator itself is ended, the connection is closed without a `stop`, so also end when you can read no more.

### Error

Something was wrong with your last answer.

```json
{"type":"error","field":"actuators.heater","message":"101 % is outside the range 0 to 100 %"}
```

`field` names what is wrong. It is left out when the whole message is, for example because it is not JSON.

An `error` about `parts` can also say that the energy of a part does not add up. It comes once, before a `step`, and the answer is still used.

Otherwise, nothing in the wrong answer is used, but it counts as your answer. The building goes on, the actuators keep their last commands, the statuses keep their last values, and the next `step` comes as always. After a line that is too long, the simulator closes the connection.

## What the building does

| Your program | The building |
|---|---|
| Has not connected yet | Stands still, if the program runs in step |
| Takes long to answer, or stands at a breakpoint | Stands still, if the program runs in step without a time limit |
| Does not answer in time | Goes on. The equipment has a dead controller until the next answer |
| Closes the connection, ends or crashes | Goes on. The equipment has a dead controller |
| Is started again, or connects again if you start it yourself | Goes on with it |

**A dead controller** is what real hardware has when its software has failed:

- Each actuator goes to its `safe_position` at its normal speed, or stays where it is, as `equipment.json` says. This is so in Hand too, because nothing is left to carry that out.
- The device is silent on the network. Over Modbus TCP, it closes the connection without an answer. A BMS then marks it as silent. A program that [answers by itself](#answer-on-the-network-yourself) is silent when its own server is gone.
- Everything else in the building carries on.

You can start the program again in the app. The local API has the commands `start-program`, `stop-program`, `wait-for-program` (you start it yourself) and `set-program-timing` for what the tab **Program** can do. It also shows how each program is in `programs`:

| State | Meaning |
|---|---|
| `needs-permission` | You have not allowed it to start |
| `waiting-to-connect` | It has not connected yet |
| `in-step` | It answers in every round |
| `waiting-for-answer` | The building waits for its answer for more than a moment |
| `free-running` | It answers, and the building does not wait |
| `not-answering` | It is late, and its equipment has a dead controller |
| `gone` | It has ended or left. `ended` says why |

The last error, what the program printed and the last 20 messages both ways are there too. A message longer than 1000 bytes is cut there, but not on its way to the program.

## The same run twice

Two runs with the same building, the same program and the same changes give identical data, if your program runs in step and decides only from what the simulator sends. Take the time from `time_ms`, never from the computer. Do not use random numbers without a fixed seed.

## A complete program

This holds a room at 21 °C with the heater from the examples above, or at its setpoint when it has one. It needs Python 3 and no other packages.

```python
import json
import os
import socket

SETPOINT = 21.0

port = int(os.environ.get("BSIM_LINK_PORT", "7021"))
connection = socket.create_connection(("127.0.0.1", port))
connection.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)

for line in connection.makefile("r", encoding="utf-8"):
    message = json.loads(line)
    if message["type"] == "hello":
        answer = {"type": "ready", "version": 1}
    elif message["type"] == "step":
        setpoints = message.get("setpoints", {})
        error = setpoints.get("setpoint", SETPOINT) - message["sensors"]["room-temperature"]
        is_on = setpoints.get("on", True)
        heater = min(max(error * 50.0, 0.0), 100.0) if is_on else 0.0
        answer = {"type": "commands", "actuators": {"heater": heater}}
    elif message["type"] == "error":
        print(message, flush=True)
        continue
    else:
        answer = {"type": "done"}
    connection.sendall((json.dumps(answer) + "\n").encode())
    if message["type"] == "stop":
        break
```

[The examples](../examples/README.md) have the same in Python and in C, with a helper file that you can use in your own equipment. The helper files know only sensors and commands. For setpoints and statuses, add those two fields there.

`TCP_NODELAY` matters: without it, some systems hold short messages back, and the building runs slower.
