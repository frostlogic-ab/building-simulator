# OPC UA: the memory of one server for each device

Each simulated device is an OPC UA server of its own, as real devices are. The library `async-opcua` keeps the whole model of the standard in memory for each server, which is thousands of nodes. This page has what that costs, and what was chosen because of it.

## What was chosen

**Every device has its own port, which is always open. The server of the library behind it starts when somebody connects, and ends a minute after the last one has left.**

- **Whoever connects notices nothing** but the start, which takes 12 to 30 ms, and about 90 ms for the first one.
- **A client that loses its connection finds its subscriptions again,** if it comes back within that minute.
- **One server for all devices** would take 12 MB in all, but a client would no longer see one device behind one address, as in a real building.
- **Sharing the model between the servers** would mean to rewrite a part of the library.

## Results

Measured on 2026-12-26 with a release build on Windows 11, with `bsim-core serve` and a copy of `templates/office` in which all 13 devices with points speak Modbus TCP, BACnet/IP and OPC UA. The numbers are the private memory of the process.

| | Memory |
|---|---|
| Without OPC UA | 7 MB |
| With OPC UA on every device, and nobody connected | 7 MB |
| With a client on every device, each subscribed to all points | 160 MB |
| 66 seconds after they have left | 12 MB |

That is 12 MB for each device with a client. A trial with 20 servers of the library alone gave the same: 13 MB for the first, and 244 MB for all.

Measure it again before another version of `async-opcua` is used.
