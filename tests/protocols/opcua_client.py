# /// script
# requires-python = ">=3.13,<3.14"
# dependencies = ["asyncua==3.0.1"]
# ///
"""Browses every OPC UA server of a building, reads all points and part of the history, and writes
and subscribes to one of them, with a library that has nothing to do with the one in the simulator.

It is started by opcua.mjs, with a JSON object that says where the servers are. It writes what it
saw to standard output as JSON, and judges nothing.
"""

import asyncio
import json
import socket
import sys
from datetime import datetime, timedelta, timezone
from pathlib import Path

from asyncua import Client, ua
from asyncua.crypto.cert_gen import setup_self_signed_certificate
from asyncua.crypto.security_policies import SecurityPolicyAes256Sha256RsaPss
from cryptography.x509.oid import ExtendedKeyUsageOID

DEVICES = "urn:building-simulator:device:"


def at(port):
    return Client(f"opc.tcp://127.0.0.1:{port}/", timeout=20)


def address_of(client):
    """Where this client connects from, as the building sees it."""
    host, port = client.uaclient.protocol.transport.get_extra_info("sockname")[:2]
    return f"{host}:{port}"


async def property_of(node, name):
    """None when it does not have this one."""
    for one in await node.get_properties():
        if (await one.read_browse_name()).Name == name:
            return await one.read_value()
    return None


async def read_point(node):
    value = await node.read_data_value()
    limits = await property_of(node, "EURange")
    unit = await property_of(node, "EngineeringUnits")
    access = await node.get_access_level()
    return {
        "node_id": node.nodeid.to_string(),
        "name": (await node.read_browse_name()).Name,
        "value": value.Value.Value,
        "type": value.Value.VariantType.name,
        "status": value.StatusCode.name,
        "min": limits and limits.Low,
        "max": limits and limits.High,
        "unit": unit and unit.DisplayName.Text,
        "writable": ua.AccessLevel.CurrentWrite in access,
        "history": ua.AccessLevel.HistoryRead in access,
    }


async def browse(client):
    """The object of the device, found only by looking, and everything it has."""
    for one in await client.nodes.objects.get_children():
        uri = client_uris[one.nodeid.NamespaceIndex]
        if uri.startswith(DEVICES):
            points = [await read_point(it) for it in await one.get_variables()]
            name = (await one.read_browse_name()).Name
            return {"uri": uri, "name": name, "points": points}, one
    raise LookupError("there is no device")


async def history(device, start):
    """The five minutes from 00:20 of the first point."""
    first = (await device.get_variables())[0]
    records = await first.read_raw_history(start, start + timedelta(minutes=5), return_bounds=False)
    return [[it.SourceTimestamp.isoformat(), it.Value.Value] for it in records]


async def write(node, value, kind=ua.VariantType.Double):
    try:
        await node.write_value(value, kind)
        refused = None
    except ua.UaStatusCodeError as error:
        refused = type(error).__name__
    return {"refused": refused, "after": await node.read_value()}


class Told:
    def __init__(self):
        self.values = []

    def datachange_notification(self, _node, value, _data):
        self.values.append(value)

    async def wait_for(self, value):
        async with asyncio.timeout(20):
            while value not in self.values:
                await asyncio.sleep(0.02)


async def operate(client, device, asked):
    """Writes to a point, and hears of it at the same time."""
    points = {(await it.read_browse_name()).Name: it for it in await device.get_variables()}
    setpoint, sensor = points[asked["setpoint"]], points[asked["sensor"]]
    writes = {
        "inside": await write(setpoint, 22.3),
        "outside": await write(setpoint, 1000.0),
        "as text": await write(setpoint, "warm", ua.VariantType.String),
        "to a sensor": await write(sensor, 20.0),
    }
    told = Told()
    subscription = await client.create_subscription(100, told)
    await subscription.subscribe_data_change(setpoint)
    await told.wait_for(22.3)
    for value in [20.0, 23.0]:
        await setpoint.write_value(value)
        await told.wait_for(value)
    await subscription.delete()
    return {"writes": writes, "told": told.values, "address": address_of(client)}


async def sign_in(asked, password):
    """Writes over an encrypted connection, as the user that the building has made."""
    folder = Path(asked["folder"])
    key, certificate = folder / "key.pem", folder / "certificate.der"
    uri = "urn:example:client"
    use = [ExtendedKeyUsageOID.CLIENT_AUTH]
    await setup_self_signed_certificate(key, certificate, uri, socket.gethostname(), use, {})
    client = at(asked["port"])
    client.application_uri = uri
    user = json.loads(Path(asked["user"]).read_text(encoding="utf-8"))
    client.set_user(user["name"])
    client.set_password(password or user["password"])
    await client.set_security(SecurityPolicyAes256Sha256RsaPss, certificate, key)
    try:
        async with client:
            node = client.get_node(ua.NodeId(asked["setpoint"], 2))
            written = await write(node, 21.5)
            return {"user": user["name"], "address": address_of(client), "written": written}
    except ua.UaStatusCodeError as error:
        return {"refused": type(error).__name__}


client_uris = []


async def main():
    asked = json.loads(sys.argv[1])
    start = datetime.fromisoformat(asked["start"]).astimezone(timezone.utc)
    seen = {}
    for name, port in asked["ports"].items():
        async with at(port) as client:
            client_uris[:] = await client.get_namespace_array()
            seen[name], device = await browse(client)
            seen[name]["history"] = await history(device, start)
            if name == asked["operate"]["device"]:
                seen[name] |= await operate(client, device, asked["operate"])
    login = {
        "right": await sign_in(asked["operate"], None),
        "wrong": await sign_in(asked["operate"], "not the password"),
    }
    print(json.dumps({"devices": seen, "login": login}))


asyncio.run(main())
