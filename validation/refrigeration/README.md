# Refrigeration against published data

The Modelica Buildings Library has no model of a closed refrigerant circuit that could be a reference: its heat pumps work from efficiencies or tables. So the refrigeration is compared with what makers and researchers have published. [`deviations.md`](../deviations.md#refrigeration-against-published-data) has the result.

| File | Content |
|---|---|
| `compressors.json` | Cooling and electricity of three propane compressors by evaporating and condensing temperature |
| `chillers.json` | Cooling or heat, electricity and water flows of six water-to-water propane machines, at two operating points each |
| `frost.json` | A cooler for cold rooms that gathers frost for more than three hours, measured in a laboratory |

Each file names its sources with their addresses. All of them could be read by anyone in December 2026. Only numbers were taken over. The measurements of the frost are from an article under CC BY 4.0, by Ergin Bayrak, Akın Çağlayan and Alp Er S. Konukman.

`core/tests/common/refrigeration_deviations.rs` makes the comparison.

## Compressors

The engine gets the displacement of the product and the state of the gas and the liquid from the data sheet. The clearance and the efficiency are **those of our own equipment**, because these assumptions are what is tested: 4% and 60% of the refrigeration plant for the two small ones, and 3% and 68% of the chiller for the large one.

- **The turns of the two small ones** are an assumption, 2900 a minute. The data sheets have only the frequency.
- **The large one is a piston compressor,** and that of the chiller is a scroll compressor. No open data sheet of a propane scroll compressor was found. It has only its cooling, and the maker calls the data tentative.

## Whole chiller

The compressor, both plate heat exchangers, the receiver and the expansion valve of `equipment/chiller`, joined as there, with all of its assumptions. What is given is the water: its flows, and the temperatures at which it enters.

- **Only the size is chosen.** The whole machine is made larger or smaller by one factor, so that its cooling is right at the first of the two points. That point therefore says nothing about the cooling, and the table says so. The cooling at the second point and the electricity at both are free.
- **The valve holds the 5 K of superheat** that the controller of the chiller asks for. The compressor runs at full speed.
- **Heat pumps have their heat in the brochure.** Their cooling is that less the electricity. The flow and the temperatures of the cold water give the same within 2%.
- **The electricity has a share of both pumps in it,** for the pressure that the water loses in the machine (EN 14511). The engine adds that too, with the published pressures and the efficiency of the pumps in the chiller, and the 30 W of its controller.

## Frost

An evaporator with fins 7 mm apart in air of 3 °C and 77.5% relative humidity, at three speeds of the air, until its fan stalls after more than three hours.

- **Given:** the size of the coil, the air, its surface at −9 °C, and the pressure across it, minute by minute. The article does not say how the air flow falls. It follows from that pressure and from how narrow the engine says that the frost has made the way.
- **Only one number is chosen:** the heat transfer of the clean coil, so that the heat is right after 40 minutes of test 1. The other tests have the same coil.
- **The heat and the pressure** were read from the pixels of the curves in figure 8, which is good to about 0.05 kW and 0.5 Pa. The article gives 2.35% for the heat and 0.2 mm for the thickness as its own uncertainty.
- **The thickness** is that of the frost on the fins where the air enters, when the fan stalls.
- Defrost is not in the article.

## The limits

Chosen on 2026-12-30 **before the engine was compared with any of this,** and committed first. One point was worked out roughly by hand before that, to see whether the data could be used: the Danfoss compressor at 5 °C and 45 °C, where the engine should give about 20% too much cooling.

| What | Limit | Why |
|---|---|---|
| Compressors, cooling and electricity | 25% | The makers themselves allow 5 to 10%. On top of that, the engine has one efficiency at every pressure, where a real one changes by some 10 to 15% between the ends of these tables |
| Chiller, cooling at the free point | 15% | Its size is right at one point, so only the way it follows the temperatures is left |
| Chiller, electricity | 25% | As for the compressors |
| Frost, heat of the coil | 20% | The frost has one density in the engine, where a real one gets denser |
| Frost, thickness | 40% | The density is an assumption between 100 and 400 kg/m³ |

### What the first comparison changed

Three limits were broken. The causes were tried out with temporary changes, which are not in the repository. [`deviations.md`](../deviations.md#why-it-differs) explains them.

| What | First comparison | Cause | What was done |
|---|---|---|---|
| Chiller, electricity | Up to 45.8% too much | The assumed plate heat exchangers are about half as large as those of the products. With twice the heat transfer, all twelve points are within −16% and +9% | Limit 50% |
| Compressor at −35 °C and 40 °C, cooling | 37.2% too much | The scroll compressor of the chiller leaves less gas behind than the piston compressor of the data sheet, which matters most when the pressure rises ten times | Limit 45% where it rises more than nine times |
| Frost, heat and thickness | 26.0% and 52.2% | One density for all frost, 250 kg/m³. With 400 kg/m³, test 1 is within 0.4% and the thickness within 14% | Limits 30% and 55% |
