# Speed

How fast `templates/office` runs: three floors, a basement and a fan room on the roof, with its people, all its equipment and its BMS. The target is **60× the real time**, with **60 frames per second on a Mac with an M chip and 30 on an ordinary Windows laptop** at the quality **Live**.

If a building is too heavy for a computer, its top speed goes down. Its accuracy never does.

## Reached

| Computer | 60× for ten minutes | Frames per second at 60× |
|---|---|---|
| Mac with an M chip | Not measured yet | Not measured yet |
| Ordinary Windows laptop | Not measured yet | Not measured yet |
| Desktop: Intel Core i9-14900KS, 64 GB, NVIDIA RTX 5070 Ti, Windows 11 | **Yes.** 60.0×, and 59.9× in the slowest ten seconds | **88**, and 47 in the slowest 1% of the frames |
| The same desktop on its small graphics chip, Intel UHD Graphics 770 | 60.0× for **two** minutes, and 59.9× in the slowest ten seconds | **32**, and 19 in the slowest 1%, at 768 × 432 instead of 1920 × 1080 |

**Why two rows are empty:** this change was made and measured on the desktop, and no Mac or laptop was at hand. Whether the targets are reached there is not known. On 2026-12-31 the owner of the project decided that the change does not have to wait for those numbers, nor for that of a week on a computer of the CI.

The app was open at 1920 × 1080 with the BMS running, from 07:00, on 2026-12-31. The desktop has a much faster processor than a laptop, so its row for the small chip says something about the graphics of a laptop, and nothing about the rest of it.

On the small chip the picture is only this smooth because the app lowers the resolution by itself, to the lowest that it uses. In full resolution it would not reach 30.

### Add a computer

Plug in the power cable, close other programs, and run in the root of the repository:

```
node scripts/speed-in-app.mjs
cargo bench -p bsim-core --bench office
```

Before the first time, run `npm ci` in `app/`. The first command takes about 15 minutes. It opens a window: leave it visible, and do not use the computer. At the end it prints a table. With `--chip low-power` it uses the smaller graphics chip of a computer that has two. Fill in the row of the computer in three tables: the one above, the one under [A step of the core](#a-step-of-the-core) and the one under [Long runs](#long-runs). For the last one, run `node scripts/speed.mjs --week`. The script for the app also prints the frame rate of each view: add those as a column under [The 3D view](#the-3d-view). If a target is not reached, write what was reached and why.

## A step of the core

A step is 0.5 s of simulated time, so 60× leaves 8.3 ms for each. This is the core alone, as fast as it can, in the first three hours after midnight of a workday, from each of the two saved moments. `cargo bench -p bsim-core --bench office` measures it.

| Computer | Winter: mean, and slowest minute | Summer: mean, and slowest minute |
|---|---|---|
| Mac with an M chip | Not measured yet | Not measured yet |
| Ordinary Windows laptop | Not measured yet | Not measured yet |
| The desktop above | 0.358 ms (1395×), and 0.426 ms | 0.317 ms (1579×), and 0.347 ms |

Where that time goes, on the desktop. Each number is the lower one of two runs, with the old and the new program in turns. The parts are from the hour after those three.

| One step | Winter before | Winter now | Summer before | Summer now |
|---|---|---|---|---|
| **Mean** | 0.469 ms | **0.358 ms** | 0.403 ms | **0.317 ms** |
| Speed | 1066× | 1395× | 1240× | 1579× |
| Slowest minute | 0.511 ms | 0.426 ms | 0.439 ms | 0.347 ms |
| Control | 0.070 ms | 0.048 ms | 0.069 ms | 0.048 ms |
| Air flow | 0.063 ms | 0.039 ms | 0.064 ms | 0.039 ms |
| Water flow | 0.094 ms | 0.063 ms | 0.037 ms | 0.029 ms |
| Heat in the air | 0.009 ms | 0.009 ms | 0.009 ms | 0.009 ms |
| Heat in the water | 0.049 ms | 0.043 ms | 0.042 ms | 0.036 ms |
| Refrigerant | 0.070 ms | 0.064 ms | 0.070 ms | 0.064 ms |
| Electricity | 0.037 ms | 0.037 ms | 0.037 ms | 0.038 ms |
| Rooms | 0.029 ms | 0.022 ms | 0.029 ms | 0.022 ms |
| Sensors | 0.045 ms | 0.033 ms | 0.044 ms | 0.032 ms |

Over a whole Monday in January, a step takes 0.355 ms on average and 0.417 ms in the slowest minute. [validation/deviations.md](../validation/deviations.md#speed) has those numbers.

A step takes 24% less time than before in winter, and 21% less in summer. The results are the same, bit for bit: a day of the office and of the supermarket, in winter and in summer, gives the same files as before.

What made it faster:

- What did not change is not calculated again: the losses of a branch, the numbers of a cable, and the logarithms for the refrigerant and the sensors.
- The names of equipment and points are compared by their first letters as two numbers, which mostly settles it, and no longer letter by letter.

**What limits it now:** nothing stands out. The largest part takes less than a fifth of a step. To calculate the parts at the same time on several processor cores would gain little, because handing out work of 0.01 to 0.06 ms costs about as much as doing it.

**The supermarket is heavier.** With the BMS and its protocols, a step of `templates/supermarket` takes 1.9 ms on this desktop, and one of the office 0.9 ms. That is a week of each in batch, with `node tests/templates/run.mjs` and its eight runs at the same time. Both leave room below 8.3 ms. Its 3D view is under [The 3D view](#the-3d-view).

## The 3D view

Frames per second at 1920 × 1080 when the app does not wait for the screen: the mean, and that of the slowest 1% of the frames. The second number says how much it stutters.

| View | NVIDIA before | NVIDIA now | Intel UHD 770 before | Intel UHD 770 now |
|---|---|---|---|---|
| Whole building | 115, and 52 | 112, and 66 | 22, and 8 | 34, and 14 |
| Open office 2 | 109, and 51 | 115, and 71 | 19, and 8 | 29, and 10 |
| Ventilation | 74, and 25 | 137, and 76 | 29, and 6 | 50, and 22 |
| Heating | 67, and 24 | 150, and 77 | 25, and 6 | 41, and 16 |
| Cooling | 67, and 25 | 147, and 79 | 27, and 6 | 42, and 17 |
| Electricity | 66, and 26 | 134, and 72 | 26, and 6 | 41, and 18 |

- **The numbers differ from run to run.** Another run on the NVIDIA card, straight after the ten minutes at 60×, gave 90 to 125 frames per second in the same views, and 54 to 68 in the slowest 1%. So the whole building did not become faster there on average. It only stutters less.
- **On the Intel chip** the app drew 768 × 432 in all views, before and now. Only the last three views of now were sharper, at 904 × 508.

**The supermarket** has a hall of 2,100 m² with thousands of packages. These are with the whole store in view, in a window of 1920 × 1080 on the same desktop, when the app does not wait for the screen. Each was measured once, for six seconds, on 2027-01-02, with a debug build of the core.

| The whole store | Frames per second, and in the slowest 1% | Drawn at |
|---|---|---|
| NVIDIA, time stands still at 12:00 | 59, and 35 | 1920 × 1080 |
| NVIDIA, at 60× from 12:00 | 40, and 27 | 1134 × 638 |
| Intel UHD 770, time stands still at 12:00 | 33, and 30 | 1035 × 582 |

**With the cabinets in 3D,** the cold aisle with its cabinets in the same window, on 2027-01-02. Other programs used 39 to 100% of the processor.

**As a stand-in for a laptop,** the app ran only on the eight efficiency cores of this desktop (an i9-14900KS), which are much slower than its other cores. The last column is the time that the page works in each frame at 60×.

| The cold aisle, on eight efficiency cores | Time stands still at 12:00 | At 60× from 12:00 | The page, per frame |
|---|---|---|---|
| Intel UHD 770, before | 39 | 35 | |
| Intel UHD 770, now, in two runs | 38 and 39, drawn 864 wide | 36 and 38, drawn 778 wide | |
| NVIDIA, before | 48 | 35 | about 22 ms |
| NVIDIA, now, in three runs | 54 to 65 | 43 to 56 | 14 to 18 ms |

- **"Before"** is the same branch before simple furniture, far goods and cars were drawn together (see below). The processor was 72 to 100% busy then, and 51 to 70% in the runs of now, so a part of the gain can come from that. In a quieter moment, an earlier build gave 68 and 59 on the NVIDIA card.
- **Now the small chip is the limit, and not the page.** The NVIDIA card with the same slow cores gives 43 to 59 at 60×.
- **No ordinary laptop has been measured yet.** The stand-in has the chip of a small desktop and no battery or heat to save. Only a laptop can tell. To measure one, run `npx electron-vite build` and then `npx playwright test e2e/cabinet.spec.ts` in `app/`. It prints the frames per second with the names of the card and the processor, and fails below 30. Write the numbers and the computer here.
- **The slowest 1% of the frames** gives 10 per second at 60× on the Intel chip, and 26 to 38 on the NVIDIA card. The shadow of the sun and the light in the rooms are worked out again then.
- **On the NVIDIA card,** the cold aisle gave 97 to 101 at 60× while the computer was quieter, and 58 while other programs used most of the processor. The whole store gave 84, and 33 on the Intel chip, before these changes.
- **The goods and doors of cabinets further than 17 m away** share a few meshes. Without that, the whole store needed 964 draw calls instead of 572.
- **Forty cabinets cost 2 to 3 ms in each frame,** and did cost about 6. From afar their lamps, coils and mist follow the state ten times a second, and their places are not worked out again. All streams follow the core when it has news, and not in every frame.
- **`e2e/cabinet.spec.ts` checks** that the cold aisle stays above 30, while time stands still and at 60×.

From more than 17 to 20 m away, each package is a plain block, and those behind another one are left out.

What made it faster:

- **One system of the building** needs 420 to 480 draw calls in the pass with the light, and needed 1,440 to 1,600. All fixed parts are drawn together, also while some of them are faded.
- **Small details** are left out from far away, and so are pipes and flows that are out of the picture. A pipe can be as long as the building, so that goes for each piece of 6 m by itself.
- **Thin pipes** have fewer corners. Where a pipe is a thin line in the picture, what flows in it has no streaks, only bands that move.
- **Simple furniture** of all kinds is one mesh for each colour, and so are the goods of all shelves when none is near, and the cars outside. Each mesh costs about 0.03 ms in each of the two passes, whatever its size.
- **Small things that move,** such as fans, are left out when they are smaller than 5 pixels. What tells a state stays: lamps, needles, flags and the marks of valves. That costs nothing that can be measured.
- **The resolution** goes down when there are fewer than 36 pictures per second. It used to wait until there were fewer than 30, so a small chip always ended up close to 30. When fewer pixels do not help, they come back: the page is the limit then, or the screen itself shows only 30 pictures per second. Also after a slow moment, a sharper picture is tried again and again, but less often each time that was too much.
- **The light in the rooms** comes from photos of the building, which are taken again as the sun moves. All sides of a photo used to be taken in one frame, about once a second at 60×. That was 1,080 extra draw calls, and the picture halted. Now it is one side in each frame.
- **The depth of the picture** is kept from the first pass, so that the light is not worked out for what is hidden.

**What limits it now:**

- On a fast graphics card, the time that the page needs for each draw call.
- On a small chip, the number of pixels and of corners.
- In the slowest frames, the shadow of the sun, which is drawn again as the sun moves.

## Long runs

A batch run without `--followers` has no BMS and no protocols, and runs as fast as the computer can:

```
cargo run --release -p bsim-core -- run templates/office --batch --days 7 --report week.json
```

| Computer | A week of the office |
|---|---|
| The desktop above | 7.3 minutes, or 1389× |
| Mac with an M chip | Not measured yet |
| Ordinary Windows laptop | Not measured yet |
| A computer of the CI | Not measured yet, because the job **Speed** has not run. It measures this on each pull request, and fails at 20 minutes |

**For the figures of a year,** a run would take about 6.5 hours on the desktop. Split it into parts that run at the same time: a batch run uses one processor core. Each part starts with a building that has not settled yet, so begin it a day early and leave that day out.

## When it gets slower

The job **Speed** in the CI compares each pull request with what was there before, on the same computer. It gives a warning when a step takes 20% longer. The pull request that brings in the bench `office` has nothing to be compared with, so the first comparison is in the one after it. The same on your own computer:

```
node scripts/speed.mjs
```
