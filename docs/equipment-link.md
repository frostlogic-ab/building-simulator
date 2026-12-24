# The equipment link

Your own program can be the controller of a piece of equipment. It runs as a program of its own, in any language, and talks to the simulator over a local TCP connection. The building waits for its answers. If you stop at a breakpoint in your debugger, the time of the building stops too.

This is version **1** of the link.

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

- A program that lies in the equipment folder is taken from there. Any other is found as in a terminal. On Windows, `.exe` can be left out.
- The program runs in the equipment folder.
- What it prints ends up on the standard error of the simulator.
- `points` can list the sensors and actuators. It cannot have setpoints or statuses, because the link does not carry them.

Give the folder to the simulator with `--equipment`. This starts the program, so use only equipment that you trust:

```
bsim-core serve my-building --equipment my-heater
```

## Connect

The simulator listens on 127.0.0.1 only, with one port for each piece of equipment. Your program connects to it.

- **Started by the simulator:** the port is in the environment variable `BSIM_LINK_PORT`.
- **Started by you,** for example from a debugger: the port is 7021 for the first piece of equipment, 7022 for the next, and so on in the order of the building. `--link-port` chooses another first port. `bsim-core serve` prints a line for each, such as `heater-1 equipment-link 127.0.0.1:7021`.

The building does not take its first step until every program has connected.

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

Answer with the version that your program speaks:

```json
{"type":"ready","version":1}
```

If the answer is wrong or has another version, the simulator sends an `error` and closes the connection. It then waits for a program that you start yourself to connect again. One that the simulator started is ended, and the building goes on without it.

### Step

It is time for a round of your controller. The building stands still until you answer.

```json
{"type":"step","time_ms":1768176001000,"sensors":{"room-temperature":21.3},"positions":{"heater":12.0}}
```

| Field | Meaning |
|---|---|
| `time_ms` | The simulated date and time in milliseconds since 1970-01-01 00:00, both on the clocks of the building |
| `sensors` | What each sensor measures, with its delay, noise, offset and rounding. True values are never sent |
| `positions` | Where each actuator reports that it is. Only those with a position sensor are here |

Answer with what each actuator should do:

```json
{"type":"commands","actuators":{"heater":45.0}}
```

- The actuators move at their real speed. If one takes 60 seconds from 0 to 100%, you see it on its way in `positions`.
- An actuator that you leave out keeps its last command.
- A person can put an actuator in Hand in the app. It then follows your commands again when it is back in Auto.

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

Nothing in the wrong answer is used, but it counts as your answer. The building goes on, the actuators keep their last commands, and the next `step` comes as always. After a line that is too long, the simulator closes the connection.

## What the building does

| Your program | The building |
|---|---|
| Has not connected yet | Stands still |
| Takes long to answer, or stands at a breakpoint | Stands still, without a time limit |
| Closes the connection or ends | Goes on. The actuators keep their last commands |
| Connects again, if you start it yourself | Waits for it in each round again |

The local API shows this for each program in `programs`, with the states `waiting-to-connect`, `waiting-for-answer`, `in-step` and `gone`. The last error is there too.

## The same run twice

Two runs with the same building, the same program and the same changes give identical data, if your program decides only from what the simulator sends. Take the time from `time_ms`, never from the computer. Do not use random numbers without a fixed seed.

## A complete program

This holds a room at 21 °C with the heater from the examples above. It needs Python 3 and no other packages.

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
        error = SETPOINT - message["sensors"]["room-temperature"]
        heater = min(max(error * 50.0, 0.0), 100.0)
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

`TCP_NODELAY` matters: without it, some systems hold short messages back, and the building runs slower.
