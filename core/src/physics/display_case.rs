//! The inside of a refrigerated display cabinet: its air, its goods and its front, without
//! what cools it.
//!
//! ```text
//!        ┌──────── air curtain ───────┐
//!   cold │                            ▼
//!    air ┤   shelves with goods    doors, or open to the aisle ◄── warm, humid air
//!        └────────────────────────────┘                        ──► cold air to the aisle
//! ```
//!
//! - **The air** has one temperature, with the shelves and the inner walls. It gets heat
//!   through the walls and the glass, from the lighting and the door frames, and with the air
//!   of the aisle.
//! - **The front** is doors or open. Through an open front, or a door while a customer has it
//!   open, warm air comes in at the top and cold air falls out at the bottom, as through the
//!   door of a cold room ([`super::room::Doorway`]). The air curtain holds most of it back.
//!   What the case gets, [`Exchange`] says, and the aisle loses the same.
//! - **The goods** are several layers, from their outside to their middle. Only the outside
//!   touches the air, and an open front lets the aisle warm it by radiation.
//! - **Mist on the doors** comes while one is open: its inner pane is cold, and the air of the
//!   aisle is humid. When the door is shut, the dry air inside takes it away again. See
//!   [`Glass`].
//!
//! What cools it is somewhere else, and gives its air to [`Case::step`]:
//! [`super::cabinet`] has a coil whose refrigerant always evaporates at the same temperature,
//! and equipment has an evaporator in the refrigerant circuit of a plant.
//!
//! Not included: that the air is colder at the top of the front than at its bottom, that goods
//! at the front are warmer than those behind them, dew on the outside of the glass, and warm
//! goods that are put in.

use serde_json::{Value as Json, json};

use super::air_content::{Content, GivenOff, RoomAir, water_over_ice};
use super::balance::{HeatReport, Side};
use super::goods::{Goods, GoodsKind, GoodsLimits, GoodsSize};
use super::media::{AIR_DENSITY, AIR_HEAT_CAPACITY};
use super::powered::PoweredBy;
use super::room::flow_through_opening;
use super::tap::{TapUse, Taps};
use crate::clock::STEP;
use crate::model::moment::{Keep, Stored, field};

/// Of the goods, from their outside to their middle.
pub const LAYERS: usize = 4;

/// How much of the air that would pass an open front the air curtain holds back, when the fans
/// move all the air that they are built for. With it, an open cabinet needs the 1.0 kW/m that
/// Fricke and Becker (2011) measured in a store: see `core/tests/cabinet.rs`.
const CURTAIN_HOLDS: f64 = 0.9;

/// What gets past the seals of doors that are shut, as a share of the same front when it is
/// open and has no air curtain. Assumption: a gap of 0.3 mm around each door.
const SHUT: f64 = 0.001;

/// Between the aisle and the outside of the goods through an open front, by radiation, in
/// W/(m²·K). Assumption: 5.3 between black surfaces of 10 °C, less what the shelves and
/// their edges keep out.
const RADIATION: f64 = 4.0;

/// A night blind lets this share of the air through. Assumption: it then about halves what
/// comes in, as in the drinks cabinet of the design.
const BLIND_LETS_THROUGH: f64 = 0.5;
/// The same for heat, in W/(m²·K). Assumption: a cloth with still air on both sides.
const BLIND: f64 = 3.0;

/// The share of the lighting that warms the case. The rest goes out through the front, or
/// comes from drivers that are outside. The maker of the cabinet in `core/tests/cabinet.rs`
/// adds 35 W of cooling for 52 W more light.
const LIGHT_INSIDE: f64 = 0.7;

/// The share of the heat in the door frames that goes into the case. Assumption: about what
/// has been measured for the heated bar between the doors of household refrigerators.
const DOOR_HEAT_INSIDE: f64 = 0.7;

/// Of steel, in J/(kg·K).
const STEEL: f64 = 460.0;

/// Between goods and the air that the fans move, in W/(m²·K). Assumption: air of about 0.3 m/s
/// between the shelves. It says how large their surface is.
const GOODS_COEFFICIENT: f64 = 8.0;
/// Without the fans, this share of it is left.
const GOODS_IN_STILL_AIR: f64 = 0.4;
/// kg/m³. Assumption: food with its packing.
const GOODS_DENSITY: f64 = 900.0;
/// How well goods lead heat, in W/(m·K), fresh and frozen (ASHRAE Handbook, Refrigeration,
/// "Thermal Properties of Foods": usual for meat and dairy).
const FRESH_CONDUCTIVITY: f64 = 0.5;
const FROZEN_CONDUCTIVITY: f64 = 1.5;

/// Between air and the inner pane of a door, in W/(m²·K). Assumption: usual for slow air.
const PANE_COEFFICIENT: f64 = 8.0;
/// The heat that warms one m² of the inner pane by one degree, in J/(m²·K): glass of 4 mm.
const PANE_HEAT_CAPACITY: f64 = 8400.0;
/// The most water that stays on glass as mist, in kg/m². Assumption: with more, drops of about
/// 0.1 mm grow together and run down.
const MOST_MIST: f64 = 0.05;

/// What a case is built for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CaseSize {
    /// Of the front, in m.
    pub length: f64,
    /// Of the doors, or of the opening without them, in m.
    pub front_height: f64,
    /// How much of the air that passes an upright front passes this one, from 0 to 1. Cold air
    /// lies still in a chest that opens at the top.
    pub spills: f64,
    /// Heat through everything but the front, in W/K.
    pub walls: f64,
    /// Heat through doors that are shut, with their frames, in W/(m²·K).
    pub glass: f64,
    /// Between the goods and around them, in m³.
    pub air: f64,
    /// Shelves and inner walls of steel, in kg.
    pub metal: f64,
    /// Electricity, in W.
    pub lighting: f64,
    /// Against dew on the door frames. An open front has none.
    pub door_heating: f64,
    pub goods: GoodsKind,
    /// All layers together. The conductance is that with the fans on.
    pub goods_size: GoodsSize,
}

/// What is between the goods and the aisle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Front {
    /// `time` is how long a customer has a door open, and `uses_per_hour` how often one
    /// customer opens one, for each hour in the aisle.
    Doors(TapUse),
    /// Only the air curtain. A night blind comes down when the store closes.
    Open { has_night_blind: bool },
}

impl Front {
    fn doors(self) -> Option<Taps> {
        match self {
            Self::Doors(how) => Some(Taps::new(how)),
            Self::Open { .. } => None,
        }
    }
}

/// The air in front of the case.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aisle {
    /// °C.
    pub temperature: f64,
    pub content: Content,
}

/// What the case took from the aisle in the last step. Below zero, it gave.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Exchange {
    /// The heat that it took through its walls and its front, less what its lighting and its
    /// door frames gave off outside, in W.
    pub heat: f64,
    /// kg/s.
    pub water: f64,
    /// The air that passed the front in each direction, in kg/s.
    pub air: f64,
}

/// What the fans and the coil do to the air of the case in a step.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cooled {
    /// The air that the fans move, as a share of what the air curtain is built for.
    pub curtain: f64,
    /// The heat that they give to the air, in W. Below zero, they cool it.
    pub heat: f64,
    /// The water that the coil gives to the air, in kg/s. Below zero, it settles there.
    pub water: f64,
}

/// What passed in the last step, in W.
#[derive(Clone, Copy, Debug, Default)]
struct Flows {
    exchange: Exchange,
    /// To the outside of the goods, straight from the aisle.
    radiation: f64,
    from_air_to_goods: f64,
    from_cooling: f64,
    electricity: f64,
}

/// The inner panes of all doors together. They have one temperature, and the same mist on all.
///
/// A pane is between the air of the case and that of the aisle when its door is shut, and as
/// warm as the aisle after some minutes when it is open. As much water settles on it or leaves
/// it as follows from the heat between it and the air (Lewis), as on a coil. Its water is in
/// the balance. Its heat is not: that is a few W while a door is open.
#[derive(Clone, Copy, Debug)]
struct Glass {
    /// °C. `None` before the first step.
    temperature: Option<f64>,
    /// kg/m².
    mist: f64,
}

/// What the glass took in a step, in kg/s. Below zero, it gave.
#[derive(Clone, Copy, Debug, Default)]
struct Misted {
    from_aisle: f64,
    from_case: f64,
}

impl Glass {
    fn new() -> Self {
        Self {
            temperature: None,
            mist: 0.0,
        }
    }

    /// `air` is that of the case, and `open` the share of the doors that stand open.
    fn step(&mut self, size: &CaseSize, air: Aisle, aisle: Aisle, open: f64) -> Misted {
        let seconds = STEP.as_secs_f64();
        let through = (size.glass / PANE_COEFFICIENT).min(1.0);
        let shut = air.temperature + through * (aisle.temperature - air.temperature);
        let goes_to = open * aisle.temperature + (1.0 - open) * shut;
        let before = self.temperature.unwrap_or(shut);
        let slow = PANE_HEAT_CAPACITY / PANE_COEFFICIENT;
        let now = before + (goes_to - before) * seconds / (slow + seconds);
        self.temperature = Some(now);

        let passes = PANE_COEFFICIENT / AIR_HEAT_CAPACITY;
        let at_pane = water_over_ice(now);
        let from_aisle = passes * open * (aisle.content.water - at_pane);
        let from_case = passes * (1.0 - open) * (air.content.water - at_pane);
        let wanted = from_aisle + from_case;
        // No more can leave than what is there, and no more stays than glass can hold.
        let least = -self.mist / seconds;
        let most = (MOST_MIST - self.mist) / seconds;
        let settles = wanted.clamp(least, most);
        let share = if wanted == 0.0 { 0.0 } else { settles / wanted };
        self.mist = (self.mist + settles * seconds).max(0.0);
        let area = size.length * size.front_height;
        Misted {
            from_aisle: from_aisle * share * area,
            from_case: from_case * share * area,
        }
    }
}

/// A case with its air and its goods.
#[derive(Clone, Debug)]
pub struct Case {
    size: CaseSize,
    front: Front,
    /// Who has which door open. `None` without any.
    doors: Option<Taps>,

    // What a controller, a switch or the store decides.
    has_lights_on: bool,
    /// How far down the night blind is, from 0 to 1.
    blind: f64,
    powered_by: PoweredBy,

    // The state.
    /// Of the air, in °C.
    air: f64,
    content: RoomAir,
    /// From their outside to their middle.
    goods: [Goods; LAYERS],
    glass: Glass,

    // The last step.
    doors_open: usize,
    last: Flows,
}

impl Keep for Case {
    fn save(&self) -> Json {
        json!({
            "air": self.air.store(),
            "content": self.content.save(),
            "settled": self.content.settled().store(),
            "goods": self.goods.iter().map(Keep::save).collect::<Vec<_>>(),
            "doors": self.doors.as_ref().map(Keep::save),
            "glass": self.glass.temperature.map(|it| it.store()),
            "mist": self.glass.mist.store(),
        })
    }

    /// Doors that have been fitted since then are shut.
    fn restore(&mut self, saved: &Json) -> Option<()> {
        let mut new = self.clone();
        new.air = field(saved, "air")?;
        new.content.restore(saved.get("content")?)?;
        new.content.set_settled(field(saved, "settled")?);
        let goods = saved.get("goods")?.as_array()?;
        if goods.len() != LAYERS {
            return None;
        }
        for (layer, saved) in new.goods.iter_mut().zip(goods) {
            layer.restore(saved)?;
        }
        if let Some(doors) = &mut new.doors
            && let Some(saved) = saved.get("doors").filter(|it| !it.is_null())
        {
            doors.restore(saved)?;
        }
        // A moment from before there was mist has none.
        new.glass = Glass {
            temperature: field(saved, "glass"),
            mist: field(saved, "mist").unwrap_or_default(),
        };
        *self = new;
        Some(())
    }
}

impl Case {
    /// A case with everything in it at `temperature`, in °C. Its lights are on, and its night
    /// blind is up.
    pub fn new(size: CaseSize, front: Front, temperature: f64) -> Self {
        let layer = GoodsSize {
            mass: size.goods_size.mass / LAYERS as f64,
            ..size.goods_size
        };
        // Air that has been cooled to that temperature is nearly as damp as it can be.
        let content = Content::outdoors(temperature, 0.8);
        Self {
            size,
            front,
            doors: front.doors(),
            has_lights_on: true,
            blind: 0.0,
            powered_by: PoweredBy::default(),
            air: temperature,
            content: RoomAir::new(size.air, content).with_surfaces(size.goods_size.conductance),
            goods: std::array::from_fn(|_| Goods::new(layer, temperature)),
            glass: Glass::new(),
            doors_open: 0,
            last: Flows::default(),
        }
    }

    /// Takes the place of `old`, and continues with its temperatures and its water. Goods and
    /// doors that are new are as [`Goods::replace`] and [`Taps::replace`] say.
    pub fn replace(&mut self, old: &Self) {
        self.air = old.air;
        self.content = RoomAir::new(self.size.air, old.content.content())
            .with_surfaces(self.size.goods_size.conductance);
        self.content.set_settled(old.content.settled());
        for (new, old) in self.goods.iter_mut().zip(&old.goods) {
            new.replace(old);
        }
        if let (Some(new), Some(old)) = (&mut self.doors, &old.doors) {
            new.replace(old);
            self.doors_open = self.doors_open.min(new.number());
        }
        if self.doors.is_some() && old.doors.is_some() {
            self.glass = old.glass;
        }
        self.last = old.last;
    }

    /// Fits doors, or removes them. Everything in the case stays as it is.
    pub fn set_front(&mut self, front: Front) {
        self.front = front;
        self.doors = front.doors();
        self.doors_open = 0;
        self.glass = Glass::new();
    }

    /// Lets all doors stand open, or leaves them to the customers again.
    pub fn hold_doors_open(&mut self, is_held_open: bool) {
        if let Some(doors) = &mut self.doors {
            doors.hold_open(is_held_open);
        }
    }

    pub fn set_lights_on(&mut self, is_on: bool) {
        self.has_lights_on = is_on;
    }

    /// Moves the night blind, from 0 for up to 1 for down. A front without one, and doors, stay
    /// as they are.
    pub fn set_blind(&mut self, down: f64) {
        self.blind = down.clamp(0.0, 1.0);
    }

    /// Fits lamps that use this much, in W, in place of those that it had.
    pub fn set_lighting(&mut self, power: f64) {
        self.size.lighting = power;
    }

    /// Without power, the lights and the door frames are off.
    pub fn set_powered_by(&mut self, powered_by: PoweredBy) {
        self.powered_by = powered_by;
    }

    /// Of the air, in °C.
    pub fn air_temperature(&self) -> f64 {
        self.air
    }

    /// What the air carries.
    pub fn air_content(&self) -> Content {
        self.content.content()
    }

    /// Of each layer of the goods, from their outside to their middle, in °C.
    pub fn goods_temperatures(&self) -> [f64; LAYERS] {
        std::array::from_fn(|it| self.goods[it].temperature())
    }

    /// Of the warmest layer, in °C. The limits count for this one.
    pub fn warmest_goods(&self) -> f64 {
        let layers = self.goods_temperatures();
        layers.into_iter().fold(f64::NEG_INFINITY, f64::max)
    }

    pub fn limits(&self) -> GoodsLimits {
        self.size.goods.limits()
    }

    /// How many doors were open in the last step. Without doors there are none.
    pub fn doors_open(&self) -> usize {
        self.doors_open
    }

    /// How far down the night blind is, from 0 to 1.
    pub fn blind(&self) -> f64 {
        match self.front {
            Front::Open {
                has_night_blind: true,
            } => self.blind,
            _ => 0.0,
        }
    }

    /// The mist on the inside of its doors, in kg/m². `None` without doors.
    pub fn mist(&self) -> Option<f64> {
        self.doors.as_ref().map(|_| self.glass.mist)
    }

    /// What it took from the aisle in the last step.
    pub fn exchange(&self) -> Exchange {
        self.last.exchange
    }

    /// The electricity that its lights and its door frames use now, in W.
    pub fn power(&self) -> f64 {
        let Electricity { inside, outside } = Electricity::of(self);
        inside + outside
    }

    /// All water in it, in kg: in the air, on the goods and the shelves, and on its doors.
    pub fn water(&self) -> f64 {
        let glass = self.size.length * self.size.front_height;
        self.content.water() + self.mist().unwrap_or_default() * glass
    }

    /// Moves it one step, with this air in front of it and so many customers in the aisle.
    pub fn step(&mut self, aisle: Aisle, customers: f64, cooled: Cooled) {
        self.doors_open = self.doors.as_mut().map_or(0, |it| it.step(customers));
        let front = self.front_now(cooled.curtain, aisle.temperature);
        let electricity = Electricity::of(self);

        // The aisle, the outside of the goods and the air itself pull the air to where they are.
        let outside = self.goods[0].temperature();
        let goods = self.goods_conductance(cooled.curtain);
        let store = self.heat_capacity() / STEP.as_secs_f64();
        let from_aisle = self.size.walls + front.conductance + front.air_flow * AIR_HEAT_CAPACITY;
        self.air = (store * self.air
            + from_aisle * aisle.temperature
            + goods * outside
            + electricity.inside
            + cooled.heat)
            / (store + from_aisle + goods);

        let misted = match self.front {
            Front::Doors(how) => {
                let open = self.doors_open as f64 / how.number.max(1) as f64;
                let inside = Aisle {
                    temperature: self.air,
                    content: self.content.content(),
                };
                self.glass.step(&self.size, inside, aisle, open)
            }
            Front::Open { .. } => Misted::default(),
        };
        let given_off = GivenOff {
            co2: 0.0,
            water: cooled.water - misted.from_case,
        };
        self.content
            .step(front.air_flow, aisle.content, given_off, self.air);
        let water = front.air_flow * (aisle.content.water - self.content.content().water)
            + misted.from_aisle;

        let from_air_to_goods = goods * (self.air - outside);
        let radiation = front.radiation * (aisle.temperature - outside);
        self.warm_goods(from_air_to_goods + radiation);

        self.last = Flows {
            exchange: Exchange {
                heat: from_aisle * (aisle.temperature - self.air) + radiation - electricity.outside,
                water,
                air: front.air_flow,
            },
            radiation,
            from_air_to_goods,
            from_cooling: cooled.heat,
            electricity: electricity.inside + electricity.outside,
        };
    }

    /// Of the air, the shelves and the inner walls, in J/K.
    fn heat_capacity(&self) -> f64 {
        self.size.air * AIR_DENSITY * AIR_HEAT_CAPACITY + self.size.metal * STEEL
    }

    fn front_now(&self, fans: f64, aisle: f64) -> FrontNow {
        let height = self.size.front_height;
        let area = self.size.length * height;
        let full = self.size.spills * flow_through_opening(area, height, [self.air, aisle]);
        // Assumption: a curtain that has lost a little of its air still holds nearly as well.
        let lost = 1.0 - fans.min(1.0);
        let past_curtain = 1.0 - CURTAIN_HOLDS * (1.0 - lost * lost);
        match self.front {
            Front::Doors(how) => {
                let open = self.doors_open as f64 / how.number.max(1) as f64;
                let shut = 1.0 - open;
                FrontNow {
                    conductance: self.size.glass * area * shut,
                    radiation: RADIATION * area * open,
                    air_flow: full * (open * past_curtain + shut * SHUT),
                }
            }
            Front::Open { .. } => {
                let down = self.blind();
                FrontNow {
                    conductance: BLIND * area * down,
                    radiation: RADIATION * area * (1.0 - down),
                    air_flow: full * past_curtain * (1.0 - down * (1.0 - BLIND_LETS_THROUGH)),
                }
            }
        }
    }

    /// Between two layers of the goods, in W/K, where they have this temperature.
    fn between_layers(&self, temperature: f64) -> f64 {
        let area = self.size.goods_size.conductance / GOODS_COEFFICIENT;
        let thickness = self.size.goods_size.mass / GOODS_DENSITY / area;
        let conductivity = if temperature < -1.0 {
            FROZEN_CONDUCTIVITY
        } else {
            FRESH_CONDUCTIVITY
        };
        conductivity * area / (thickness / LAYERS as f64)
    }

    /// Between the air and the middle of the outer layer of the goods, in W/K.
    fn goods_conductance(&self, fans: f64) -> f64 {
        let moved = GOODS_IN_STILL_AIR + (1.0 - GOODS_IN_STILL_AIR) * fans.min(1.0);
        let to_surface = self.size.goods_size.conductance * moved;
        let half_a_layer = 2.0 * self.between_layers(self.goods[0].temperature());
        1.0 / (1.0 / to_surface + 1.0 / half_a_layer)
    }

    /// Gives this heat to the outside of the goods, in W, and lets it go on to their middle.
    fn warm_goods(&mut self, heat: f64) {
        let temperatures = self.goods_temperatures();
        let mut comes = heat;
        for layer in 0..LAYERS {
            let goes_on = temperatures.get(layer + 1).map_or(0.0, |next| {
                self.between_layers(temperatures[layer]) * (temperatures[layer] - next)
            });
            self.goods[layer].take(comes - goes_on);
            comes = goes_on;
        }
    }

    /// One for its air, and one for each layer of the goods. `name` is that of the case, for
    /// example `cabinet-1`. What gives [`Cooled::heat`] reports the same heat.
    pub fn heat_reports(&self, name: &str) -> Vec<HeatReport> {
        let last = &self.last;
        let mut reports = vec![
            HeatReport::new(name, self.heat_capacity() * self.air)
                .electricity_in(self.powered_by.side(), last.electricity)
                .heat_in(Side::Part, last.exchange.heat - last.radiation)
                .heat_in(Side::Part, last.from_cooling)
                .heat_out(Side::Part, last.from_air_to_goods),
        ];
        let goods = self.goods.iter().enumerate();
        reports.extend(goods.map(|(it, goods)| goods.heat_report(format!("{name}/goods-{it}"))));
        reports
    }
}

/// How easily heat and air pass the front in a step.
struct FrontNow {
    /// To the air of the case, in W/K.
    conductance: f64,
    /// To the outside of the goods, in W/K.
    radiation: f64,
    /// In each direction, in kg/s.
    air_flow: f64,
}

/// What lighting and door frames use, by where it becomes heat, in W.
struct Electricity {
    inside: f64,
    outside: f64,
}

impl Electricity {
    fn of(case: &Case) -> Self {
        let on = |is_on: bool, power: f64| {
            if is_on && case.powered_by.is_on() {
                power
            } else {
                0.0
            }
        };
        let light = on(case.has_lights_on, case.size.lighting);
        let doors = on(case.doors.is_some(), case.size.door_heating);
        Self {
            inside: LIGHT_INSIDE * light + DOOR_HEAT_INSIDE * doors,
            outside: (1.0 - LIGHT_INSIDE) * light + (1.0 - DOOR_HEAT_INSIDE) * doors,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: CaseSize = CaseSize {
        length: 2.5,
        front_height: 1.5,
        spills: 1.0,
        walls: 5.0,
        glass: 2.0,
        air: 2.0,
        metal: 130.0,
        lighting: 60.0,
        door_heating: 100.0,
        goods: GoodsKind::DairyAndColdCuts,
        goods_size: GoodsSize {
            mass: 530.0,
            water: 0.8,
            conductance: 130.0,
        },
    };

    const DOORS: Front = Front::Doors(TapUse {
        number: 3,
        uses_per_hour: 0.0,
        time: 12.0,
    });

    /// Air of 21 °C, with a humidity as a share.
    fn aisle(humidity: f64) -> Aisle {
        Aisle {
            temperature: 21.0,
            content: Content::outdoors(21.0, humidity),
        }
    }

    /// Goes on for so many minutes while the coil holds about 3 °C.
    fn run(case: &mut Case, aisle: Aisle, minutes: u32) {
        let steps = f64::from(minutes) * 60.0 / STEP.as_secs_f64();
        for _ in 0..steps as usize {
            let cooled = Cooled {
                curtain: 1.0,
                heat: -5000.0 * (case.air_temperature() - 3.0).clamp(0.0, 1.0),
                water: 0.0,
            };
            case.step(aisle, 0.0, cooled);
        }
    }

    #[test]
    fn mist_comes_on_open_doors_in_humid_air_and_goes_when_they_are_shut() {
        let mut case = Case::new(SIZE, DOORS, 3.0);
        run(&mut case, aisle(0.6), 20);
        assert_eq!(case.mist(), Some(0.0), "shut doors are clear");
        case.hold_doors_open(true);
        run(&mut case, aisle(0.6), 3);
        let misted = case.mist().unwrap();
        assert!((0.0005..MOST_MIST).contains(&misted), "{misted} kg/m²");
        case.hold_doors_open(false);
        run(&mut case, aisle(0.6), 60);
        assert_eq!(case.mist(), Some(0.0));
    }

    #[test]
    fn dry_air_leaves_no_mist() {
        let mut case = Case::new(SIZE, DOORS, 3.0);
        run(&mut case, aisle(0.25), 20);
        case.hold_doors_open(true);
        run(&mut case, aisle(0.25), 3);
        assert_eq!(case.mist(), Some(0.0));
    }

    #[test]
    fn a_front_without_doors_has_no_glass() {
        let front = Front::Open {
            has_night_blind: true,
        };
        let mut case = Case::new(SIZE, front, 3.0);
        run(&mut case, aisle(0.6), 3);
        assert_eq!(case.mist(), None);
    }

    #[test]
    fn the_mist_is_kept_with_the_moment() {
        let mut case = Case::new(SIZE, DOORS, 3.0);
        case.hold_doors_open(true);
        run(&mut case, aisle(0.6), 3);
        let mut other = Case::new(SIZE, DOORS, 8.0);
        other.restore(&case.save()).unwrap();
        assert_eq!(other.mist(), case.mist());
    }
}
