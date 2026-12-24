"""A heater that holds the room at the setpoint. It is the same controller as smart_heater.c."""

from equipment_link import clamp, run

SETPOINT = 21.0  # °C
KP = 90.0  # % of power for each degree that is missing
KI = 0.025  # % more for each degree and round. There is a round every second


class state:
    i = 0.0


def step(t, s):
    err = SETPOINT - s["room-temperature"]
    state.i = clamp(state.i + err * KI, 0, 100)
    return {"heater": clamp(err * KP + state.i, 0, 100)}


def reset():
    state.i = 0.0


if __name__ == "__main__":
    run(step, reset)
