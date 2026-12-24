# /// script
# requires-python = ">=3.13,<3.14"
# dependencies = ["pymodbus==3.16.3"]
# ///
"""A Modbus program that has nothing to do with this project: it uses pymodbus.

    uv run --locked --script client.py ADDRESSES

ADDRESSES is the JSON file that `bsim-core addresses --format json` writes, or the app exports. It
is all that the program gets. It keeps one connection to each device that speaks Modbus TCP, and
does what the lines on standard input ask for. Each answer is one line of JSON.

    {"read": "ahu-1"}                                          every register of the device
    {"write": "room-unit-1", "point": "setpoint", "value": 22}  one holding register

The answer to a write has `from`, the address that this program writes from, and `reads`, what the
register holds afterwards.
"""

import json
import sys

from pymodbus.client import ModbusTcpClient

UNIT = 1


def connect(device):
    client = ModbusTcpClient(device["host"], port=device["port"], timeout=5, retries=0)
    if not client.connect():
        raise ConnectionError(f"{device['device']} does not answer")
    return client


def read_register(client, point):
    ask = client.read_input_registers if point["table"] == "input" else client.read_holding_registers
    answer = ask(point["address"], count=1, device_id=UNIT)
    if answer.isError():
        raise ValueError(f"{point['point']}: {answer}")
    number = client.convert_from_registers(answer.registers, client.DATATYPE.INT16)
    return round(number * point["scale"], 6)


def write_register(client, point, value):
    raw = client.convert_to_registers(round(value / point["scale"]), client.DATATYPE.INT16)
    answer = client.write_register(point["address"], raw[0], device_id=UNIT)
    if answer.isError():
        raise ValueError(f"{point['point']}: {answer}")


def do(order, devices, clients):
    name = order.get("read") or order["write"]
    client = clients[name]
    points = {point["point"]: point for point in devices[name]["points"]}
    if "read" in order:
        return {"values": {name: read_register(client, point) for name, point in points.items()}}
    point = points[order["point"]]
    write_register(client, point, order["value"])
    host, port = client.socket.getsockname()[:2]
    return {"from": f"{host}:{port}", "reads": read_register(client, point)}


def main():
    with open(sys.argv[1], encoding="utf-8") as file:
        listed = [device for device in json.load(file) if device["protocol"] == "modbus-tcp"]
    devices = {device["device"]: device for device in listed}
    clients = {name: connect(device) for name, device in devices.items()}
    print(json.dumps({"devices": list(devices)}), flush=True)
    for line in sys.stdin:
        print(json.dumps(do(json.loads(line), devices, clients)), flush=True)


main()
