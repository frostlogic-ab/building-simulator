# /// script
# requires-python = ">=3.13,<3.14"
# dependencies = ["bacpypes3==0.2.2"]
# ///
"""Finds every device behind the BACnet router of a building, reads all of its points and logs and
writes its setpoints, with a library that has nothing to do with the one in the simulator.

It is started by bacnet.mjs, with the port of the router. It writes what it saw to standard output
as JSON, and judges nothing.
"""

import asyncio
import json
import socket
import sys

from bacpypes3.apdu import ErrorRejectAbortNack
from bacpypes3.ipv4.app import ForeignApplication
from bacpypes3.local.device import DeviceObject
from bacpypes3.pdu import IPv4Address
from bacpypes3.primitivedata import Null, ObjectIdentifier, Real

PROPERTIES = ["object-name", "present-value", "status-flags"]
# Only objects with numbers have these.
OF_NUMBERS = ["units", "min-pres-value", "max-pres-value"]

# More than any device has.
LAST_DEVICE = 4194302


def plain(value):
    """As JSON can have it."""
    if isinstance(value, float):
        # 21.3 in 32 bits is not 21.3 in 64.
        return float(f"{value:.7g}")
    return str(value)


async def read_points(app, address, device):
    objects = await app.read_property(address, device, "object-list")
    points = {}
    for one in objects:
        if one == device or str(one).startswith("trend-log"):
            continue
        names = PROPERTIES + (OF_NUMBERS if str(one).startswith("analog") else [])
        answer = await app.read_property_multiple(address, [one, names])
        points[str(one)] = {str(name): plain(value) for _, name, _, value in answer}
    return points


async def read_log(app, address, log):
    """Five records of a log from the first hour of the building, found by their time."""
    after = ("t", None, "2026-01-12", "00:19:30", 5)
    records = await app.read_range(address, log, "log-buffer", None, after)
    if isinstance(records, ErrorRejectAbortNack):
        raise records
    read = []
    for record in records:
        (year, month, day, _), time = record.timestamp.date, record.timestamp.time
        at = f"{year + 1900}-{month:02}-{day:02}T{time[0]:02}:{time[1]:02}:{time[2]:02}"
        read.append([at, plain(record.logDatum.realValue)])
    return {"name": str(await app.read_property(address, log, "object-name")), "records": read}


async def write(app, address, one, value, priority=None):
    """What the device said about it, and what it has after that. None releases the priority."""
    asked = Null(()) if value is None else Real(value)
    try:
        refused = await app.write_property(
            address, one, "present-value", asked, priority=priority
        )
    except ErrorRejectAbortNack as error:
        refused = error
    after = await app.read_property(address, one, "present-value")
    return {"refused": refused and str(refused), "after": plain(after)}


async def notices(app, address, one):
    """The values that the device tells of by itself: the first, and one for each large change.

    bacpypes3 0.2.2 knows its own request only after the answer to it. The first notice can come
    before that. It then refuses a notice that must be confirmed, and the device waits for a while
    before it sends another. So these are not confirmed, and the first can be missing.
    """
    told = []
    await app.write_property(address, one, "cov-increment", Real(1.0))
    async with app.change_of_value(address, one, None, False, 60) as subscription:

        async def listen():
            while True:
                name, value = await subscription.get_value()
                if str(name) == "present-value":
                    told.append(plain(value))

        listening = asyncio.create_task(listen())
        for value in (20.0, 20.5, 22.0):
            await asyncio.sleep(0.5)
            await app.write_property(address, one, "present-value", Real(value))
        await asyncio.sleep(0.5)
        listening.cancel()
    return told


async def main():
    router = IPv4Address(f"127.0.0.1:{sys.argv[1]}")
    # On Windows, bacpypes3 0.2.2 takes everything that comes to a socket of its own for a
    # broadcast. It does not do that with a socket it is given.
    own = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    own.setblocking(False)
    own.bind(("127.0.0.1", 0))
    itself = DeviceObject(objectIdentifier=("device", 4000), objectName="Test client")
    app = ForeignApplication(itself, IPv4Address(own.getsockname()), None, own)
    # Broadcasts on 127.0.0.1 reach no other program, so the router must pass them on.
    app.register(router, 60)
    await asyncio.sleep(0.5)

    devices = {}
    for i_am in await app.who_is(0, LAST_DEVICE, timeout=3):
        address, device = i_am.pduSource, i_am.iAmDeviceIdentifier
        writes = {}
        found = {
            "name": str(await app.read_property(address, device, "object-name")),
            "description": str(await app.read_property(address, device, "description")),
            "points": await read_points(app, address, device),
            "log": await read_log(app, address, ObjectIdentifier("trend-log,1")),
            "writes": writes,
        }
        setpoint = ObjectIdentifier("analog-value,1")
        writes["inside"] = await write(app, address, setpoint, 22.3)
        writes["outside"] = await write(app, address, setpoint, 99.0)
        writes["to a sensor"] = await write(app, address, ObjectIdentifier("analog-input,1"), 20.0)
        writes["stronger"] = await write(app, address, setpoint, 18.0, 8)
        writes["weaker"] = await write(app, address, setpoint, 25.0, 16)
        writes["released"] = await write(app, address, setpoint, None, 8)
        found["notices"] = await notices(app, address, setpoint)
        devices[str(device)] = found
    app.close()
    print(json.dumps(devices, ensure_ascii=True))


asyncio.run(main())
