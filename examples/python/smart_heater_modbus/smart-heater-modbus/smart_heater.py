"""A heater that holds the room at the setpoint, and is a Modbus server by itself.

It is the same controller as in ../../smart_heater. Here the setpoint is a register, which
a BMS or any other program can write.
"""

import sys

from equipment_link import clamp, run
from modbus_server import ModbusServer

# The port and the registers are also in equipment.json, for those who want to connect.
PORT = 5101
ROOM_TEMPERATURE, POWER, HEATER = 0, 1, 2  # Input registers, in 0.1 °C, 0.01 kW and 0.1 %
SETPOINT = 0  # Holding register, in 0.1 °C

KP = 90.0  # % of power for each degree that is missing
KI = 0.025  # % more for each degree and round. There is a round every second


class state:
    i = 0.0


def step(t, s):
    err = network.holding(SETPOINT) / 10 - s["room-temperature"]
    state.i = clamp(state.i + err * KI, 0, 100)
    heater = clamp(err * KP + state.i, 0, 100)
    network.set_input(ROOM_TEMPERATURE, s["room-temperature"] * 10)
    network.set_input(POWER, s["power"] * 100)
    network.set_input(HEATER, heater * 10)
    return {"heater": heater}


def reset():
    # The setpoint stays, as in real hardware that stores it.
    state.i = 0.0


if __name__ == "__main__":
    try:
        # 21 °C at first, and from 5 to 30 °C.
        network = ModbusServer(PORT, inputs=[0, 0, 0], holding=[(210, 50, 300)])
    except OSError as error:
        sys.exit(f"Cannot listen on 127.0.0.1:{PORT}: {error}")
    run(step, reset)
