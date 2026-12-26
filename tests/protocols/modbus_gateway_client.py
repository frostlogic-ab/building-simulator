# /// script
# requires-python = ">=3.13,<3.14"
# dependencies = ["pymodbus==3.16.3"]
# ///
"""A Modbus program that has nothing to do with this project: it uses pymodbus.

    uv run --locked --script modbus_gateway_client.py ADDRESSES

ADDRESSES is the JSON file that `bsim-core addresses --format json` writes, with only the devices
behind one gateway. It is all that the program gets. It keeps one connection to the gateway, and:

1. reads every register of each device,
2. writes the setpoint of each device, to another value for each,
3. reads the setpoints again,
4. asks for a unit number that no device has.

It prints one line of JSON with all that it saw.
"""

import json
import sys

from pymodbus.client import ModbusTcpClient


def read(client, unit, point):
    ask = client.read_input_registers if point["table"] == "input" else client.read_holding_registers
    answer = ask(point["address"], count=1, device_id=unit)
    if answer.isError():
        raise ValueError(f"unit {unit}, {point['point']}: {answer}")
    number = client.convert_from_registers(answer.registers, client.DATATYPE.INT16)
    return round(number * point["scale"], 6)


def write(client, unit, point, value):
    raw = client.convert_to_registers(round(value / point["scale"]), client.DATATYPE.INT16)
    answer = client.write_register(point["address"], raw[0], device_id=unit)
    if answer.isError():
        raise ValueError(f"unit {unit}, {point['point']}: {answer}")


def main():
    with open(sys.argv[1], encoding="utf-8") as file:
        devices = json.load(file)
    [(host, port)] = {(device["host"], device["port"]) for device in devices}
    client = ModbusTcpClient(host, port=port, timeout=5, retries=0)
    if not client.connect():
        raise ConnectionError("the gateway does not answer")

    seen = {}
    setpoints = {}
    for device in devices:
        unit = device["unit_number"]
        points = {point["point"]: point for point in device["points"]}
        setpoints[unit] = points["setpoint"]
        seen[unit] = {"before": {name: read(client, unit, point) for name, point in points.items()}}
    for unit, point in setpoints.items():
        seen[unit]["written"] = 15 + unit / 10
        write(client, unit, point, seen[unit]["written"])
    for unit, point in setpoints.items():
        seen[unit]["after"] = read(client, unit, point)

    nobody = client.read_holding_registers(0, count=1, device_id=max(setpoints) + 1)
    print(json.dumps({"units": seen, "nobody": nobody.exception_code}))
    client.close()


main()
