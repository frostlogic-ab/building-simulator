# Connect a program

Each device in a building has an address of its own on the network, and answers there as a real one does. Any program that speaks its protocol can connect: a script, a BMS or a test tool. Every device speaks Modbus TCP. Room units speak [BACnet/IP](#over-bacnetip) too, as most do in real buildings.

The devices listen on this computer only, on `127.0.0.1`. Neither protocol has a password, and anyone who can reach a device can control it.

## Find the addresses

Start the app, choose a piece of equipment and open **Network** in the panel on the right. It shows the address of the device, whether it answers, and each register with its value now. **Export the address list** saves one device or all of them, as CSV or JSON.

You can get the same list without the app, from the root of the repository:

```
cargo run -p bsim-core -- addresses buildings/one-room
```

`--format json` prints it as JSON, and `--protocol modbus-tcp` or `--protocol bacnet-ip` leaves out the other one. `--out FOLDER` writes both files for each device. Those for BACnet/IP go in the folder `bacnet-ip` in it.

In `buildings/one-room`, the air handling unit is on port 5021 and the room unit on port 5022.

A device that you add in the app gets the next free port, and keeps it until the building is started again. The app says which one it is.

## Read and write a register

| Column | What it means |
|---|---|
| `table` | `input` registers can only be read, with function 04. `holding` registers are read with 03 and written with 06 or 16 |
| `register` | The number that most programs show, from 30001 or 40001 |
| `address` | The number that is sent, from 0 in each table. Some libraries want this one |
| `scale` | The value is the number in the register times this. A register with 213 and a scale of 0.1 means 21.3 |
| `data_type` | `int16`: 16 bits with a sign, so 65403 means −133 |
| `kind` | A `switch` is 0 for off and 1 for on |
| `min`, `max` | A write outside these is refused with exception 3 |

- **The unit number does not matter,** because there is one device behind each port.
- **Your write stays until someone else writes.** The BMS writes a value only when its own decision changes. The activity list in the app shows who changed what.
- **Every write over Modbus has priority 16,** the lowest [priority of BACnet](#priorities). The last write wins there. A stronger one over BACnet wins over yours until it is released, and the register then shows that value and not yours.
- **A device can be silent.** When its controller is a program that has stopped, it closes the connection without an answer.
- **A program can answer by itself.** Equipment of your own can have [its own server](equipment-link.md#answer-on-the-network-yourself). It is in the address list as every other device, with `own_server` in the JSON, and **Network** says who answers. The rules above are then up to that program.

## Over BACnet/IP

```
 your program -- 127.0.0.1:47808 -- router -- network 2 -- devices 1001, 1002, ...
```

**One address is enough.** A router answers at UDP port 47808, and all BACnet devices are on a network of their own behind it. If another program has that port, start with another one: `--bacnet-port` for `bsim-core serve`, or `BSIM_BACNET_PORT` for the app.

**Register your program as a foreign device,** at `127.0.0.1:47808`. BACnet finds devices with broadcasts, and programs on one computer do not hear each other's. The router passes them on to those that have registered. Most BACnet tools can do this, and often call it "foreign device" or "BBMD".

| Column | What it means |
|---|---|
| `device_number` | The number of the device. In `buildings/one-room`, the room unit is 1002 |
| `object_type`, `instance` | The object of the point, for example `analog-input` 1. Its present value is the value, in `unit` |

- **The name of a device is its id,** such as `room-unit-1`, and its description is its name in the app. The name of an object is the id of its point.
- **`analog-value`, `binary-value` and `multi-state-value` can be written.** The other objects can only be read. A value outside `min` and `max` is refused.
- **All values in one answer are from the same moment.**
- **"Overridden" in the status flags** means that an actuator is set by hand in the app or held by a protection, and does not follow the network.
- **A silent device does not answer at all,** also not when you search for it.
- **The clock of a device shows the simulated time.** Read `local-date` and `local-time` to know what time it is in the building.

### Priorities

Each object that can be written keeps a value for each of the 16 priorities of BACnet. The lowest number wins.

| Who writes | Priority |
|---|---|
| A BACnet program that says one | 1 to 16, except 6. The standard keeps that one for shortest running times |
| A BACnet program that says none | 16 |
| Every write over Modbus, also that of the BMS | 16 |
| A person who changes a value in the app | 16 |

- **Those with 16 share it,** so the last one of them wins.
- **Write NULL to release a priority.** The strongest one that is left is then in force. Without any, the default value is: the setting of the building.
- **The protection of the equipment wins over all of them,** also over priority 1. So does an actuator that a person has put in Hand.
- **Nothing is released by itself,** also not when your program ends.

`priority-array`, `relinquish-default` and `current-command-priority` say what is asked for. **Network** in the app shows the same, and who wrote it.

### Notices of changes

A program does not have to read again and again. It can ask a device to tell when a value changes, with `SubscribeCOV` or `SubscribeCOVProperty`.

- **You say for how long,** in seconds of your computer and not of the building. Ask again before that time is over to go on. `0` or no time at all is without an end.
- **How much a value must change** is the `cov-increment` of the object, which you can write. It starts at a hundredth of the range for what is measured, and at 0 for what can be written: every change. With `SubscribeCOVProperty` you can choose a limit of your own.
- **A device looks ten times a second.** When the building runs fast, a value can change and change back between two looks.
- **One program can have 64 requests in each device,** of which 16 without an end.

### Trend logs

Each device keeps a log of each of its points: one record for each simulated minute of the last day. The object is a `trend-log`, with the name of the point and `-log`, for example `room-temperature-log`. Its number is the place of the point in the address list, from 1.

- **The records have simulated time.** They are complete at any speed.
- **Read them with `ReadRange`,** by time, by number or by place. An answer has as many as fit in it, and says when there are more.
- **A log has a gap while the device is silent,** as real hardware without power.
- **Nobody can change a log.** It is empty when the building starts, also from a saved moment.

`tests/protocols/bacnet_client.py` in the repository is a complete example, with the Python library `bacpypes3`.

## Example in Python

This one speaks Modbus TCP.

This reads both devices of `buildings/one-room`, and asks for 22.5 °C in the room. It needs Python 3 and nothing else. Start the app first, save this as `connect.py` and run `python connect.py`.

```python
import socket
import struct

AIR_HANDLING_UNIT = ("127.0.0.1", 5021)
ROOM_UNIT = ("127.0.0.1", 5022)

# The functions of Modbus.
READ_HOLDING, READ_INPUT, WRITE = 3, 4, 6

# From the address lists of the two devices.
SUPPLY_AIR = 2  # input register 30003 of the air handling unit
ROOM_TEMPERATURE = 0  # input register 30001 of the room unit
SETPOINT = 0  # holding register 40001 of the room unit


def receive(connection, count):
    data = b""
    while len(data) < count:
        part = connection.recv(count - len(data))
        if not part:
            raise ConnectionError("the device closed the connection")
        data += part
    return data


def ask(device, function, address, number):
    """Sends one Modbus TCP request, and returns what the device answers."""
    with socket.create_connection(device, timeout=5) as connection:
        # Request number, protocol, length and unit, and then the request itself.
        connection.sendall(struct.pack(">HHHBBHH", 1, 0, 6, 1, function, address, number))
        _, _, length, _ = struct.unpack(">HHHB", receive(connection, 7))
        answer = receive(connection, length - 1)
    if answer[0] != function:
        raise ValueError(f"the device refused it with exception {answer[1]}")
    return answer[1:]


def read(device, function, address, scale=0.1):
    # The first byte says how many follow. ">h" is 16 bits with a sign.
    return struct.unpack(">h", ask(device, function, address, 1)[1:])[0] * scale


def write(device, address, value, scale=0.1):
    # "& 0xFFFF" turns a value below zero into 16 bits.
    ask(device, WRITE, address, round(value / scale) & 0xFFFF)


print(f"Supply air:  {read(AIR_HANDLING_UNIT, READ_INPUT, SUPPLY_AIR):.1f} °C")
print(f"Room:        {read(ROOM_UNIT, READ_INPUT, ROOM_TEMPERATURE):.1f} °C")
print(f"Setpoint:    {read(ROOM_UNIT, READ_HOLDING, SETPOINT):.1f} °C")

write(ROOM_UNIT, SETPOINT, 22.5)
print(f"Setpoint is now {read(ROOM_UNIT, READ_HOLDING, SETPOINT):.1f} °C")
```

It prints something like this, and the app shows the new setpoint under **Room unit**:

```
Supply air:  16.4 °C
Room:        20.9 °C
Setpoint:    21.0 °C
Setpoint is now 22.5 °C
```
