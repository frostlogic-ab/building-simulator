# Connect a program

Each device in a building has an address of its own on the network, and answers there as a real one does. Any program that speaks its protocol can connect: a script, a BMS or a test tool.

| Protocol | Who speaks it at first | Where |
|---|---|---|
| [Modbus TCP](#read-and-write-a-register) | Most devices: the air handling unit, the substation, the meters and others | A port for each device, from 5021. Those [behind a gateway](#devices-behind-a-modbus-gateway) share the port of the gateway, and have a unit number each |
| [BACnet/IP](#over-bacnetip) | Room units, as most do in real buildings | One port for all of them, 47808, and a number for each device |
| [OPC UA](#over-opc-ua) | The main switchboard, the floor boards and the refrigeration plant | A port for each device, from 4840 |

The devices listen on this computer only, on `127.0.0.1`, until you [let other computers in](#from-another-computer).

## Choose what a device speaks

Choose a piece of equipment in the app, open **Network** and use the switches. It works at once, also while the building runs, and nobody who is connected to another device notices anything. The choice is saved with the building, as `protocols` in `equipment.json`:

```json
"protocols": ["modbus-tcp", "bacnet-ip", "opc-ua"]
```

- **The values are the same** over all protocols.
- **The addresses stay the same** when you turn a protocol off and on again.
- **The BMS uses one protocol for each device.** Turn that one off, and it loses contact with the device. Under **BMS**, **Devices** says which one it is. You can change it to another one that the device speaks: see [the next section](#add-a-device-to-the-bms).
- **A device with [a server of its own](equipment-link.md#answer-on-the-network-yourself)** has no switches. Its program decides.

## Add a device to the BMS

As in a real building, the BMS does not find a new device by itself. Open **BMS**, **Devices** and choose **Search for devices**. The BMS asks everyone on the BACnet network who they are and what they can do. Choose the devices that you want and add them.

OPC UA has no such search, but a server says what it has. Write its address under **Browse an OPC UA server** and choose **Browse**. The BMS then shows how many points it found. [An example](#read-it-with-the-bms).

A device that the BMS reads over another protocol now is in the list too. Add it, and the BMS uses the new protocol from then on. Its trends, schedule and alarms go on.

Modbus TCP has neither. Choose the equipment in the building instead, and then **Add to the BMS**. That works for every protocol.

## Find the addresses

Start the app, choose a piece of equipment and open **Network** in the panel on the right. It shows the address of the device for each protocol, whether it answers, and each register, object or node with its value now. **Export the address list** saves one device or all of them, as CSV or JSON. The file for one device is for the protocol that the table shows.

You can get the same list without the app, from the root of the repository:

```
cargo run -p bsim-core -- addresses buildings/one-room
```

`--format json` prints it as JSON, and `--protocol modbus-tcp`, `--protocol bacnet-ip` or `--protocol opc-ua` leaves out the other ones. `--out FOLDER` writes both files for each device. Those for BACnet/IP and OPC UA go in the folders `bacnet-ip` and `opc-ua` in it.

`--for-bms FOLDER` writes one JSON file for each device, over the protocol that its type usually speaks. That is what a BMS project has in `devices/`.

In `buildings/one-room`, which you can open in the app with **Open…**, the air handling unit is on port 5021 and the room unit on port 5022. The room unit speaks BACnet/IP too, as device 1002.

A device that you add in the app gets the next free port, and keeps it until the building is started again. The app says which one it is.

## From another computer

**Modbus TCP and BACnet/IP have no password.** Whoever reaches the devices over them can read everything and control it: stop the ventilation, change setpoints and acknowledge alarms. So do this only on a network where you trust everyone. Never do it on a network with the equipment of a real building, because a BMS there could mistake the simulated devices for real ones.

1. In the app, open **Network** for any piece of equipment, or look at the whole building.
2. Turn on **Allow connections from the local network**, read the warning and choose the network.
3. Give the other computer the address after **From other computers**, for example `192.168.1.20:5021`. A file that you export now has these addresses too.
4. For OPC UA, also give it [the name and the password](#who-may-connect).

- **The app says "Open to the network" at the top** for as long as it lasts. Click it to find the switch.
- **It ends when you close the building,** or turn the switch off. Everyone who is connected from outside is then cut off. It is never saved.
- **Windows or macOS may ask** whether to allow this. The other computer gets no answer until you do. [What each one asks, and why](install.md#when-the-system-asks-about-the-network). If nobody asked, look in the settings that are named there.
- **Only the devices are opened.** What the app itself uses stays on this computer, and so does a device with a server of its own.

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

- **The unit number does not matter** for a device with a port of its own. [Behind a gateway](#devices-behind-a-modbus-gateway) it says which device you mean.
- **Your write stays until someone else writes.** The BMS writes a value only when its own decision changes. The activity list in the app shows who changed what.
- **Every write over Modbus and OPC UA has priority 16,** the lowest [priority of BACnet](#priorities). The last write wins there. A stronger one over BACnet wins over yours until it is released, and the register then shows that value and not yours.
- **A device can be silent.** When it has no power, or when its controller is a program that has stopped, it closes the connection without an answer.
- **A program can answer by itself.** Equipment of your own can have [its own server](equipment-link.md#answer-on-the-network-yourself). It is in the address list as every other device, with `own_server` in the JSON, and **Network** says who answers. The rules above are then up to that program.

### Devices behind a Modbus gateway

Small devices, such as room units and refrigerated cabinets, often have no network port. They share a serial line, and a gateway passes requests on to them. `buildings/modbus-gateway` has 40 room units behind one gateway:

```
your program -- 127.0.0.1:5022 -- gateway -- serial line -- units 1, 2, ... 40
```

A gateway is equipment of the type `modbus-gateway`. In `equipment.json` of the building, it has a list of the devices behind it:

```json
"devices": [
  { "unit_number": 1, "device": "room-unit-1" },
  { "unit_number": 2, "device": "room-unit-2" }
]
```

- **Send the unit number of the device,** from 1 to 247, in each request. It is `unit_number` in the address list, and `gateway` there is the id of the gateway. **Network** in the app shows it with the port. For the gateway, it lists all devices behind it.
- **One request at a time.** Each takes 30 ms of the time in the building, and the others wait in turn. Change this with the setting `request-time` of the gateway, from 0 to 1000 ms.
- **Exception 11 means that the gateway gets no answer** from the device: it has no power, or nobody has that unit number. The gateway goes on with the others.
- **Without power, the gateway is silent,** and so is every device behind it.
- **Two devices behind one gateway cannot have the same unit number.** The building is then not loaded, and the message says where the mistake is.
- **At 1×, a BMS that reads many of them slows the building down,** because the clock waits until it has read them all. With 40 devices and two requests for each, that is about 2.4 s in every 5 s, and the app then shows a true speed of about 0.7×. A shorter `request-time`, or a longer `interval_s` in the `project.json` of the BMS, helps. Keep one round under 5 s: the clock does not wait longer than that.

`tests/protocols/modbus_gateway_client.py` in the repository is a complete example, with the library `pymodbus`.

## Over BACnet/IP

```
 your program -- 127.0.0.1:47808 -- router -- network 2 -- devices 1001, 1002, ...
```

**One address is enough.** A router answers at UDP port 47808, and all BACnet devices are on a network of their own behind it. If another program has that port, start with another one: `--bacnet-port` for `bsim-core serve`, or `BSIM_BACNET_PORT` for the app.

**Register your program as a foreign device,** at `127.0.0.1:47808`. On another computer, use the address that the app shows there. BACnet finds devices with broadcasts, and programs on one computer do not hear each other's. The router passes them on to those that have registered. Most BACnet tools can do this, and often call it "foreign device" or "BBMD".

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
| Every write over Modbus or OPC UA | 16 |
| The BMS, over BACnet | 16, or `write_priority` under `bacnet` in its `project.json` |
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

### With YABE

[YABE](https://sourceforge.net/projects/yetanotherbacnetexplorer/) is a free BACnet browser for Windows. These steps follow its own guide. We test with `bacpypes3` below, and not with YABE.

1. Choose **Functions**, **Add device**. Under **BACnet/IP over Udp**, set:

   | Field | On this computer | On another computer |
   |---|---|---|
   | **Port** | `BAC1`, because the router has `BAC0` | `BAC0` |
   | **Local endpoint** | `127.0.0.1` | The address of that computer |

2. Press **Start**.
3. Choose **Functions**, **IP Services**, **Foreign Device Registration**. Enter the address of the router, `127.0.0.1` or the one that the app shows for other computers, and the port 47808. Press **Register**.
4. Right-click the connection under **Devices** and choose **WhoIs**. The devices appear with their numbers, such as 1002.
5. Click a device, and then an object such as `analog-value` 1. Change its **Present Value** to write to it.

### With Python

`tests/protocols/bacnet_client.py` in the repository is a complete example, with the library `bacpypes3`. This shorter one reads the room unit of `buildings/one-room`, and asks for 22.5 °C in the room. Open that building in the app first, install the library with `pip install bacpypes3`, save this as `connect_bacnet.py` and run it.

```py
import asyncio

from bacpypes3.ipv4.app import ForeignApplication
from bacpypes3.local.device import DeviceObject
from bacpypes3.pdu import IPv4Address
from bacpypes3.primitivedata import Real

# On another computer: its own address, and the one that the app shows for others.
MY_ADDRESS = "127.0.0.1:47809"
ROUTER = "127.0.0.1:47808"
ROOM_UNIT = 1002


async def main():
    me = DeviceObject(objectIdentifier=("device", 4194302), objectName="my-program", vendorIdentifier=999)
    app = ForeignApplication(me, IPv4Address(MY_ADDRESS))
    app.register(IPv4Address(ROUTER), 60)
    await asyncio.sleep(1)  # until the router has answered

    [found] = await app.who_is(ROOM_UNIT, ROOM_UNIT)
    room_unit = found.pduSource
    temperature = await app.read_property(room_unit, "analog-input,1", "present-value")
    print(f"Room:     {temperature:.1f} °C")
    await app.write_property(room_unit, "analog-value,1", "present-value", Real(22.5))
    setpoint = await app.read_property(room_unit, "analog-value,1", "present-value")
    print(f"Setpoint: {setpoint:.1f} °C")
    app.close()


asyncio.run(main())
```

## Over OPC UA

```
 your program -- opc.tcp://127.0.0.1:4847/ -- main-board-1
              -- opc.tcp://127.0.0.1:4848/ -- floor-board-2
```

**Each device is a server of its own.** The address list has its port. A device behind a Modbus gateway has a port of its own here too. Every device has a port from 4840 up, in the order of the building, also when it does not speak OPC UA. So no other port changes when one begins to. If another program has these ports, start with others: `--opcua-port` for `bsim-core serve`, or `BSIM_OPCUA_PORT` for the app.

| Column | What it means |
|---|---|
| `node_id` | The variable of the point, for example `ns=2;s=voltage-l1` |
| `data_type` | `Double` for a number, `UInt32` for a choice between states, and `Boolean` for a switch |

- **The device is one object under `Objects`,** with the id of the device as its name. It has one variable for each point, with the id of the point.
- **A variable says what it is.** `EngineeringUnits` has the unit, `EURange` has the range, and `EnumValues` has the names of states. `AccessLevel` says whether it can be written.
- **Subscribe to hear what changes.** A device looks ten times a second in real time. When the building runs fast, a value can change and change back between two looks.
- **All times are simulated ones.** They are in UTC, with the `utc_offset_h` of the building.
- **Your write stays until someone else writes,** as over Modbus. The activity list has your address, and your user name if you gave one.
- **A silent device closes the connection,** and does not answer when you connect again.
- **The first answer can take a tenth of a second,** because a device only starts its server when somebody connects. It ends a minute after the last one has left. [Why](trials/opcua-memory.md).

| Status | When |
|---|---|
| `GoodLocalOverride` | An actuator is set by hand in the app or held by a protection, and does not follow the network |
| `BadWaitingForInitialData` | There is no value yet |
| `BadOutOfRange` | You wrote a value outside the range |
| `BadNotWritable` | You wrote to a point that can only be read |
| `BadTypeMismatch` | You wrote another type than the variable has |

### History

Every variable has one value for each simulated minute of the last day. Read them with `HistoryRead`, as raw values.

- **The value at the start time is in the answer, and the one at the end time is not.** Two hours after each other then have nothing twice. A program that asks for bounding values gets the one at the end time too.
- **Start after the end to get the newest first.**
- **There is a gap while the device is silent.** The history is empty when the building starts, also from a saved moment.
- **The server says that it has no history,** in `ServerCapabilities`, because the library cannot say otherwise. Each variable says that it has.

### Who may connect

| | What a program needs |
|---|---|
| On this computer | Nothing. It can connect without a certificate and without a name |
| On another computer | An encrypted or signed connection, and the name and password of the simulator |

The simulator makes its certificate when it first starts with a device that speaks OPC UA, and the name and password when somebody first connects or you let other computers in. They are in the folder `opcua` with your own settings, never in a building:

| System | Folder |
|---|---|
| Windows | `%APPDATA%\Building Simulator\opcua` |
| macOS | `~/Library/Application Support/Building Simulator/opcua` |

- **`user.json` has the name and the password.** You can change both in that file. It counts from the next time that a device starts its server.
- **`server/certificate.der` is what your program must trust.** Every device has the same one. For other computers there is another, in `server-` with the address of this computer.
- **Your program needs a certificate of its own** for such a connection. Most make one by themselves. The simulator accepts any, because the password says who you are.
- **The security policies** are `Basic256Sha256`, `Aes128_Sha256_RsaOaep` and `Aes256_Sha256_RsaPss`.
- **To get new ones, delete the folder** while no building runs.

### Read it with the BMS

The BMS of the app can read and write any device over OPC UA. This lets it use OPC UA for the air handling unit of `buildings/one-room`, which it reads over Modbus TCP at first:

1. Open the building, choose the air handling unit, open **Network** and turn on **OPC UA**. Its address is `127.0.0.1:4840`.
2. Open **BMS**, **Devices**, write `127.0.0.1:4840` under **Browse an OPC UA server** and choose **Browse**.
3. Choose the air handling unit in the list, and then **Add to the BMS**. **Devices** now says OPC UA, and **Traffic** shows each request, for example `Read ns=2;s=supply-air → 21.3 °C`.

- **The BMS asks once whether a certificate is right.** It does not ask about devices that the app has started, because it knows theirs. For another server it shows the name and the SHA-256 fingerprint. Compare them with what that device shows, and choose **Trust this certificate**. Until then the BMS reads nothing there. A device that gets a new certificate is a stranger again.
- **The BMS signs and encrypts** as soon as the device can do that, with the safest way that both know. It cannot give a name and a password.
- **It subscribes to every point,** and the device says what changes. When the building runs faster than real time, a notice comes too late, so the BMS also reads every point each time.
- **Its own certificate is in `bms/opcua/own`** with your own settings, beside the folder `opcua` above. Another device may ask you to trust `certificate.der` there. The certificates that you have said yes to are in `bms/opcua/trusted`, by their fingerprints. Delete one to stop trusting it.
- **Without the app,** give `bsim-bms run` or `bsim-bms list` the file to trust: `--trust server/certificate.der`.

### Python and OPC UA

`tests/protocols/opcua_client.py` in the repository is a complete example, with the library `asyncua`. This shorter one reads the main switchboard of the office. Start an office from its template in the app first, install the library with `pip install asyncua`, save this as `connect_opcua.py` and run it.

```py
import asyncio
from datetime import timedelta

from asyncua import Client, ua

MAIN_SWITCHBOARD = "opc.tcp://127.0.0.1:4847/"  # from the address list


async def main():
    async with Client(MAIN_SWITCHBOARD) as client:
        voltage = client.get_node(ua.NodeId("voltage-l1", 2))
        now = await voltage.read_data_value()
        print(f"{now.SourceTimestamp}: {now.Value.Value:.1f} V")
        start = now.SourceTimestamp - timedelta(minutes=10)
        for old in await voltage.read_raw_history(start, now.SourceTimestamp):
            print(f"{old.SourceTimestamp}: {old.Value.Value:.1f} V")


asyncio.run(main())
```

## Example in Python for Modbus TCP

This reads both devices of `buildings/one-room`, and asks for 22.5 °C in the room. It needs Python 3 and nothing else. Open that building in the app first, save this as `connect.py` and run `python connect.py`.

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
