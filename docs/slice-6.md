# Slice 6: cooling and refrigeration

Slice 6 cools the building: a chiller with propane, chilled beams in the rooms, a cooler for the server room, and a cold room and a freezer room for the restaurant. You can look inside the refrigerant circuit while it runs. This page says what can be done now, how accurate it is, what differs from the spec, and what the supermarket needs from these parts. It was written on 2026-12-30.

## Try it

1. Run `cargo build` in the root of the repository, and `npm run dev` in `app/`.
2. On the start page, choose **Office** and summer, and then **Start building**.

### See the cold on its way

Choose **Cooling** above the building. The propane goes round in the chiller, the cold water goes to the beams and the server room, and the brine takes the heat to the dry cooler on the roof.

![The cooling of the office on a July afternoon](images/slice-6/cooling.jpg)

Start in summer for this. If you set a warm day by hand in January, the air stays as damp as it is in winter. Water would then settle on the beams, so the room units shut them and the rooms get warm.

### Look inside the chiller

Under **Look at**, choose **Chiller**. The diagram beside it draws the cycle that runs now, by pressure and by the heat in each kilogram. Point at a side of it, and the same part lights up in 3D. Set the outdoor temperature to 33 °C, and the cycle grows taller, because the compressor has to raise the pressure more.

![The chiller with its cycle, and how far to trust it](images/slice-6/chiller.jpg)

Below the diagram, the app says how far its refrigeration is from real machines. It takes those numbers from [validation/deviations.md](../validation/deviations.md) when it is built.

### Watch frost grow and melt

Choose **Evaporator, freezer room**, and let time run at 600×. Frost grows on the coil and narrows the way of the air. Every eight hours, electricity melts it.

![The evaporator of the freezer room, less than an hour before its defrost](images/slice-6/evaporator.jpg)

Both cold rooms have one refrigeration plant, with a compressor for each temperature.

![The refrigeration plant with its two cycles](images/slice-6/refrigeration-plant.jpg)

### Also in this slice

- **Dampers that follow the CO₂** in the rooms, so that a full meeting room gets more air.
- **A guard against water on the beams:** the room unit shuts the cold water when the air is too damp.
- **Protections of the chiller** against too high and too low pressure, and a shortest time between two starts.

## How accurate it is

**Refrigeration is the least accurate part of the program,** as the spec expected. What carries only water and air is close to its reference. [validation/deviations.md](../validation/deviations.md#what-is-checked-of-the-cooling) has a row for every part, and says which ones nobody has checked.

| Part | Compared with | Largest difference |
|---|---|---|
| Coil of the room cooler, in dry air | The Modelica Buildings Library | 0.12 °C |
| The same in humid air | The same, where water settles on it | 0.63 °C |
| Coil of the dry cooler | The same | 0.31 °C |
| Cold water tank | The same | 0.63 °C at the top after two days without flow, and 0.02 °C while water passes |
| Chilled beam | The same, with the data of TROX DID 632A | 0.37 °C in the water back |
| **Chiller, electricity** | **Published data of six propane machines, at twelve operating points** | **45.8% too much, and 23.7% on average** |
| Chiller, cooling | The same | 8.2% |
| Compressors, cooling | Data sheets of three propane compressors | 14.3% too much in their usual work, and 37.2% at −35 °C |
| Compressors, electricity | Data sheets of two of them | 13.5% |
| Frost, heat of the coil | Measurements of a cooler for cold rooms | 26.0% |
| Frost, thickness | The same | 52.2% too thick |

- **The chiller uses too much electricity** because its plate heat exchangers were assumed too small. With exchangers twice as good, which was tried and is not in the engine, all twelve points are within −16% and +9%.
- **The frost blocks the coil too early.** The engine gives all frost one density, and real frost gets denser with time.
- **Not checked at all:** defrost, the goods, a compressor at part speed, a beam without supply air, and how fast the pressures change after a start.

Both causes are known, and have cards of their own on the board.

## What differs from the spec

| Spec | Now | Why |
|---|---|---|
| Section 6: single parts against the Modelica Buildings Library | The refrigerant circuit is compared with published data of machines instead | The heat pumps of the library do not simulate a closed circuit |
| Section 6: compressors against manufacturer data, for the supermarket | Done for propane now. The CO₂ compressors come with slice 9 | The shared compressor is new in this slice |
| Section 4: chiller in the office | It cools a circuit of brine, with a dry cooler on the roof. The brine counts as water | The propane stays in the plant room. The program has no properties of glycol yet |
| Section 4: 14–15 °C to the beams, 17–18 °C back | 14.5 and 17.5 °C | In the middle of both |
| Section 4: refrigerant of the office | Propane in both circuits, as in assumption 6 | |
| Section 4: moisture that becomes frost | On the evaporators. On a coil with cold water, the engine leaves out the water that settles | It changes the water and the air by up to 0.63 °C at 70% relative humidity. Since the store got its ventilation in slice 10, water settles there too, and the difference is 0.13 °C |

## What the supermarket needs from these parts

Slice 9 uses the same compressors, evaporators, frost and defrost, with CO₂.

| Needed | State |
|---|---|
| **A circuit that also works above the critical point,** with two temperatures and several compressors side by side | There. [The CO₂ trial](trials/co2-trial.md) ran the plant for a year |
| **CO₂ compressors compared with data sheets,** below and above the critical point | Missing. `core/tests/common/refrigeration_deviations.rs` compares any compressor in `validation/refrigeration/compressors.json`, but only with propane so far |
| **Frost that gets denser with time** | Missing. With the frost of today, a cabinet loses its cooling too early between two defrosts |
| **Frost at −33 °C, checked** | Missing. The measurements here are at −9 °C, and colder frost is lighter |
| **Defrost, checked:** its heat, its time, and how much warmer the goods get | Missing. No open measurements were found. It matters for the −15 °C that frozen goods may reach |
| **An efficiency that changes with the speed** | Missing. The first compressor of each temperature runs at up to 70 Hz |
| **Gas that warms up on its way into the compressor** | Missing. Without it, a compressor cools 7 to 14% more than its data sheet says |
| **Evaporators that start from a data sheet** | Missing. Their heat follows from the power that is typed in |
| **Heat exchangers for heat recovery,** sized from real ones | Slice 10. The plates of the chiller show what a guess costs: up to 45.8% more electricity |
| **Goods that warm up at the right pace** | There, not checked |
| **Each compressor starts on its own after a power cut** | There: the shortest rest between two starts is a part of the protection |
| **Electricity of the whole plant within 10% of the measured store** | The trial reached 1.2%, with efficiencies from the paper and not from our own assumptions |
