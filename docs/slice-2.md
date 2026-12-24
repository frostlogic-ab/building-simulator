# Slice 2: district heating and a floor

Slice 2 makes the simulator a building: several rooms with radiators, and a district heating substation that warms them. This page says what can be done now, how accurate it is, and what differs from the spec. It was written on 2026-12-24, when some parts of the slice were still being built: see [What is not there yet](#what-is-not-there-yet).

## Try it

1. Run `cargo build` in the root of the repository, and `npm run dev` in `app/`.
2. On the start page, choose **Office**.
3. Change the options if you want to, and choose **Start building**. You get a copy of your own, in the folder `Building Simulator` in your documents. The template stays as it is.

The name of the building in the top bar opens the same list. A building that you leave keeps its state, and goes on from there when you choose it under **Recent buildings**. **File** > **Save as Template** adds the building to the list, for more copies of it.

### Turn off the heating for a floor

1. Under **Look at**, choose **Heating supply valve, floor 2**.
2. Turn off **Valve open**. The radiators of floor 2 get no more water. The substation goes on, and keeps the basement and the air handling unit warm.

   ![The valve in the pipe to floor 2, shut](images/slice-2/heating-shut.jpg)

3. Choose **Whole building** and **Room temperatures**, and let time run at 600×. For a larger effect, set the outdoor temperature to −25 °C.

   ![Floor 2 after a night without heating at −25 °C](images/slice-2/rooms-cooling.jpg)

After six and a half hours at −25 °C, each room has gone its own way:

| Room | Change | Why |
|---|---|---|
| Open office 2 | 3.5 °C colder | Outside walls and windows on three sides |
| Meeting room | 2.4 °C colder | Outside walls on two sides |
| Quiet room | 2.2 °C colder | As the meeting room, but it gets heat from the server room beside it |
| Server room | 0.6 °C warmer | It has no radiator, and its servers go on |

`app/e2e/heating-off.spec.ts` does the same in the built app, at every change of the code.

### Let the weather decide over the water

Under **BMS**, the heating curve sets the water of the substation from the temperature that the weather station measures. Shift the curve, move the setpoints of all rooms, or change how much colder the rooms may get at night. In the picture it is −4 °C, and the BMS asks for 47.5 °C.

![The heating curve and the rooms in the BMS](images/slice-2/heating-curve.jpg)

### Also in this slice

- **Real weather** for each hour of 2019 in Stockholm, with sun through the windows. Choose another day, or set the temperature by hand.
- **Rooms that share walls and air,** with people, lighting, CO₂ and moisture.
- **The whole building in 3D,** cut open floor by floor.
- **Radiators can be added** to a building over the local API, with their pipes.

## How accurate it is

Each new part was compared with a model of it in the Modelica Buildings Library, with the same input. `buildings/two-rooms` is a small floor made for this: an office and a corner office with a radiator each. [validation/deviations.md](../validation/deviations.md) has every number, and [validation/README.md](../validation/README.md#the-limits) says how the limits were chosen, before the first comparison.

| Part | What happens | Largest difference | Limit |
|---|---|---|---|
| Radiator | The valve opens, goes to half and closes | 0.05 °C in its water | 0.5 °C |
| Substation | The load doubles | 0.1 °C in the water to the building, 0.5 °C in the water to the network | 0.5 °C |
| Substation | The pump stops for an hour | 4.5 °C in the water that stands still in it | 5 °C |
| **Whole floor** | **The heating is shut for 24 h** | **0.44 °C in the office, 0.48 °C in the corner office** | **0.5 °C** |
| Whole floor | The pump stops for 6 h | 0.44 °C and 0.48 °C | 0.5 °C |
| Whole floor | Two cold days with real weather | 1.9 °C and 1.3 °C | 2 °C |

- **Without heating, the rooms follow the reference.** The difference is largest at the start, where the engine is warmer with the same valves, and gets smaller as the rooms cool.
- **Sunny days are the weak point.** The engine spreads the light from the sky evenly, while a real sky is brighter around the sun. The office therefore gets 8% too little sun at noon, and is up to 1.9 °C too cold in the evening. With a better sky, which was tried and is not in the engine, it is 0.9 °C.
- **Three limits were widened after the first comparison,** all for the pump that stops and the sunny days. The README lists them with their causes.
- **Rooms with sun** are also compared with ASHRAE 140, where some values are outside the range of other programs, for reasons that are explained there.

## How fast it is

The spec asks for 60× with a whole building, or 8.3 ms for each step. On an Intel Core i9-14900KS, a step of the office takes about 0.03 ms on average over a day, and 0.07 ms in the slowest minute, so the core alone could go thousands of times faster than real time. The app, with the BMS and the 3D view, showed a true speed of 520× to 600× there when asked for 600×. The office has one of its three floors so far, and a laptop is slower. [validation/deviations.md](../validation/deviations.md#speed) says how to measure it again.

## What differs from the spec

| Spec | Now | Why |
|---|---|---|
| Section 3: turn off the heating for a floor | With the valve in the pipe to the floor. There is no button for a floor | It works as in a real building. The app finds the valve by its name only |
| Section 6: rooms per VDI 6007 | With more stores in each wall, and heat transfer that grows with the temperature difference | Closer to the reference |
| Section 4: radiators at 55/45 °C | The same, still an assumption | To be checked against a real building |
| Section 4: hot water from the substation | The connections are there, but no hot water | It comes with the water in slice 7 |
| Section 4: server room with its own cooling | Only 480 W from its servers, and no cooling | The cooling comes in slice 6 |

## What is not there yet

These parts of slice 2 have cards of their own:

- The substation, the radiators and their pipes in the 3D view, and in the list under **Look at**.
- Connecting equipment from the library to pipes and ducts in the app.
- Saving buildings and saved moments.
- A test of every template over a week in winter and one in summer.

---

Weather in the pictures and curves: data from SMHI, CC BY 4.0 SE, changed. [assets/CREDITS.md](../assets/CREDITS.md) has the full credit.
