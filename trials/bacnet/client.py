# /// script
# requires-python = ">=3.13,<3.14"
# dependencies = ["bacpypes3==0.2.2"]
# ///
"""The client that has nothing to do with rusty-bacnet: it uses bacpypes3.

It does the same as src/client.rs, and writes down the same facts. src/plan.rs explains the plan
that it reads and the record that it writes.
"""

import asyncio
import json
import socket
import sys
import time

import bacpypes3
from bacpypes3.apdu import AbortPDU, AbortReason, ErrorRejectAbortNack
from bacpypes3.basetypes import ErrorType, PropertyIdentifier
from bacpypes3.ipv4.app import ForeignApplication
from bacpypes3.local.device import DeviceObject
from bacpypes3.pdu import IPv4Address
from bacpypes3.primitivedata import Null, ObjectIdentifier, Real
from bacpypes3.service.cov import ChangeOfValueServices

PRESENT_VALUE = PropertyIdentifier("present-value")
PRIORITY_ARRAY = PropertyIdentifier("priority-array")
MANY = [PRESENT_VALUE] + [
    PropertyIdentifier(name) for name in ("object-name", "units", "status-flags")
]


async def sleep_until_ms(time_ms):
    await asyncio.sleep(max(0, time_ms / 1000 - time.time()))


class Application(ForeignApplication, ChangeOfValueServices):
    def __init__(self, *args):
        ForeignApplication.__init__(self, *args)
        ChangeOfValueServices.__init__(self)


class Client:
    def __init__(self, plan):
        self.plan = plan
        self.first = plan["first_device"]
        self.instances = range(self.first, self.first + plan["devices"])
        self.addresses = {}
        self.tasks = set()
        self.record = {
            "library": f"bacpypes3 {bacpypes3.__version__}",
            "searches": [],
            "answers_ms": [],
            "lost": 0,
            "refused": 0,
            "wrong": 0,
            "priority_passed": {},
            "priority_wrong": 0,
            "notices": {},
            "problems": [],
        }
        device = DeviceObject(
            objectIdentifier=("device", 4000 + plan["client"]),
            objectName=f"Client {plan['client']}",
            apduTimeout=plan["timeout_ms"],
            # Asking again would hide a lost answer.
            numberOfApduRetries=0,
        )
        # On Windows, bacpypes3 0.2.2 takes everything that comes to a socket of its own for a
        # broadcast. It then ignores confirmed notices, as nobody may broadcast those. It does not do
        # that with a socket it is given.
        own = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        own.setblocking(False)
        own.bind(("127.0.0.1", 0))
        self.app = Application(device, IPv4Address(own.getsockname()), None, own)

    async def run(self):
        plan = self.plan
        self.app.register(IPv4Address(f"127.0.0.1:{plan['router_port']}"), 60)
        await sleep_until_ms(plan["start_ms"])
        await self.search()
        await asyncio.gather(
            self.keep_subscribed(),
            self.keep_reading(),
            self.keep_writing(),
            self.keep_searching(),
        )
        # The last answers and notices are still on their way.
        await asyncio.sleep(plan["timeout_ms"] / 1000 + 1)
        return self.record

    def problem(self, text):
        if len(self.record["problems"]) < 20:
            self.record["problems"].append(text)

    def start(self, work):
        """Runs beside the rest. asyncio forgets a task that nothing refers to."""
        task = asyncio.create_task(work)
        self.tasks.add(task)
        task.add_done_callback(self.done)

    def done(self, task):
        self.tasks.discard(task)
        if not task.cancelled() and task.exception():
            self.record["refused"] += 1
            self.problem(f"{task.exception()!r}")

    async def search(self):
        found, last = {}, 0.0
        started = time.perf_counter()
        answers = self.app.who_is(
            self.instances[0], self.instances[-1], timeout=self.plan["search_ms"] / 1000
        )
        waiting = self.app._who_is_futures[-1]
        while not answers.done():
            await asyncio.sleep(0.01)
            if len(waiting.i_ams) > len(found):
                found = dict(waiting.i_ams)
                last = (time.perf_counter() - started) * 1000
            if len(found) == len(self.instances):
                break
        for instance, i_am in found.items():
            self.addresses.setdefault(instance, i_am.pduSource)
        self.record["searches"].append({"found": len(found), "ms": last})
        await answers

    async def keep_searching(self):
        at = self.plan["start_ms"] + self.plan["search_every_ms"]
        while at + self.plan["search_ms"] < self.plan["end_ms"]:
            await sleep_until_ms(at)
            await self.search()
            at += self.plan["search_every_ms"]

    async def ask(self, what, request):
        """Waits for one answer, and counts it. Returns whether it came, and the answer."""
        started = time.perf_counter()
        try:
            answer = await request
        except ErrorRejectAbortNack as error:
            answer = error
        ms = (time.perf_counter() - started) * 1000
        if not isinstance(answer, ErrorRejectAbortNack):
            self.record["answers_ms"].append(ms)
            return True, answer
        # The library says "no response" itself when the time is up.
        lost = isinstance(answer, AbortPDU) and answer.apduAbortRejectReason in (
            AbortReason.noResponse,
            AbortReason.tsmTimeout,
        )
        self.record["lost" if lost else "refused"] += 1
        self.problem(f"{what}: {answer} after {ms:.0f} ms")
        return False, None

    def wrong(self, text):
        self.record["wrong"] += 1
        self.problem(text)

    def point_value(self, device, point):
        return (device - self.first + 1) * 100 + point

    async def keep_reading(self):
        """Asks at a fixed pace, whether or not the answers before have come."""
        plan = self.plan
        at = plan["start_ms"] + plan["search_ms"] + 2000 + plan["client"] * 17
        number = 0
        while at < plan["end_ms"]:
            await sleep_until_ms(at)
            device = self.first + (number + plan["client"] * 13) % plan["devices"]
            turn = number // plan["devices"]
            if device in self.addresses:
                if turn % 10 == 9:
                    # Too long for one packet, so that it must be sent in segments.
                    self.start(self.read_points(device, range(1, plan["points"] + 1), MANY))
                elif turn % 2 == 0:
                    after = turn % 20 // 10 * 10
                    points = range(after + 1, after + 11)
                    self.start(self.read_points(device, points, [PRESENT_VALUE]))
                else:
                    self.start(self.read_one_point(device, 1 + turn % plan["points"]))
            number += 1
            at += plan["read_every_ms"]

    async def read_one_point(self, device, point):
        request = self.app.read_property(
            self.addresses[device], ObjectIdentifier(("analog-input", point)), PRESENT_VALUE
        )
        came, value = await self.ask("Read", request)
        if came and value != self.point_value(device, point):
            self.wrong(f"Point {point} of device {device} was {value}")

    async def read_points(self, device, points, properties):
        objects = [ObjectIdentifier(("analog-input", point)) for point in points]
        request = self.app.read_property_multiple(
            self.addresses[device], [(one, properties) for one in objects]
        )
        came, answer = await self.ask(f"Read {len(objects) * len(properties)} values", request)
        if not came:
            return
        got = [(one, name) for one, name, _, _ in answer or []]
        values = [value for _, name, _, value in answer or [] if name == PRESENT_VALUE]
        right = (
            got == [(one, name) for one in objects for name in properties]
            and values == [self.point_value(device, point) for point in points]
            and not any(isinstance(value, ErrorType) for _, _, _, value in answer)
        )
        if not right:
            self.wrong(f"Wrong values from device {device}: {answer}")

    async def keep_writing(self):
        plan = self.plan
        at = plan["start_ms"] + plan["search_ms"] + 2000
        number = 0
        while at < plan["end_ms"]:
            await sleep_until_ms(at)
            device = self.first + (number + plan["client"] * 7) % plan["devices"]
            if device in self.addresses:
                self.start(self.test_priority(device, number))
            number += 1
            at += plan["write_every_ms"]

    async def test_priority(self, device, number):
        """A lost answer ends the test early. It is counted as lost, not as a wrong priority."""
        address = self.addresses[device]
        setpoint = ObjectIdentifier(("analog-value", self.plan["client"]))
        low, high = 10.0 + number % 7, 20.0 + number % 7

        def write(value, priority):
            return self.app.write_property(
                address, setpoint, PRESENT_VALUE, value, priority=priority
            )

        def read():
            return self.app.read_property(address, setpoint, PRESENT_VALUE)

        def read_lowest():
            return self.app.read_property(address, setpoint, PRIORITY_ARRAY, array_index=16)

        steps = [
            (lambda: write(Real(low), 16), None),
            (lambda: write(Real(high), 8), None),
            (read, high),
            (read_lowest, low),
            (lambda: write(Null(()), 8), None),
            (read, low),
            (lambda: write(Null(()), 16), None),
            (read, 0.0),
        ]
        right = True
        for step, expected in steps:
            came, value = await self.ask("Write" if expected is None else "Read", step())
            if not came:
                return
            # An element of the priority array is a choice between types, and this one is a real.
            value = getattr(value, "real", value) if step is read_lowest else value
            right = right and value == expected
        if right:
            passed = self.record["priority_passed"]
            passed[device] = passed.get(device, 0) + 1
        else:
            self.record["priority_wrong"] += 1
            self.problem(f"Wrong priority on device {device}")

    async def keep_subscribed(self):
        plan = self.plan
        counter = ObjectIdentifier(("analog-input", plan["counter"]))
        subscriptions = {}
        at = plan["start_ms"] + plan["search_ms"]
        while at < plan["end_ms"]:
            await sleep_until_ms(at)
            for device, address in sorted(self.addresses.items()):
                if device not in subscriptions:
                    subscription = self.app.change_of_value(
                        address, counter, device, device % 2 == 0, plan["lifetime_s"]
                    )
                    # Entering the subscription would only register it after the first notice.
                    self.app._cov_contexts[(address, device)] = subscription
                    subscriptions[device] = subscription
                    self.start(self.listen(device, subscription))
                await self.ask("Subscribe", subscriptions[device].refresh_subscription())
            at += plan["renew_every_ms"]

    async def listen(self, device, subscription):
        plan = self.plan
        late_ms = self.record["notices"].setdefault(device, {"late_ms": {}})["late_ms"]
        first_due = plan["start_ms"] + (device - self.first) * plan["count_offset_ms"]
        while True:
            value = await subscription.get()
            now = time.time() * 1000
            if value.propertyIdentifier == PRESENT_VALUE:
                count = int(value.propertyValue.cast_out(Real))
                late_ms.setdefault(count, now - first_due - count * plan["count_every_ms"])


async def main():
    if sys.argv[1:] == ["--check"]:
        return
    plan_file, record_file = sys.argv[1:]
    with open(plan_file, encoding="utf-8") as file:
        plan = json.load(file)
    record = await Client(plan).run()
    with open(record_file, "w", encoding="utf-8") as file:
        json.dump(record, file)


asyncio.run(main())
