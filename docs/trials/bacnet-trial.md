# BACnet trial: 50 devices and three clients

`rusty-bacnet` is young and has almost one author. This trial answers one question before the product depends on it: can it serve a building of 50 devices to three clients at once, for an hour, on Windows and on Apple Silicon?

**Fail** means the same test is run with `bacnet-stack` in C.

## Results

**All three runs passed.** Each lasted one hour, on 2026-12-24.

| | Windows computer | Windows, GitHub | Apple Silicon, GitHub |
|---|---|---|---|
| System | Windows 11 | Windows Server 2025 | macOS 15.8.3, arm64 |
| **Devices found by each of the three clients** | 50 of 50, in all 12 searches | 50 of 50, in all 12 searches | 50 of 50, in all 12 searches |
| Slowest search | 25 ms | 34 ms | 37 ms |
| Requests answered | 306,479 | 306,479 | 306,479 |
| **Lost, wrong or refused** | 0 | 0 | 0 |
| 99% of the answers within | 6.6 ms | 9.1 ms | 12.9 ms |
| Slowest answer | 27 ms | 26 ms | 46 ms |
| **Priority tests: right / wrong** | 10,785 / 0 | 10,785 / 0 | 10,785 / 0 |
| Change notices that should come | 107,403 | 107,403 | 107,403 |
| **Notices lost** | 0 | 0 | 0 |
| Latest notice | 37 ms | 25 ms | 118 ms |
| Memory, minute 10 to the end | 24.1 to 26.3 MB | 17.2 to 16.2 MB | 16.2 to 16.6 MB |
| **Result** | **PASS** | **PASS** | **PASS** |

Counts are for the three clients together. Times are from the slowest client. The Windows computer has an Intel Core i9-14900KS. The full reports are on the pages of the runs, for as long as GitHub keeps them: [Windows](https://github.com/frostlogic-ab/building-simulator/actions/runs/51561215069), [Apple Silicon](https://github.com/frostlogic-ab/building-simulator/actions/runs/51563810585). GitHub shows both runs as failed, because a second job in each never got a computer. The jobs with the results, `windows-latest` and `macos-15`, passed.

What the trial does not show:

- **A real network.** Everything ran on one computer, as the product does by default. Cables and Wi-Fi lose packets, and this does not.
- **More than an hour,** or many more points than 24 in each device.
- **Alarms and trend logs,** which slice 5 also needs. The library has them, but nobody has tried them here.

One thing outside the limits needs care in slice 5: [one silent device holds up the others](#one-silent-device-holds-up-the-others) in the client of the library.

## Limits

Set on 2026-12-24, before the first run. A run passes only if every limit holds for each of the three clients.

| What | Limit | Why this number |
|---|---|---|
| Devices found | 50 of 50, in every search | A device that is not found does not exist for the client |
| Time to find them all | 3 seconds after one Who-Is | The time a normal client waits |
| Wrong answers | 0 | A value from another device or point is worse than none |
| Refused requests | 0 | Every request in the trial is a valid one |
| Lost answers | At most 1 in 10,000 | Clients ask again after a loss, so one costs 3 seconds, not the value. The clients of the trial do not ask again, so that every loss is counted |
| Slow answers, over 200 ms | At most 1 in 1,000 | A person does not notice 200 ms, and a BMS reads every few seconds |
| Priority | 0 wrong, and tested on all 50 devices | A write at priority 8 wins over 16, and releasing it brings back the lower one |
| Lost change notices | At most 1 in 10,000 | As for lost answers |
| Late change notices, over 1 second | At most 1 in 1,000 | The spec asks that a change is seen within a second |
| Memory of the devices | Grows at most 10 MB from minute 10 to the end | A building runs for days |

The limits have not been changed since. The commit "Set the limits of the BACnet trial before the first run" shows them as they were.

## How to run it

You need Rust, as for the rest of the repository, and [uv](https://docs.astral.sh/uv/getting-started/installation/), which gets Python and `bacpypes3` by itself. From the root of the repository:

```
cargo run --release --locked --manifest-path trials/bacnet/Cargo.toml
```

It takes an hour. At the end it prints every number beside its limit, and then `PASS` or `FAIL`. The exit code is 0 only for a pass. The same report is saved in `trials/bacnet/results/report.md`.

UDP port 47808 must be free, so close other BACnet programs first.

| Add after `--` | To |
|---|---|
| `--minutes 1` | Try it quickly. Memory is not judged in a run this short |
| `--drop-every 500` | Lose one message in 500 on purpose, and see that the trial fails |
| `--silence-one` | Let one device lose its power after 20 seconds, and see what that does to the others |
| `--silence-one --by-broadcast` | The same, with the [way around it](#one-silent-device-holds-up-the-others) |

On GitHub, start **BACnet trial** on the Actions page, or run `gh workflow run bacnet-trial.yml`. It runs on Windows and on Apple Silicon, and the report is on the page of the run.

## Method

```
 client 1: rusty-bacnet  --+
 client 2: bacpypes3     --+-- UDP 47808 -- router -- virtual network -- 50 devices
 client 3: bacpypes3     --+   127.0.0.1    network 1    network 2       1001 to 1050
```

- **The devices and the router** run in one program with `rusty-bacnet`. Each device is a BACnet server of its own, with 20 fixed points, a counter and three setpoints.
- **Each client** is a program of its own. `bacpypes3` is a Python library with another author and no code in common.
- **Broadcasts:** programs on one computer cannot hear each other's broadcasts on 127.0.0.1. The clients register with the router as foreign devices, which is the normal BACnet way across networks. Other BACnet tools on the same computer must do the same.

All three clients do all of this at the same time, for the whole hour:

| What | How often, for each client |
|---|---|
| Search for all devices with one Who-Is | At the start, all three at the same moment, then every 5 minutes |
| Read one point, ten points, or 80 values that need several packets | 20 times a second. Each value is different, so an answer from the wrong device is seen |
| Write at priority 16, write at 8, read, release 8, read, release 16, read | On one device every second, so on each device about 70 times |
| Get a notice when a counter changes | Every counter goes up every 5 seconds. Half of the devices wait for the client to confirm. The subscriptions are renewed every 2 minutes |

- **Lost** means no answer within 3 seconds.
- **The pace is fixed.** A client does not wait for one answer before it asks the next device, so slow answers cannot hide by slowing down the questions.
- **The clients only write down what they see.** One part of the trial (`report.rs`) counts and judges for all three. Its tests check that each limit can fail the run.

## What we learned

### One silent device holds up the others

This is about the **client** part of `rusty-bacnet`, which the BMS would use. It is not one of the limits, because we only found it when we lost messages on purpose.

The client sends one request at a time to everything behind the same router. When a device does not answer, all other requests wait until its time is up. All our devices are behind one router, and a device that loses its power is normal in a building.

Measured with `--silence-one`, for one minute on the Windows computer:

| Client | Answers from the other 49 devices |
|---|---|
| `bacpypes3` | None slower than 200 ms |
| `rusty-bacnet` | 349 of 872 slower than 200 ms, the slowest 24 seconds. It got only 879 requests out, where the others sent 1,583 |
| `rusty-bacnet` with `--by-broadcast` | None slower than 200 ms |

The devices and the router are not the cause: they kept answering `bacpypes3` at full speed.

**The way around it** is to address devices with `Station::routed_via_local_broadcast`, which does not wait in that line. The price is that the router also passes each request on to the other clients. That is no problem on one computer, but it is worth asking the author for a better way.

### For slice 5

- **We must write the virtual network ourselves.** The library has a router, but its in-memory network joins only two stations. Ours is about 250 lines, in `trials/bacnet/src/network.rs`.
- **Call `set_share_port_by_address(true)`.** Otherwise the port is open on every network card, even when the address is 127.0.0.1. The library does ignore what comes from elsewhere, but the spec says that servers listen on this computer only.
- **Let only 127.0.0.1 register** as a foreign device, with `ForeignDevicePolicy::allowed_sources`. By default nobody can register.
- **By default a client can hold 64 subscriptions in one device,** of which 16 without an end time. A client that wants notices from more points gets an error.
- **Any client may write to any writable point.** The library has a policy for this, which allows everything unless we set it.

### The code of the library

Read at version 0.16.0. This was a look at the parts the trial uses, not a full review.

| | |
|---|---|
| **Age** | First release on 2026-03-05. 24 releases since, one to four a month lately, and each may break what used it |
| **Authors** | 7,157 of 7,229 commits are by one person. A second person has 33 |
| **Size** | About 600,000 lines, without the tests in files of their own. That is a lot for one person to maintain |
| **Tests** | About 770,000 lines, run on Linux, Windows and macOS for every change, with fuzz tests for what comes from the network |
| **Unsafe code** | Forbidden in every part except `bacnet-transport`, which keeps it in one module for calls to the operating system |
| **Limits** | Queues, subscriptions and requests all have an upper limit, and the router counts what it drops |
| **Issues** | 156 open and 1,605 closed, nearly all written by the author |
| **Known security problems** | None in the RustSec database on 2026-12-24, for all crates in the trial |
| **Certified** | No. It has not been through the official BACnet test (BTL), and says so itself |

**The main risk is the one author,** and the trial cannot remove it. Our own interface around the library, as in the spec, keeps the way to `bacnet-stack` open. There is also a copy by the second person, published as `ace-bacnet-*` since 2026-12-18. We use the original, `bacnet-*`.

### A bug in the test client

On Windows, `bacpypes3` 0.2.2 takes every message for a broadcast, and therefore ignores change notices that must be confirmed. It does not do that when it is given a socket, so the trial does that. Anyone who tests our building with `bacpypes3` on Windows will meet the same bug.

## macOS and the local network

Since macOS 15, a program needs the user's permission to reach the local network. This is what [Apple's note TN3179](https://developer.apple.com/documentation/technotes/tn3179-understanding-local-network-privacy) means for us:

| When | Is there a question? |
|---|---|
| **The building listens on this computer only,** as it does by default | It should not come. Apple defines a local network by interfaces such as Wi-Fi and Ethernet. The note does not mention 127.0.0.1, so check it once with the finished app |
| **The user opens the building to the local network** | Yes. Sending UDP needs permission, and every BACnet answer is sent over UDP. Accepting TCP connections, as Modbus does, needs none |
| **The trial, or the core started from Terminal** | No. Command line tools from Terminal or over SSH are allowed automatically |

- **The question names our app,** also when the core sends the message, because macOS holds the app responsible for the programs it starts.
- **The app needs a text for the question** (`NSLocalNetworkUsageDescription`). The special permission for multicast is only needed on iOS.
- **If the user says no,** devices are silent for other computers, and nothing else tells why. The app should say so where the user opens the building to the network.
- **This trial cannot show the question,** since everything ran from the command line. It was not tested.

## Licence

`rusty-bacnet` is **MIT**. It fits the rule in section 11 of the spec that no GPL, AGPL or noncommercial code is linked in. So do all the crates it brings: `cargo deny` accepts every one of them with the list in `deny.toml`, on Windows and on macOS:

```
cargo deny --manifest-path trials/bacnet/Cargo.toml --config deny.toml check licenses
```

`bacpypes3` is also MIT. It is only used by the trial and never shipped.

For comparison, the core of `bacnet-stack` is GPL 2 with an exception that allows linking from other programs, and the files for its `UCI` option are GPL without that exception. Using it would need a decision about the rule first.

## Choice

The trial passed on both systems, so `bacnet-stack` was not tried.

**`rusty-bacnet` 0.16.0**, the crates `bacnet-*` at exactly `=0.16.0`.

Pin the version, as each new one may break the last. Run this trial again before moving to another.
