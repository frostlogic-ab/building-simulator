# Connect a program

Each device in a building has an address of its own on the network, and answers there as a real one does. Any program that speaks its protocol can connect: a script, a BMS or a test tool. So far the protocol is Modbus TCP.

The devices listen on this computer only, on `127.0.0.1`. Modbus has no password, and anyone who can reach a device can control it.

## Find the addresses

Start the app, choose a piece of equipment and open **Network** in the panel on the right. It shows the address of the device, whether it answers, and each register with its value now. **Export the address list** saves one device or all of them, as CSV or JSON.

You can get the same list without the app, from the root of the repository:

```
cargo run -p bsim-core -- addresses buildings/one-room
```

`--format json` prints it as JSON, and `--out FOLDER` writes both files for each device.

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
- **A device can be silent.** When its controller is a program that has stopped, it closes the connection without an answer.
- **A program can answer by itself.** Equipment of your own can have [its own server](equipment-link.md#answer-on-the-network-yourself). It is in the address list as every other device, with `own_server` in the JSON, and **Network** says who answers. The rules above are then up to that program.

## Example in Python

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
