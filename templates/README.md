# Templates

A template is a complete, ready-made building that you copy. The template itself never changes when you change your copy.

| Folder | Building |
|---|---|
| `office/` | A Swedish office in Stockholm of about 1,500 m²: three floors, a basement and a fan room on the roof, with all of its systems. [office/README.md](office/README.md) says how its large units were sized, and how much energy it uses |
| `supermarket/` | A Swedish supermarket in Stockholm of about 3,000 m², with 40 refrigerated cabinets and coolers on one CO₂ plant. [supermarket/README.md](supermarket/README.md) says how it follows a measured store, and how it was sized |

**A template is data only.** The core, the BMS and the app contain nothing that is special to an office or any other template. What a new template needs goes into the shared library in `equipment/`, where every building can use it.

## What a template contains

A template is a building folder like those in `buildings/`, with the same files.

| Part | Content | Files |
|---|---|---|
| **Building** | Rooms with their use, stairs, walls and windows | `building.json`, `rooms.json`, `constructions.json` |
| **Outside** | The walls, the front, the roof and the entrance, and the trees, lamps, city and services around the building | `building.json`: `shell` and `surroundings` |
| **Equipment** | Which units, their size, settings and place | `equipment.json` |
| **Connections** | Ducts, pipes and cables | `connections.json` |
| **BMS setup** | Device list with network addresses, schedule, setpoints, alarms and trends | `bms/` |
| **Daily life** | When rooms are in use, by how many people, with how much lighting and equipment. How often the door of a cold room is opened | `rooms.json`: `in_use`, `settings` and `doors` |
| **Open halls** | Which rooms are parts of one hall, without walls between them | `rooms.json`: `openings` |
| **Goods** | What lies in cold rooms, and how warm it may get | `rooms.json`: `goods` |
| **Film** | The shots of the film view: camera points, captions and events | `film.json` |
| **Tours** | One of the building, and one of its BMS: what the user reads at each stop, what is shown, and what happens there | `tours.json` |
| **Weather** | The place, and the year of real weather | `building.json`: `location` and `weather` |
| **Options** | What people choose for a copy, and which fields that changes. Also the name, version and picture of the template | `template.json`, `picture.jpg` |
| **Starting point** | A saved moment for each season, so that a copy is at normal temperatures from the start | `moments/` |

The setpoint of a room is in `bms/control.json`, and the BMS writes it to the room unit. The room unit starts with the one in `equipment.json`, so give both the same value.

## How to make one

1. **Describe the building.** Copy the folder that is most like it, and change `building.json`, `rooms.json` and `constructions.json`. The JSON Schemas are in `buildings/schema/`.
   The ground is at `z_m` 0. The `use` of a room, such as `office` or `server-room`, chooses its furniture in the 3D view: see `app/src/renderer/building/rooms/index.ts`. The list `stairs` has the stair and lift cores.
   `shell` and `surroundings` say how the building looks from outside, and change nothing that is calculated. Without them it has the outside of its real walls, a flat roof and trees around it.
   **For a shop or another large hall,** `shell` can have a front like a `shop-window`, `beams` under the roof with a part of it taken away, a `goods_door`, and `signs`, which hang from the ceiling or are on a wall outside. There can be 60 signs. `surroundings` can have a `car_park` and a `lorry` at the goods door. Neither is drawn on the side that the app opens to look in. That side is the one from which the most rooms can be seen, and of those the one with the least glass. Rooms side by side with only "Air" between them are drawn as one hall. `supermarket/building.json` has all of these.
2. **Add equipment and connect it,** in `equipment.json` and `connections.json`. The `route` of a duct or a pipe is for the 3D view: the port where it starts, each bend, and the port where it ends. The physics uses its `length`. When its equipment is moved in the app, both are worked out again. Size it for the coldest day, −13.3 °C in Stockholm. Give each number a `source`, and begin it with "Assumption" when it is one.
   **For electricity,** add an `electricity-supply`, the boards and a cable to each piece of equipment. What has no cable then has no power. Give each room with hours of use its `lighting` and `sockets`, which use what the settings of the room say. A template without a supply works too: everything in it has power, and nobody measures it.
   **For a cold room,** give its walls insulated panels, and a `door` to the next room in one of the two. Say in `goods` what lies there and what the limits are. A side can face `{ "space-at": 15 }` when the room behind it has another size: it then always is that warm. Add a `refrigeration-plant`, which can serve several rooms, and an `evaporator` in each of them with two refrigerant pipes. Stagger the defrosts with `defrost-interval`.
   **For refrigerated cabinets,** take them from the library with only a `length`, and connect them to a plant in the same way: `chilled-cabinet`, `deli-counter`, `tall-freezer` and `freezer-island`. A `ceiling-cooler` does the same for a cold room as an `evaporator`, with the controller of the cabinets. A `plug-in-cabinet` needs only electricity. The people in the room open the doors, as often as `door-uses` says. `buildings/cabinets` is an example.
   **For a large hall** whose parts have different temperatures, describe each part as a room, and say in `openings` where they are open to each other. The supply air can then come in at one part and leave from another. Hang a `cloth-duct` in it, which lets its air out along its length.
   **For customers,** put an `entrance` in the room with the doors, and connect it to the heating water. All people in the hall use it. Its switch `on` goes in `on_when_open` of `bms/control.json`.
3. **Check it** until this prints "ok":

   ```
   cargo run -p bsim-core -- check templates/NAME
   ```

4. **Write the device list of the BMS:**

   ```
   cargo run -p bsim-core -- addresses templates/NAME --for-bms templates/NAME/bms/devices
   ```

5. **Set up the BMS** in `bms/`: `project.json`, `control.json`, `alarms.json` and `trends.json`. `bms/src/config.rs` says what they contain. To see that it reaches every device, run these two at the same time. The first one waits for a key of at least 32 letters or digits on standard input:

   ```
   cargo run -p bsim-core -- serve templates/NAME
   cargo run -p bsim-bms -- list templates/NAME/bms
   ```

6. **Test it.** `core/tests/office.rs` and `bms/tests/office.rs` show what to test: every room reaches its setpoint on the coldest day, the heat adds up, each room gets its air, and the device list is right.

7. **Describe the options** in `template.json`, make the saved moments, and add a picture. See below.

8. **Say what is normal** in `normal_temperatures`, and run `node tests/templates/run.mjs`. See [The test of every template](#the-test-of-every-template).

8. **Make its shots** in the app: open the film view, and choose "Edit shots". Saving the building writes `film.json`. Move the camera in the film view and use "Add camera point from this view", rather than writing the numbers yourself. In a building with other options, a shot must still make sense.

9. **Write its tours** in `tours.json`. `buildings/schema/tours.schema.json` has all fields.
   - **Show how the systems depend on each other.** Let something happen at a stop, such as a breaker that opens, and say what follows from it. The building goes back to how it was before each stop.
   - **Write for people without technical training.** Explain a word when it is first used, and leave out what they do not need.
   - **Every number is a live one:** `{substation-1/district-supply:0}`. A number that is written down can be wrong in the next moment, so `app/tests/unit/tour.test.ts` refuses it.
   - **What a text says must be true at any time,** also at night and in summer. A user can start a tour whenever they like.
   - **Without a `camera`,** all of what `inside` names is in the picture, or else the whole building.
   - **While a device has no power, time runs at 5× at most,** because the BMS waits for its answer. Do not ask for more at such a stop.

## Options

`template.json` lists the options in the order in which people are asked. `buildings/schema/template.schema.json` has all of its fields. There are six kinds:

| Kind | What people choose | What its fields get |
|---|---|---|
| `text` | Any text, such as the name | The text |
| `choice` | One of several, such as the season or the insulation | What the choice says for each field |
| `hours` | From when to when | The start or the end |
| `people` | How many people work there | The `area-per-person` of each room, so that all of them together have that many. In `made_for`, also what is made for the people of a room, such as the size of its damper. With `and`, it is made for those of more rooms too |
| `weather` | A year in `assets/weather/` | The year, the day in it, or the place |
| `switch` | On or off. It is off in the template | What its `changes` say, such as another size. `adds` also puts new items at the end of a list in a file, such as equipment with its pipes and cables |

- **Each change names a file and a field,** such as `rooms[open-office-2].in_use.*.start` in `rooms.json`. In brackets is an id, a number from 0, or a star for all. The file can also be one of the BMS, such as `bms/control.json`.
- **The files have the defaults.** An option that is left at its default changes nothing, so change both together. The program refuses a template where they differ.
- **A `switch` can add equipment** that the template does not have, such as the boreholes of the supermarket. Give each item everything that it would have in the file, with the lengths of its pipes. The copy is checked like any other building, and its BMS gets the new devices too. The saved moments do not know the new equipment: it begins as new, and the rest goes on from the moment.
- **`also` is for fields that would no longer be true,** such as the `source` of a number that was chosen.
- **The program knows the kinds, and no option or template by name.** A test in `core/tests/template.rs` fails when the name of a template is in the code.

A building that someone saves as a template asks only for its name. Other options can be added in its `template.json`, in the folder `templates` of the user's own folder.

## Saved moments

A copy starts from the moment that its season names. It is the building after a week, without a BMS. **Make the moments again after every change to the building or its equipment,** and when the format of saved moments changes:

```
cargo run --release -p bsim-core -- make-moments templates/NAME
```

It takes about a quarter of an hour for the office and half an hour for the supermarket, and the first time also the build. `cargo test -p bsim-core --test template` fails when a moment does not fit its template any more. It cannot see that a size has changed, so do not wait for that.

The picture is one of the 3D view, by day and without the panels, in 16:9.

## The test of every template

```
node tests/templates/run.mjs
```

It copies each folder in `templates/` once for each of its saved moments, and runs the copies with their BMS for a week. A new template is tested without any change in the script. On GitHub it runs a day of each for every pull request, and the whole week each night on `main`. Add `--days 1` for a quick look: a room can still get too warm later in the week.

It prints the energy balance with the electricity in it, the coldest and the warmest hour of each room, and the time per step. It fails when:

- the heat does not add up within 0.5%, in the building or in any part of it;
- a building with cables got no electricity from its supply;
- the BMS cannot reach a device, or leaves the run;
- a template has no saved moment, or a room has no limits;
- a room is outside its limits in any hour. It says in which room, when, and how warm it was;
- the protocols of the BMS make a difference. When the BMS uses more than Modbus TCP, each run is done once more with everything over Modbus TCP. The mean temperature of a room in an hour may differ by 0.1 K at most, which is `TOLERANCE_K` in the script.

**The limits** are in `normal_temperatures` in `template.json`: for each saved moment and each room `min_c`, `max_c` and the `reason` for them. They are for the true temperature of the air, on average over each hour. Take them from what the room is made for, and not from what the last run gave. When they must be wider than that, say why and until when.

**In the office, the summer limits are 21 to 26 °C** in the rooms where people work and in the restaurant, which are cooled to 23 °C. The kitchen may get to 34 °C, because its chilled beam must stay shut while people cook. The cold room and the freezer room have the same limits in summer and in winter. The week has the weather of 22 to 28 July 2019, up to 31 °C and damp, and the sun shines through large windows. The ventilation is off at night and at weekends, and the beams then cool alone.

## When you change one

- **Raise `version` in `template.json`.** A copy remembers which version it came from, and is never changed by a newer one.
- **Make the saved moments again.** See above.

- **Add new equipment last** in `equipment.json`. The network ports follow the order there, so the others then keep theirs.
- **Write the device list again** (step 4) after every change to the equipment. A test fails when it is out of date.
- **Ducts share the pressure of the fans.** When you add or resize one, the air to every room changes. `cargo test -p bsim-core --test office -- --nocapture` prints how much each room gets and what it is planned for.
- **To shut off the heating of one floor,** give it valves of its own, as `floor-2-supply-valve` and `floor-2-return-valve` in the office.

## The office

**Film it on a workday at about 16:30.** Every shot begins at the moment at which you open the film view. In the afternoon the ventilation runs, the rooms need heat, and people soon go home, so that the rooms cool in the shot "Heating off". Around noon, people and computers keep the rooms warm without any heat from the city. At night the ventilation stands still.

| Room | Size | Heated to |
|---|---|---|
| Fan room, on the roof | 10 × 8.5 m | 16 °C |
| Open office 3 | 17 × 12 m | 21 °C |
| Boardroom | 7 × 12 m | 21 °C |
| Project studio | 6.1 × 12 m | 21 °C |
| Open office 2 | 14 × 12 m | 21 °C |
| Meeting room | 6 × 12 m | 21 °C |
| Quiet room | 5 × 12 m | 21 °C |
| Server room | 5 × 12 m | Cooled to 22 °C |
| Reception | 9 × 12 m | 21 °C |
| Restaurant | 10 × 12 m | 21 °C |
| Kitchen | 4 × 12 m | 20 °C |
| Cold room | 3.45 × 12 m | Cooled to 3 °C |
| Freezer room | 3.4 × 12 m | Cooled to −20 °C |
| District heating room, in the basement | 9 × 12 m | 15 °C |
| Water room, in the basement | 5 × 12 m | 15 °C |
| Cooling plant, in the basement | 9 × 12 m | 15 °C |
| Electrical room, in the basement | 7 × 12 m | 16 °C |

- **The names and sizes** are from the linked design (`js/sim.js`), and the design values from section 4 of the spec.
- **The BMS** sets the heating water by the outdoor temperature, lowers the rooms by 2 °C at night and warms them up from 04:00. The ventilation runs from 07:00 to 19:00 on workdays.
- **Each room gets the air that it needs.** The offices, the restaurant, the kitchen and the district heating room have a damper for the supply air and one for the extract air, `supply-damper-1` to `-10` and `extract-damper-1` to `-10`. The first measures the room and decides, and the second stands as it does. While a room is in use, it gets at least 7 l/s for each person that it is planned for and 0.35 l/s per m². It gets more above 800 ppm of CO₂, or above 23 °C when the supply air is colder than the room. On all three floors the supply air comes out of the chilled beams. When a room is not in use, its dampers shut. The BMS tells them, with the hours of the building.
- **The rooms are heated to 21 °C and cooled to 23 °C,** as section 4 of the spec says. In between, people and computers warm them. The room unit has a setpoint for each, and never heats and cools at the same time. On a cloudy winter day they get to 22 or 23 °C in the afternoon.
- **The largest flow of a damper** is its size `air-flow`. How many people it is made for is its size `people`, which the option "Number of people" changes too. A damper never gives more than its `air-flow`.
- **The unit holds the pressure in its ducts** with its fans. The BMS lowers its setpoint from 50 Pa while no damper is wide open: `duct_pressure` in `bms/control.json`. On a winter day it settles at about 48 Pa.
- **The electricity** comes into the electrical room. The groups of the main switchboard follow the design: 1 heating and hot water, 2 ventilation, 3 the chiller with the cold water pump, 4 the refrigeration plant and both evaporators, 5 floor board 1, 6 floor board 2, 7 floor board 3, and 8 the server room with its cooler. Group 9 has the weather station, and the room units and the dampers in the basement, and group 10 the dry cooler. Each floor board has the lighting and the sockets of each room in groups 1 to 6, the room units in group 7 and the dampers in group 8.
- **The tap water** comes from the street into the water room. The hot water station there warms it to 58 °C with district heating, and sends it round past the taps and back. It must be at least 50 °C at the taps and all the way round: BFS 2024:8, chapter 8, section 6. The BMS raises an alarm when it comes back colder than that for 10 minutes.
- **The taps** are in five groups: at the open office and the quiet room on floor 2, at the open office on floor 3, in the kitchen, and at the toilets of the reception. The people of a room share the use of its taps, so there is none at night. To shut off the water of a floor, use `floor-1-cold-water-valve` and `floor-1-hot-water-valve`, or those of floor 2 or 3. The hot water goes round floors 2 and 3, and turns back at `quiet-room-hot-water-valve` and `floor-3-hot-water-valve`.
- **The restaurant** is open from 11:00 to 14:00 on workdays, and the kitchen works from 07:00 to 15:00. The guests come from the other rooms, so the option "Number of people" does not count them, and they are in two places at lunch.
- **The cold room and the freezer room** share a plant in the basement, as in the design: two compressors, one receiver, and propane. Each has an evaporator with its own controller, which also defrosts it: every 12 hours in the cold room and every 8 in the freezer room. The kitchen opens the door of the cold room six times an hour, and the freezer room is entered from there. The goods may be +8 °C at most in the cold room. In the freezer room they may be −18 °C, and −15 °C for a short time in a defrost. `core/tests/cold_rooms.rs` checks this for a week.
- **The condenser of the plant is cooled with outdoor air,** through two ducts. In the design it shares the dry cooler of the chiller.
- **The light in the cold rooms** is left out, because it is only on while someone is there.
- **The cold water** has 14.5 °C, which the BMS writes to the chiller from `cold_water` in `bms/control.json`. The propane chiller and its tank of 750 l stand in the cooling plant, and the dry cooler on the roof beside the fan room. Group 10 of the main switchboard feeds it, so that it can lose its power alone.
- **`cold-water-pump-1` sends the cold water round** from the ports `cold-water-supply` and `cold-water-return` of `buffer-tank-1`, and measures the cooling of the whole building. To shut off the cooling of one floor, use `floor-1-cooling-supply-valve`, or that of floor 2 or 3, each with its return valve.
- **The chilled beams** are fifteen rows of 10 m: three each in the two open offices, two each in the restaurant and the reception, and one each in the meeting room, the quiet room, the kitchen, the boardroom and the project studio. They are longer than in the design, so that the rooms also stay cool in the heat of July 2019. The design has none in the reception. Their valves follow the room unit.
- **No water may settle on the beams.** The room unit measures the humidity and works out the dew point. It shuts the beams of its room when the water, or the beam itself, comes too near to that. Before that, the BMS makes the cold water warmer, up to 18 °C, so that it stays 1 °C above the highest dew point of the rooms where people work and of the restaurant: `dew_points` in `cold_water` in `bms/control.json`. It also tells the room units how cold the water is, with `tell`. Without a BMS they count on 14.5 °C.
- **The kitchen is not among those rooms,** because its air is so damp while people cook that no other room could be cooled then. Its beam stays shut on most summer days from about 08:00 to 15:00, and the kitchen gets to about 33.5 °C on the hottest day of the week in July 2019. That is normal there, so its alarm comes above 35 °C.
- **The server room** has servers of 6.2 kW, as in the design: `server-rack-1`, whose `load` can be changed from 0 to 12 kW. `room-cooler-1` holds the room at 22 °C with its own controller. Stop it with its point `on`, and the room is at 28 °C in about 5 minutes at 6 kW, when the BMS raises an alarm. In a real room the metal of the racks and the servers would warm too, which takes some more minutes. That is not in the model.
- **The stair core** stands at the back of the meeting room, as in the design. It goes from the ground to the ceiling of floor 3.
- **The fan room** is on the roof with the air handling unit. The ducts go down beside the stairs, and the pipes of its coil along the north wall. The app calls it floor 4.
- **Nothing passes through the slabs between the floors,** except into the cold room and the freezer room: they feel 15 °C below and 21 °C above. The rooms on two floors do not have the same walls, and a room can only touch one other room above or below it.
- **What it takes when everything is at work,** and what the large units were sized for, is in [office/README.md](office/README.md).

## The supermarket

| Room | Size | Heated to |
|---|---|---|
| Entrance and checkouts | 12 × 36 m | 20 °C |
| Shop floor | 46.5 × 23.9 m | 20 °C |
| Cold aisle, along the back wall | 46.5 × 12 m | 19 °C |
| Meat storage | 12.6 × 3.2 m | Cooled to 0.5 °C |
| Cold room | 12.6 × 4.6 m | Cooled to 3 °C |
| Dry storage | 12.6 × 11 m | 18 °C |
| Freezer room | 12.6 × 4 m | Cooled to −20 °C |
| Bakery | 12.6 × 12.8 m | 20 °C |
| Goods reception | 5 × 36 m | 15 °C |
| Plant room, on the floor above | 10 × 9 m | 16 °C |
| Electrical room, on the floor above | 7.6 × 9 m | 17 °C |
| Staff room, on the floor above | 17.7 × 6.5 m | 21 °C |

- **The arrangement** is that of the linked design (`js/store-building.js`), and the size that of the measured store in section 4 of the spec. The hall and the back rooms are therefore larger than in the design, with more cabinets.
- **How it looks** is that of the design too: a hall with open wooden beams, walls of wood, a glass front that is open until **Front wall** closes it, and an entrance to the west. The packages, the signs and the cars are our own, without any brand. The cabinets are still plain blocks.
- **The codes** are those of the design: MC for tall cabinets, DC for the deli counter, FI for freezer islands, FC for tall freezers, EV for the coolers of the cold rooms, CR-1 for the compressor rack, and GC-1 for the roof cooler. PC is ours, for the plug-in cabinets with drinks beside the checkouts.
- **Each cabinet has its own controller,** with its setpoint and its defrosts, and goes on without the BMS. `gateway-1` puts them on the network, with the unit numbers 1 to 40, and 41 to 43 for the plug-in cabinets.
- **The defrosts are spread out** by the cabinets themselves: each has another `defrost-interval`. Nothing in the BMS plans them yet.
- **The hall is one room to the eye and three in the calculation:** the entrance, the shop floor and the cold aisle. They are open to each other, so air moves between them all the time.
- **The air handling unit stands on the roof of the hall,** `ahu-1`. Its coil is made for water of 40 °C, which the recovered heat of the refrigeration can give. Nothing recovers that yet, so the heating water of the store warms it.
- **The fresh air comes out of two long ducts of cloth** under the ceiling, `cloth-duct-1` in the entrance and `cloth-duct-2` along the shop floor. The used air is taken from the cold aisle, where it is coolest, so all fresh air passes the aisle on its way out. `supply-damper-1` is for the entrance, `supply-damper-2` for the shop floor with the cold aisle, `supply-damper-3` for the bakery, and `supply-damper-4` for the staff room, as in the design. `supply-damper-5` for the goods reception is ours. The hall has no extract dampers: what comes in goes out.
- **The entrance** is `entrance-1`, with AC-1 of the design: doors that open for each customer, and a warm air curtain over them. Each person in the hall passes them four times an hour, so the option "Number of people" also says how much outdoor air comes in. The BMS runs the air curtain in the opening hours.
- **Its heat** comes from radiators and district heating for now. Another card of slice 10 recovers it from the refrigeration.
- **The store is open every day from 08:00 to 22:00.** The BMS lowers the rooms by 2 °C at night, and the ventilation runs in the opening hours.
- **`core/tests/supermarket.rs` looks at the goods,** in winter and summer, without a BMS and with defrosts. The test of every template looks at the rooms. A whole week of the goods in each season runs each night.
