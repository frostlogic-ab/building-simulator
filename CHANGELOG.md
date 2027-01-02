# Changes

What is new in each version, for those who use the app. The app shows this list under **Help** > **What's New**, and the page of each release shows its part. [docs/release.md](docs/release.md) says how to make a version.

## 0.1.0

The first version with an installer.

- **Start your own office** from a template, with its weather and season. Your copy is saved in your documents, and the template never changes.
- **Or start a supermarket:** 40 refrigerated cabinets and coolers on one CO₂ plant. Each keeps its food cold by itself, also when the BMS stands still. Turn on **Borehole cooling** before you start it, and the rock under the store cools the refrigerant further, so that the plant uses less electricity. In 3D it has its shelves, checkouts, bakery and storage, and a car park outside.
- **Let customers in through the doors of the store:** each of them brings outdoor air, and an air curtain holds most of it back. On a humid day it becomes frost in the cabinets. Turn the air curtain off, or hold the doors open, and see what it costs.
- **See the building work in 3D:** the air and the heating water flow as they are calculated, and each piece of equipment opens to show what is inside.
- **Watch the people work, meet and eat:** the 3D view shows as many in each room as the simulation reckons with, at every hour of the day.
- **Follow the tap water** from the street, through the meter and the heat exchanger, to every tap. Shut the water supply and see it stop, or look at how much was used in each hour.
- **See how cooling works from the inside:** open the chiller or the refrigeration plant, and follow the refrigerant as it turns from hot gas to liquid and to cold gas. Frost grows on the evaporators of the cold rooms, and melts in each defrost. A diagram beside it draws the running cycle by pressure and enthalpy: point at a side of it, and the same part lights up in 3D.
- **Watch the refrigerant of the supermarket pass its critical point.** The compressor rack shows which of its seven compressors run and how fast, and its pipes lead to every cabinet. Make it 32 °C outdoors: the gas no longer turns to liquid on the roof, and gets a colour of its own in 3D and in the diagram. Switch the rack off, and see all flow stop and the cabinets get warm.
- **Look into the cabinets of the supermarket.** Cold air falls down the front as a curtain, and runs out over the floor where there are no doors. Frost grows on the coil, and melts and drains in a defrost, also in the coolers of the cold rooms. The goods have the colour of their temperature, with a clear mark when they are too warm.
- **See how long the food stays good.** The details of a cabinet show its air and goods as a chart, how much ice is on its coil, and how long it takes until the goods are too warm at the present rate. A list has all cabinets, with those nearest to their limit first. Switch off the cooling, take away the doors or start a defrost, and watch the air warm long before the goods.
- **Keep the rooms cool in summer** with chilled beams, and stop the cooler of the server room to see how fast the servers warm it.
- **Put a refrigerated cabinet in the restaurant:** a plug-in cabinet that needs only a socket, or cabinets, freezers and coolers for a refrigeration plant. A large CO₂ plant and its boreholes are in the library as well. Each keeps its food cold by itself. Leave its doors open or break a sensor, and see what it does.
- **Change it while it runs:** switch equipment off, resize it, or add more from the library and connect it to pipes and ducts. You can undo each change.
- **See the electricity** run as light through every cable, and open and close the breakers. What loses its power goes dark and silent.
- **Run it with its BMS,** which has schedules, setpoints, a heating curve, alarms and trends, and reaches the equipment only over the network.
- **The BMS speaks all three protocols:** Modbus TCP, BACnet/IP and OPC UA. A device can change from one to another, and keeps its trends and alarms.
- **Connect other programs** over the same protocols.
- **Test software of your own** as equipment in the building, with examples in Python and C.
- **Take a guided tour.** The larger units show how they work, part by part, with live numbers. A tour of the whole office shuts off the heat and cuts the power to the cooling, so that you see what depends on what, and then puts everything back. Another one shows what the BMS does.
- **Read what the simulation leaves out** or gets wrong, under **Help** > **Known Limits**.
- **Record a run** and film it again with camera paths and captions.
