# New equipment

You can describe hardware that does not exist yet, run it with your own software, and place it in a building. It takes three steps:

1. [Describe the body](#1-describe-the-body): choose parts, and say how they connect.
2. [Connect your software](#2-connect-your-software), if it has any.
3. [Place it in the building](#3-place-it-in-the-building).

Your own equipment has the same format as the built-in equipment, and is loaded by the same code. Every folder in [`equipment/`](../equipment/) is therefore an example.

## Begin with a folder that works

```
bsim-core new-equipment "Smart heater"
```

This makes the folder `smart-heater` with an `equipment.json`: a small electric heater with a thermostat. It works as it is. Start the app, choose **Add equipment**, and it is there under **Your own software**.

The first line that the command prints is the path of the folder. It is in `equipment` in your own folder: `%APPDATA%\Building Simulator` on Windows, `~/Library/Application Support/Building Simulator` on macOS and `~/.config/Building Simulator` on Linux. Every type there can be used in every building. `--in FOLDER` makes it somewhere else. Use `--equipment` to give such a folder to a building.

**Change the file while the building runs.** It is read again each time that you save it:

- Equipment of that type that is in the building changes at once. What you have not changed keeps its temperatures.
- With a mistake in the file, the app shows which file and which field it is in, and what can be there. The building goes on with the last version that worked. The message goes away when you save the corrected file.
- When the controller, its sensors, its actuators or its points have changed, the controller starts anew.

The name of the folder is the id of the type, so it cannot be that of a built-in type. An editor that knows JSON Schema can help while you write: the schema is [`equipment/schema/equipment.schema.json`](../equipment/schema/equipment.schema.json).

## 1. Describe the body

### Parts

The `body` is a list of parts. Each has an `id`, a `type`, `paths` for what passes through it, and `sizes`.

| Part | Types |
|---|---|
| Fan, damper, filter | `fan`, `damper`, `filter` |
| Duct of cloth in a room | `cloth-duct`, which lets its air out along its whole length |
| Entrance | `entrance-doors`, which open for everyone who passes, and if it has one the `air-curtain` that blows across them |
| Pump | `pump` |
| Coil and other heat exchangers | `heating-coil`, `cooling-coil`, `plate-heat-exchanger`, `heat-recovery-wheel`, `radiator`, `ceiling-panel`, `chilled-beam` |
| Valve | `control-valve`, `shut-off-valve`, `balancing-valve`, `check-valve` |
| Heater | `electric-heater`, and `defrost-heater` on an evaporator |
| Tank | `tank`, `layered-tank` for water that is colder at the bottom, and `expansion-vessel` |
| Source of heat | `heat-source`, `district-heating` |
| Tap water | `water-main`, where it comes in from the street, and `tap`, where it runs out |
| Refrigeration | `compressor`, `expansion-valve`, `receiver` and its `gas-outlet`, `refrigerant-pipe`, `safety-valve`, `air-evaporator`, `air-condenser`, `water-evaporator`, `water-condenser` |
| Ground | `boreholes`, where water or brine gives heat to the rock or takes it |
| Refrigerated cabinet | `display-case`, the inside with its goods and its front, and if it has them `case-lighting` and `night-blind` |
| Physics of your own | `custom`: see [below](#physics-of-your-own) |

The schema says which paths and sizes each type has, and in which units.

A size is a fixed value, such as `{ "value": 2, "unit": "kW" }`, or it comes from the equipment, such as `{ "size": "power" }`. Then people can change it for each piece of equipment in the building. It can also be so many times a size, such as `{ "size": "length", "times": 200, "unit": "l/s" }` for 200 l/s in each metre. Equipment that comes in several lengths then needs only one size.

A value of a controller function can also be a share of a size, such as `{ "size": "air-flow", "percent": 20 }`. It follows when someone changes the size.

### How parts connect

A path goes from one place to another. A place is a connection of the equipment, or any name that you choose. **Parts that share a place are joined there.** This pump sends water through a tank:

```json
"body": [
  {
    "id": "pump",
    "type": "pump",
    "paths": { "water": { "from": "return", "to": "after-pump" } },
    "sizes": {
      "water-flow": { "value": 0.1, "unit": "l/s" },
      "pressure": { "value": 20, "unit": "kPa" },
      "efficiency": { "value": 30, "unit": "%" }
    }
  },
  {
    "id": "tank",
    "type": "tank",
    "paths": { "water": { "from": "after-pump", "to": "supply" } },
    "sizes": {
      "volume": { "value": 200, "unit": "l" },
      "heat-loss": { "value": 2, "unit": "W/K" },
      "water-flow": { "value": 0.1, "unit": "l/s" },
      "water-pressure-drop": { "value": 1, "unit": "kPa" }
    }
  }
]
```

**`boreholes` are outside the building,** whatever room the rest of the equipment stands in. The heat goes into the rock and not into the room. Their sizes say how many there are, how deep and how far apart, and what the rock is like.

Air has one more place: `room` is the room that the equipment stands in. A fan that blows from `room` through a coil and back to `room` needs no ducts, as in `equipment/evaporator`. In a cabinet, the air goes round inside: from the `display-case` through an `air-evaporator` and a `fan` back to it, as in `equipment/chilled-cabinet`.

Here, `return` and `supply` are in `connections`, where the pipes of the building join:

```json
"connections": [
  { "id": "supply", "medium": "water", "direction": "out", "line": "heating-supply" },
  { "id": "return", "medium": "water", "direction": "in", "line": "heating-return" }
]
```

- **After you place it, the app suggests the nearest place for each connection.** `line` says which line of the building it belongs on: `heating-supply`, `heating-return`, `district-supply` or `district-return`. Without it, the app offers every port for the same medium that the water can come from or go to.
- **A connection for `drain`** is for water that runs away by itself, such as melted frost. It goes to the drain in the floor of a room, and changes nothing in the simulation.
- **The equipment does nothing until everything is connected.** Set `"required": false` for what it can do without.

### Electricity

Your equipment runs as if it always had power, unless it says what it needs:

```json
"connections": [{ "id": "power", "medium": "electricity", "direction": "in", "required": false }],
"power": {
  "from": "power",
  "phases": "one",
  "standby_w": 5,
  "power_factor": 0.9,
  "start_time_s": 10
}
```

- **It then stops when its breaker is opened,** in a building with an electricity supply. Its motors run down or go to their `safe_position`, and nothing on the network can reach it. After `start_time_s` with power it starts again with its setpoints.
- **What its parts use is added by itself.** `standby_w` is only for its electronics, and becomes heat where it stands.
- **Your program is not ended.** Without power, nobody does what it answers. When the power is back, it gets a [`reset`](equipment-link.md). If it [answers on the network itself](equipment-link.md#answer-on-the-network-yourself), it goes on doing that.

### Sensors and actuators

`sensors` measure a temperature at a place, a flow through a part, the pressure of water, the air pressure at a place, the power of a part, how warm the surface of a radiator, a ceiling panel or a chilled beam is and what heat it gives the room, the temperature of the goods in a display case and how many of its doors are open, whether the doors of an entrance are open, or the temperature, the CO₂ and the humidity of the air of the room. `accuracy` says how a real one differs from the truth. `actuators` move parts: the speed of a fan or a pump, the opening of a valve, or the power of a heater. `points` lists what the network can see. Your program can also [answer on the network itself](equipment-link.md#answer-on-the-network-yourself).

- **`"broken_when": "SETTING"`** on a sensor lets a person break its wire with a setting that is a switch. It then shows the smallest value of its range, and you can see what your controller does.
- **`"protocol": "bacnet-ip"` or `"protocol": "opc-ua"`** lets the equipment speak BACnet/IP or [OPC UA](connect.md#over-opc-ua). Without it, it speaks Modbus TCP.
- **`"also_speaks": ["opc-ua"]`** lets it speak another protocol besides its `protocol`, which the BMS uses.
- **A `setpoint` or a `status` can be a choice between states:** `"kind": { "number": { "unit": "", "min": 1, "max": 3, "states": ["Off", "Auto", "Boost"] } }`. The value is then 1, 2 or 3.

### The look

`look.size` is the box around the equipment. It can only be placed where this fits. `look.above_floor_m` is how high it hangs, and 0 without it. For equipment that hangs from the ceiling, use `look.below_ceiling_m` in its place: how far its top is below the ceiling. It then fits in a room of any height. `look.width_from` names a size in metres that is its width, for equipment that comes in more than one length. `look.shapes` puts it together from the 3D parts of the app:

```json
"look": {
  "size": { "width_m": 0.6, "depth_m": 0.4, "height_m": 0.8 },
  "shapes": [
    { "shape": "tank", "position": { "x_m": 0, "y_m": 0, "z_m": 0.4 } },
    { "shape": "pump", "part": "pump", "position": { "x_m": 0.2, "y_m": -0.1, "z_m": 0.2 } }
  ]
}
```

- `position` is the middle of the shape, counted from the middle of the underside of the box: `x_m` to the right, `y_m` to the back and `z_m` up.
- A shape is as large as it can be without leaving the box.
- With `part`, it moves as that part does: a fan turns, and a damper opens.
- The shapes are `anemometer`, `axial-fan`, `casing`, `ceiling-panel`, `check-valve`, `chilled-beam`, `coil`, `compressor`, `control-cabinet`, `controller-box`, `damper`, `duct-damper`, `evaporator`, `expansion-valve`, `expansion-vessel`, `fan`, `filter`, `frame`, `gauge`, `heat-meter`, `heating-rods`, `lamp`, `mast`, `oil-separator`, `piston-compressor`, `plate-heat-exchanger`, `pump`, `radiator`, `radiator-valve`, `receiver`, `server-rack`, `sun-sensor`, `tank`, `valve`, `wall-unit`, `water-meter`, `weather-screen` and `wheel`.
- With a `frame`, the app draws the pipes between the parts too. Parts are joined where `body` gives their paths the same place. There, `position` is the middle of the pipe through a part.
- With a `radiator`, the equipment is a radiator on a wall, and the app decides where its parts are.
- With a `ceiling-panel`, it is a plate under the ceiling, and the app decides where its parts are.
- Without any shapes, it is a plain box of that size.

### A tour

`tour` is a short tour that says how the equipment works. The app plays it under **How it works**. You can leave it out: the app then only lists the parts.

```json
"tour": [
  {
    "title": "The rod gets hot",
    "text": "Electricity runs through this rod and heats it. It uses {power} now.",
    "duration_s": 8,
    "parts": ["element"],
    "from": { "right": 0.3, "up": 0.2, "front": 1 },
    "around_m": 0.4
  }
]
```

- `parts` are ids from `body`. The camera shows all of them, with `around_m` of what is around.
- `from` is the side from which the camera looks, as seen by someone in front of the equipment.
- `{power}` in the text stands for the true value of that point now. `{power:0}` has no decimals. Do not write numbers down that can change.

## 2. Connect your software

The heater that you began with has a built-in thermostat. To run it with your own program, put a `program` in the place of `functions`:

```json
"controller": {
  "interval_s": 1,
  "program": { "command": ["python", "controller.py"] }
}
```

Put `controller.py` in the folder. Each `step` tells the program the value of the two setpoints in `points`, and the program can [report a status](equipment-link.md#setpoints-and-statuses), such as an alarm. [The equipment link](equipment-link.md) says what the program and the simulator say to each other, and has a complete program for a heater.

### Physics of your own

When no part does what your hardware does, use a `custom` part. Your program then calculates its heat, its flow and its power, in every round.

| Size | Meaning |
|---|---|
| `power` | The most electricity that it can use, in kW |
| `heat` | The most heat that it can give to each of air, water and room, or take from them, in kW |
| `coldest`, `warmest` | Air and water leave it no colder and no warmer than this, in °C |
| `storage` | The most heat that it can hold, in kWh. 0 for none |
| `stored` | What it holds when it is new, in kWh |
| `air-flow`, `air-pressure` | Only with the path `air`: the most air that the program can ask for in l/s, and the pressure that the part can give for that in Pa |
| `water-flow`, `water-pressure` | Only with the path `water`: the same in l/s and kPa |

In each `step`, the program is told what truly reaches the part, and answers what the part does:

```json
{"type":"step","time_ms":1768176001000,"sensors":{},"positions":{},"parts":{"store":{"room-temperature":20.4,"stored":2.0}}}
```

```json
{"type":"commands","parts":{"store":{"power":1.5,"room-heat":0.8}}}
```

| The program is told | The program answers | When |
|---|---|---|
| | `power` in kW | Always |
| `stored` in kWh | | `storage` is more than 0 |
| `room-temperature` in °C | `room-heat` in kW | `needs_room` is true |
| `air-temperature` in °C, `air-flow` in l/s | `air-heat` in kW, `air-flow` in l/s | It has the path `air` |
| `water-temperature` in °C, `water-flow` in l/s | `water-heat` in kW, `water-flow` in l/s | It has the path `water` |

- Heat below zero is taken instead of given.
- What the program leaves out stays as it was.
- As long as the program has asked for no flow, air and water pass as others move them. After that, the part holds the flow that was asked for, as far as its pressure is enough.
- Air and water that stand still take no heat.
- Without a program that works, the part does nothing.

**The energy must add up.** The electricity that the part uses, and the heat that it takes, must be given as heat again or be stored. The simulator keeps count of what is stored. If the part gives heat that it never had, or takes in more than it can hold, the program gets an `error` and the app shows it. An answer beyond a limit is refused in the same way, and nothing of it is used.

## 3. Place it in the building

In the app, choose **Add equipment**, pick yours, and click a floor. The type must have `placeable` set to true, and a default for each size and setting. Without `needs_room`, it also needs `can_stand_in_room`. With `versions`, the library offers it several times, for example once for each length: each version has an `id`, a `name`, and the `sizes` and `settings` that differ from the defaults. If it needs ducts or pipes, choose what to connect it to under **Connections** and press **Connect**. It does nothing until then.

If it has a program, the app asks before it starts that. When the program or any other file in the folder changes, the app asks again. See [Permission](equipment-link.md#permission).

## An example

A heat battery uses electricity at night, holds it as heat, and warms the room by day. No built-in part does that, so its program calculates it. Make a folder `heat-battery` in your equipment folder, with two files.

`equipment.json`:

```json
{
  "format_version": 1,
  "name": "Heat battery",
  "description": "Stores heat at night, when electricity is cheap, and warms the room with it.",
  "needs_room": true,
  "placeable": true,
  "sizes": [
    { "id": "power", "kind": { "number": { "unit": "kW", "min": 0.5, "max": 5 } } },
    { "id": "storage", "kind": { "number": { "unit": "kWh", "min": 2, "max": 50 } } }
  ],
  "settings": [],
  "defaults": {
    "sizes": {
      "power": { "value": 2, "unit": "kW" },
      "storage": { "value": 12, "unit": "kWh" }
    }
  },
  "connections": [
    { "id": "power", "medium": "electricity", "direction": "in", "required": false },
    { "id": "network", "medium": "network", "direction": "both", "required": false }
  ],
  "body": [
    {
      "id": "store",
      "type": "custom",
      "paths": {},
      "sizes": {
        "power": { "size": "power" },
        "heat": { "value": 3, "unit": "kW" },
        "coldest": { "value": 0, "unit": "°C" },
        "warmest": { "value": 80, "unit": "°C" },
        "storage": { "size": "storage" },
        "stored": { "value": 2, "unit": "kWh" }
      }
    }
  ],
  "sensors": [
    {
      "id": "power",
      "measures": { "power": { "part": "store" } },
      "range": { "unit": "kW", "min": 0, "max": 10 },
      "accuracy": { "delay_s": 0, "noise": 0, "offset": 0, "rounding": 0.01 }
    },
    {
      "id": "room-temperature",
      "measures": "room-temperature",
      "range": { "unit": "°C", "min": 0, "max": 50 },
      "accuracy": { "delay_s": 60, "noise": 0.05, "offset": 0, "rounding": 0.1 }
    }
  ],
  "actuators": [],
  "controller": {
    "interval_s": 1,
    "program": { "command": ["python", "battery.py"] }
  },
  "points": [{ "sensor": { "id": "power" } }, { "sensor": { "id": "room-temperature" } }],
  "look": {
    "size": { "width_m": 0.7, "depth_m": 0.75, "height_m": 1.4 },
    "shapes": [
      { "shape": "tank", "position": { "x_m": 0, "y_m": 0.05, "z_m": 0.7 } },
      { "shape": "controller-box", "position": { "x_m": 0, "y_m": -0.32, "z_m": 0.7 } }
    ]
  }
}
```

`battery.py`, which needs Python 3 and no other packages. On macOS, write `python3` in the command:

```python
import json
import os
import socket

SETPOINT = 21.0
POWER = 2.0
FULL = 12.0

port = int(os.environ.get("BSIM_LINK_PORT", "7021"))
connection = socket.create_connection(("127.0.0.1", port))
connection.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)


def battery(time_ms, room, stored):
    """What the battery does until the next step."""
    hour = time_ms / 3_600_000 % 24
    is_night = hour >= 22 or hour < 6
    power = POWER if is_night and stored < FULL - 0.01 else 0.0
    # The nearly empty battery gives no more than it gets.
    most = 3.0 if stored > 0.01 else power
    heat = min(max((SETPOINT - room) * 2.0, 0.0), most)
    return {"power": power, "room-heat": heat}


for line in connection.makefile("r", encoding="utf-8"):
    message = json.loads(line)
    if message["type"] == "hello":
        answer = {"type": "ready", "version": 1}
    elif message["type"] == "step":
        store = message["parts"]["store"]
        does = battery(message["time_ms"], store["room-temperature"], store["stored"])
        answer = {"type": "commands", "parts": {"store": does}}
    elif message["type"] == "error":
        print(message, flush=True)
        continue
    else:
        answer = {"type": "done"}
    connection.sendall((json.dumps(answer) + "\n").encode())
    if message["type"] == "stop":
        break
```

Try a mistake: let `battery` return twice as much heat as it does. As soon as the battery is empty, the app says that the energy does not add up.
