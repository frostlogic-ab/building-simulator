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
import datetime
import json
import socket
import sys

from bacpypes3.apdu import ErrorRejectAbortNack
from bacpypes3.basetypes import DateTime
from bacpypes3.ipv4.app import ForeignApplication
from bacpypes3.local.device import DeviceObject
from bacpypes3.pdu import IPv4Address
from bacpypes3.primitivedata import Date, Null, ObjectIdentifier, Real, Time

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


async def write(app, address, one, value):
    """What the device said about it, and what it has after that."""
    try:
        refused = await app.write_property(address, one, "present-value", Real(value))
    except ErrorRejectAbortNack as error:
        refused = error
    after = await app.read_property(address, one, "present-value")
    return {"refused": refused and str(refused), "after": plain(after)}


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
            "writes": writes,
        }
        setpoint = ObjectIdentifier("analog-value,1")
        writes["inside"] = await write(app, address, setpoint, 22.3)
        writes["outside"] = await write(app, address, setpoint, 99.0)
        writes["to a sensor"] = await write(app, address, ObjectIdentifier("analog-input,1"), 20.0)
        devices[str(device)] = found
    app.close()
    print(json.dumps(devices, ensure_ascii=True))


asyncio.run(main())
