"""Talks to Building Simulator over the equipment link, version 1.

docs/equipment-link.md describes the messages. You can use this file for other
equipment without a change. It needs Python 3.9 or newer and no other packages.
"""

import json
import os
import socket
import sys


def clamp(value, low, high):
    return min(max(value, low), high)


def run(step, reset):
    """Answers the simulator until it says stop.

    step(t, s) gets the simulated time in seconds and what the sensors measure, by their
    ids in equipment.json. It returns the command for each actuator, in %.
    reset() is called when the equipment starts anew.
    """
    # The simulator gives its port to a program that it starts. 7021 is the port of the
    # first program that you start yourself, for example from a debugger.
    port = int(os.environ.get("BSIM_LINK_PORT", "7021"))
    try:
        connection = socket.create_connection(("127.0.0.1", port))
    except OSError as error:
        sys.exit(f"No building waits for this program on 127.0.0.1:{port}: {error}")
    # Without this, some systems hold short messages back.
    connection.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)

    # Each message is one line of JSON, and gets one answer. An error gets none.
    for line in connection.makefile("r", encoding="utf-8"):
        message = json.loads(line)
        kind = message["type"]
        if kind == "error":
            print("The simulator did not accept the answer:", message, file=sys.stderr)
            continue
        if kind == "hello":
            answer = {"type": "ready", "version": 1}
        elif kind == "step":
            commands = step(message["time_ms"] / 1000, message["sensors"])
            answer = {"type": "commands", "actuators": commands}
        else:
            if kind == "reset":
                reset()
            answer = {"type": "done"}
        connection.sendall((json.dumps(answer) + "\n").encode())
        if kind == "stop":
            break
