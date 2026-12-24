"""A small Modbus TCP server, for equipment that answers on the network by itself.

You can use this file for other equipment without a change. It needs Python 3.9 or newer
and no other packages. It listens on this computer only, because Modbus has no password.
"""

import os
import socket
import socketserver
import struct
import threading

READ_HOLDING, READ_INPUT, WRITE_ONE, WRITE_SEVERAL = 3, 4, 6, 16
ILLEGAL_FUNCTION, ILLEGAL_ADDRESS, ILLEGAL_VALUE = 1, 2, 3


class Refused(Exception):
    """The client asks for something that it cannot have."""


class ModbusServer:
    """Offers registers of 16 bits with a sign. Both kinds are counted from 0.

    inputs has the first value of each input register, which clients can only read.
    holding has the first, the smallest and the largest value of each holding register,
    which clients can write too.
    """

    def __init__(self, port, inputs, holding):
        self._lock = threading.Lock()
        self._inputs = list(inputs)
        self._holding = [value for value, _, _ in holding]
        self._limits = [(low, high) for _, low, high in holding]
        self._server = _Server(("127.0.0.1", port), _Connection)
        self._server.answer = self._answer
        threading.Thread(target=self._server.serve_forever, daemon=True).start()

    def set_input(self, address, value):
        with self._lock:
            self._inputs[address] = round(value)

    def holding(self, address):
        """What was written there last."""
        with self._lock:
            return self._holding[address]

    def _answer(self, request):
        """Gives the answer to a request. Both begin with the number of the function."""
        function = request[0]
        try:
            with self._lock:
                return bytes([function]) + self._carry_out(function, request[1:])
        except Refused as refused:
            return bytes([function | 0x80, refused.args[0]])
        except struct.error:
            # It is shorter or longer than it says.
            return bytes([function | 0x80, ILLEGAL_VALUE])

    def _carry_out(self, function, data):
        if function in (READ_HOLDING, READ_INPUT):
            first, count = struct.unpack(">HH", data)
            if not 1 <= count <= 125:
                raise Refused(ILLEGAL_VALUE)
            registers = self._inputs if function == READ_INPUT else self._holding
            _check(first, count, registers)
            return struct.pack(f">B{count}h", 2 * count, *registers[first : first + count])
        if function == WRITE_ONE:
            first, value = struct.unpack(">Hh", data)
            self._write(first, [value])
            return data
        if function == WRITE_SEVERAL:
            first, count, size = struct.unpack(">HHB", data[:5])
            if not 1 <= count <= 123 or size != 2 * count:
                raise Refused(ILLEGAL_VALUE)
            self._write(first, struct.unpack(f">{count}h", data[5:]))
            return data[:4]
        raise Refused(ILLEGAL_FUNCTION)

    def _write(self, first, values):
        """Writes all of the values, or none when one of them cannot be there."""
        _check(first, len(values), self._holding)
        limits = self._limits[first : first + len(values)]
        if any(not low <= value <= high for value, (low, high) in zip(values, limits)):
            raise Refused(ILLEGAL_VALUE)
        self._holding[first : first + len(values)] = values


def _check(first, count, registers):
    if first + count > len(registers):
        raise Refused(ILLEGAL_ADDRESS)


class _Server(socketserver.ThreadingTCPServer):
    # An open connection must not keep the program from ending.
    daemon_threads = True
    # Lets the program start again at once. On Windows it is not needed, and would let
    # another program listen at the same port.
    allow_reuse_address = os.name == "posix"

    def handle_error(self, request, client_address):
        """A client that goes away in the middle of something is no problem."""


class _Connection(socketserver.BaseRequestHandler):
    def handle(self):
        self.request.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        while True:
            # Request number, protocol, how many bytes follow, and unit. The unit is one of them.
            number, protocol, length, unit = struct.unpack(">HHHB", self._receive(7))
            if protocol != 0 or not 2 <= length <= 254:
                return
            answer = self.server.answer(self._receive(length - 1))
            head = struct.pack(">HHHB", number, 0, len(answer) + 1, unit)
            self.request.sendall(head + answer)

    def _receive(self, count):
        data = b""
        while len(data) < count:
            part = self.request.recv(count - len(data))
            if not part:
                raise ConnectionError("the client has left")
            data += part
        return data
