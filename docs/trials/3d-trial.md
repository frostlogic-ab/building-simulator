# 3D trial: a plant room on WebGPU

The look is one of the biggest risks of Building Simulator. This trial answers one question before the app is built: can Three.js on WebGPU draw a plant room that looks good enough, fast enough, on the computers we care about?

**Pass** needs all three:

1. At least 60 frames per second on an M-series Mac, at Live quality.
2. At least 30 frames per second on an ordinary Windows laptop, at Live quality.
3. The owner likes the look.

**Fail** means the same scene is tried in Godot before the app is built.

## Results

Average and slowest 1% come from the benchmark. The slowest 1% is the frame rate during the slowest hundredth of the frames.

| Computer | Graphics card | Renderer | Resolution | Average | Slowest 1% | Needed | Result |
|---|---|---|---|---|---|---|---|
| M-series Mac: *model* | | | 1920 x 1080 | | | 60 | *Reviewer fills in* |
| Ordinary Windows laptop: *model* | | | 1920 x 1080 | | | 30 | *Reviewer fills in* |
| Build computer | NVIDIA GeForce RTX 5070 Ti | WebGPU | 1920 x 1080 | 572 fps | 149 fps | – | For information |
| Build computer | Intel UHD Graphics 770 | WebGPU | 1920 x 1080 | 18.1 fps | 16 fps | – | For information |

The **build computer** is the one this trial was made on, measured on 2026-12-24: a desktop with an Intel Core i9-14900KS, 64 GB of memory, a Gigabyte Z790 AORUS ELITE X WIFI7 board and Windows 11 Enterprise. It has two graphics chips, and both were measured. Quality was Live, with Electron 45.8.2 and Three.js 0.188.0.

How to read these numbers:

- **They do not decide the trial.** The build computer is neither an M-series Mac nor a laptop.
- **The Intel chip misses 30 fps.** It is the small graphics part of a desktop processor. Laptops have other graphics chips, so only a run on the laptop itself can tell whether it reaches 30.
- **The NVIDIA number varies between runs.** The table has the best run. Three others of the same scene gave 357, 384 and 493 fps, with 105 to 127 fps for the slowest 1%. Other programs were using 25 to 60% of the processor during the run that gave 384 fps, so close them before you measure. The Intel number was the same twice, within 0.1 fps.

### The video

| | |
|---|---|
| File | MP4, H.264, 3840 x 2160 |
| Length | 10 seconds at 60 frames per second |
| Frames in the file | 600, which is exactly 10 x 60 |
| Time to make | 30 seconds on the NVIDIA card |

The frames were counted in the finished file by a separate program. All 600 could be decoded, evenly spaced, and no two in a row were the same.

## Decision

*Reviewer: write **Pass** or **Fail**, the date, and one sentence about the look.*

## How to run it

You need Node.js 22.12 or later. In `app/`:

```
npm ci
npm run trial
```

A window opens with the plant room. Drag to look around, and scroll to move closer. The panel shows whether **WebGPU** or **WebGL** is in use. The trial is about WebGPU, so run the benchmark with that. If the panel says WebGL 2 at the start, WebGPU did not work on that computer; write that in the table.

### Benchmark

1. Plug in the power cable and close other programs.
2. Choose **Live** and press **Run benchmark**.
3. Wait about a minute, and leave the window visible.
4. The panel shows the result and the name of the JSON file, in `app/trial/results/`. Copy the values into the table above.

It always draws 1920 x 1080 along the same camera path for 60 seconds, whatever the size of the window, so computers can be compared. The limit of the screen is switched off, so the number can be higher than the screen can show. This has not been tested on a Mac. If the average there stops just under the rate of the screen, such as 59.9 on a 60 Hz screen, the screen is the limit and not the graphics; note that in the table.

A computer with two graphics chips uses the one the system chooses. The panel and the JSON file name the one that really draws, as WebGPU or WebGL reports it. To measure the other one:

```
npm run trial -- -- --force_low_power_gpu
npm run trial -- -- --force_high_performance_gpu
```

### 4K video

Press **Export 4K video**. Every frame is drawn at a fixed time, so a slow computer takes longer but makes the same film. The app counts the frames in the finished file and shows an error if one is missing. The MP4 file is about 100 MB and lands in `app/trial/results/`.

## What is in the scene

| Asked for | How it is done |
|---|---|
| 50 pipes with animated flow | `PIPES` in `app/trial/page/scene/pipes.ts`. A glowing skin moves with the water, coloured by its temperature. Six pipes are cut open and show streaks inside |
| Pumps, valves and tanks | A district heating substation, a hot water plant, heating and cooling circuits, all modelled in code |
| Indirect light | The lit room is photographed in all directions at the start and used as light, with two bounces. Screen-space global illumination (SSGI) adds the light between nearby objects |
| Reflections | Screen-space reflections (SSR), with the photographed room where the screen has no answer |
| Shadows | Three lamps and the light from the window. Nothing that casts a visible shadow moves, so they are drawn once |
| Depth of field | Focus follows what the camera looks at |

**Live** computes indirect light and reflections at half resolution with few samples. **Film** uses full resolution and more samples, and is always used for the video.

## Limits of this trial

- The shadows are drawn once. A building where large things move needs some of them redrawn, which costs more.
- It is one room. The whole office has more rooms and equipment, but not all in view.
- Three.js calls its WebGPU renderer experimental, so the version is pinned exactly.

## Licences

| Part | Licence |
|---|---|
| Three.js 0.188.0 | MIT |
| Mediabunny 1.66.8, writes the MP4 file | MPL-2.0 |
| Video encoder | None is added. The video is made by the encoder in the operating system or graphics driver, or by the one in Chromium |
| Familjen Grotesk, the font of the panel | OFL-1.1 |
| Concrete and brick textures | CC0, see `app/trial/page/textures/CREDITS.md` |
