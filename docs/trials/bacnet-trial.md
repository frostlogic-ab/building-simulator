# BACnet trial: 50 devices and three clients

`rusty-bacnet` is young and has almost one author. This trial answers one question before the product depends on it: can it serve a building of 50 devices to three clients at once, for an hour, on Windows and on Apple Silicon?

**Fail** means the same test is run with `bacnet-stack` in C.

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
