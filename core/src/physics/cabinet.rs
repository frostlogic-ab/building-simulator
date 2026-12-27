//! A refrigerated display cabinet: cold air that goes round, and goods on shelves in it.
//!
//! ```text
//!        ┌──────── air curtain ───────┐
//!   coil │                            ▼
//!  fans ─┤   shelves with goods    doors, or open to the aisle ◄── warm, humid air
//!        └────────────────────────────┘                        ──► cold air to the aisle
//! ```
//!
//! - **The air** in the cabinet has one temperature, with the shelves and the inner walls.
//!   It gets heat through the walls and the glass, from the fans, the lighting and the door
//!   frames, and with the air of the aisle.
//! - **The front** is doors or open. Through an open front, or a door while a customer has it
//!   open, warm air comes in at the top and cold air falls out at the bottom, as through the
//!   door of a cold room ([`super::room::Doorway`]). The air curtain holds most of it back.
//!   What the cabinet gets, [`Exchange`] says, and the aisle loses the same.
//! - **The goods** are several layers, from their outside to their middle. Only the outside
//!   touches the air, and an open front lets the aisle warm it by radiation.
//! - **The coil** has a refrigerant that evaporates at a given temperature. Its valve decides
//!   how much of the coil is full of liquid, from the end where the air leaves. The rest has
//!   only gas, and hardly cools. Water from the air settles on the cold part as [`Frost`], which
//!   narrows the way of the air and keeps heat out. The fans then move less air, and the air
//!   curtain gets weaker too.
//! - **Defrost** stops the refrigerant. [`Defrost::Rest`] lets the fans go on, so that the air
//!   of a chilled cabinet melts the frost. [`Defrost::Electric`] stops them, and heats the
//!   coil.
//!
//! When to cool, when to defrost and for how long is up to a controller.
//!
//! As everywhere in the building, the heat in the moisture of the air counts only where the
//! water settles on the coil: see [`super::frost`].
//!
//! Not included: that the air is colder at the top of the front than at its bottom, that goods
//! at the front are warmer than those behind them, dew on the glass, and warm goods that are
//! put in.

use serde_json::{Value as Json, json};

use super::air_content::{Content, GivenOff, RoomAir};
use super::balance::{HeatReport, Side};
use super::frost::{Frost, Section, Surface};
use super::goods::{Goods, GoodsKind, GoodsLimits, GoodsSize};
use super::media::{AIR_DENSITY, AIR_HEAT_CAPACITY};
use super::powered::PoweredBy;
use super::room::flow_through_opening;
use super::tap::{TapUse, Taps};
use crate::clock::STEP;
use crate::model::moment::{Keep, Stored, field};

/// Of the goods, from their outside to their middle.
const LAYERS: usize = 4;

/// Of the coil, in the order in which the air passes them.
const SECTIONS: usize = 8;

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

/// The share of the lighting that warms the cabinet. The rest goes out through the front, or
/// comes from drivers that are outside. The maker of the cabinet in `core/tests/cabinet.rs`
/// adds 35 W of cooling for 52 W more light.
const LIGHT_INSIDE: f64 = 0.7;

/// The share of the heat in the door frames that goes into the cabinet. Assumption: about what
/// has been measured for the heated bar between the doors of household refrigerators.
const DOOR_HEAT_INSIDE: f64 = 0.7;

/// Of steel, in J/(kg·K).
const STEEL: f64 = 460.0;
/// Of a coil with copper tubes and aluminium fins, in J/(kg·K). Assumption: half of each.
const COIL_METAL: f64 = 640.0;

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

/// Air passes the coil at this share of the usual flow without the fans, because cold air
/// sinks and warm air rises. Assumption.
const STILL: f64 = 0.05;
/// The heat between air and metal grows with this power of the flow, as in the heat exchangers
/// of a refrigerant circuit.
const FLOW_EXPONENT: f64 = 0.8;

/// The share of the pressure of the fans that the clean coil takes. The ducts and the curtain
/// take the rest. Assumption.
const COIL_PRESSURE: f64 = 0.4;
/// The pressure of the fans when no air can pass, compared with that at the usual flow.
/// Assumption: small axial fans.
const PRESSURE_WITHOUT_FLOW: f64 = 1.5;

/// How long goods may still have the temperature that is allowed in a defrost after it has
/// ended, in s. Assumption: half an hour to cool the air again.
const AFTER_DEFROST: f64 = 1800.0;

/// What a cabinet is built for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CabinetSize {
    /// Outside, in m.
    pub length: f64,
    pub height: f64,
    pub depth: f64,
    /// Of the doors, or of the opening without them, in m. It is as long as the cabinet.
    pub front_height: f64,
    /// Heat through the walls, the top and the bottom, in W/(m²·K).
    pub walls: f64,
    /// The same through doors that are shut, with their frames.
    pub glass: f64,
    /// Between the goods and around them, in m³.
    pub air: f64,
    /// Shelves and inner walls of steel, in kg.
    pub metal: f64,
    /// What the fans move through a clean coil, in kg/s.
    pub air_flow: f64,
    /// Electricity, in W.
    pub fans: f64,
    pub lighting: f64,
    /// Against dew on the door frames. An open front has none.
    pub door_heating: f64,
    pub coil: CoilSize,
    pub defrost: Defrost,
    pub goods: GoodsKind,
    /// All layers together. The conductance is that with the fans on.
    pub goods_size: GoodsSize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CoilSize {
    /// Between the air and the metal at the usual air flow, in W/K.
    pub air_conductance: f64,
    /// Between the metal and the refrigerant, in W/K.
    pub refrigerant_conductance: f64,
    /// kg.
    pub metal: f64,
    /// Between two fins, in m.
    pub fin_spacing: f64,
}

/// What melts the frost.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Defrost {
    /// The air of the cabinet, while the refrigerant rests. Only air above 0 °C can do that.
    Rest,
    /// A heater in the coil, with this power in W. The fans stop.
    Electric(f64),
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

/// The refrigerant in the coil.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cooling {
    /// °C.
    pub evaporates_at: f64,
    /// The share of the coil that the valve keeps full of liquid, from 0 to 1.
    pub filled: f64,
}

/// The air in front of the cabinet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aisle {
    /// °C.
    pub temperature: f64,
    pub content: Content,
}

/// What the cabinet took from the aisle in the last step. Below zero, it gave.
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

/// What passed in the last step, in W.
#[derive(Clone, Copy, Debug, Default)]
struct Flows {
    exchange: Exchange,
    /// To the outside of the goods, straight from the aisle.
    radiation: f64,
    from_air_to_goods: f64,
    from_air_to_coil: f64,
    from_frost_to_coil: f64,
    from_moisture: f64,
    to_refrigerant: f64,
    /// Without the heater in the coil.
    electricity: f64,
    defrost_heater: f64,
}

/// A cabinet with its air, its goods and its coil.
#[derive(Clone, Debug)]
pub struct Cabinet {
    size: CabinetSize,
    front: Front,
    /// Who has which door open. `None` without any.
    doors: Option<Taps>,

    // What a controller, a switch or the store decides.
    cooling: Option<Cooling>,
    is_defrosting: bool,
    has_fans_on: bool,
    has_lights_on: bool,
    is_store_open: bool,
    powered_by: PoweredBy,

    // The state.
    /// Of the air, in °C.
    air: f64,
    content: RoomAir,
    /// From their outside to their middle.
    goods: [Goods; LAYERS],
    /// Of each section of the coil, in °C.
    metal: [f64; SECTIONS],
    frost: Frost,
    /// In s.
    above_limit: f64,
    /// Since the last defrost, in s.
    since_defrost: f64,

    // The last step.
    doors_open: usize,
    air_flow: f64,
    last: Flows,
}

impl Keep for Cabinet {
    fn save(&self) -> Json {
        json!({
            "air": self.air.store(),
            "content": self.content.save(),
            "settled": self.content.settled().store(),
            "goods": self.goods.iter().map(Keep::save).collect::<Vec<_>>(),
            "metal": self.metal.store(),
            "frost": self.frost.save(),
            "doors": self.doors.as_ref().map(Keep::save),
            "above_limit": self.above_limit.store(),
            "since_defrost": self.since_defrost.store(),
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
        new.metal = field(saved, "metal")?;
        new.frost.restore(saved.get("frost")?)?;
        if let Some(doors) = &mut new.doors
            && let Some(saved) = saved.get("doors").filter(|it| !it.is_null())
        {
            doors.restore(saved)?;
        }
        new.above_limit = field(saved, "above_limit")?;
        new.since_defrost = field(saved, "since_defrost")?;
        *self = new;
        Some(())
    }
}

impl Cabinet {
    /// A cabinet with a clean coil, and everything in it at `temperature` in °C. Its fans and
    /// its lights are on, the store is open, and nothing cools it.
    pub fn new(size: CabinetSize, front: Front, temperature: f64) -> Self {
        let layer = GoodsSize {
            mass: size.goods_size.mass / LAYERS as f64,
            ..size.goods_size
        };
        let surface = Surface::of_coil(size.coil.air_conductance, size.coil.fin_spacing);
        // Air that has been cooled to that temperature is nearly as damp as it can be.
        let content = Content::outdoors(temperature, 0.8);
        Self {
            size,
            front,
            doors: front.doors(),
            cooling: None,
            is_defrosting: false,
            has_fans_on: true,
            has_lights_on: true,
            is_store_open: true,
            powered_by: PoweredBy::default(),
            air: temperature,
            content: RoomAir::new(size.air, content).with_surfaces(size.goods_size.conductance),
            goods: std::array::from_fn(|_| Goods::new(layer, temperature)),
            metal: [temperature; SECTIONS],
            frost: Frost::new(surface, SECTIONS),
            above_limit: 0.0,
            since_defrost: f64::INFINITY,
            doors_open: 0,
            air_flow: 0.0,
            last: Flows::default(),
        }
    }

    /// Fits doors, or removes them. Everything in the cabinet stays as it is.
    pub fn set_front(&mut self, front: Front) {
        self.front = front;
        self.doors = front.doors();
        self.doors_open = 0;
    }

    /// Lets all doors stand open, or leaves them to the customers again.
    pub fn hold_doors_open(&mut self, is_held_open: bool) {
        if let Some(doors) = &mut self.doors {
            doors.hold_open(is_held_open);
        }
    }

    /// What the refrigerant does, or `None` when the valve is shut. In a defrost it is shut,
    /// whatever this is.
    pub fn set_cooling(&mut self, cooling: Option<Cooling>) {
        self.cooling = cooling;
    }

    pub fn set_defrosting(&mut self, is_defrosting: bool) {
        self.is_defrosting = is_defrosting;
    }

    pub fn set_fans_on(&mut self, is_on: bool) {
        self.has_fans_on = is_on;
    }

    pub fn set_lights_on(&mut self, is_on: bool) {
        self.has_lights_on = is_on;
    }

    /// At closing time the night blind comes down, if the cabinet has one.
    pub fn set_store_open(&mut self, is_open: bool) {
        self.is_store_open = is_open;
    }

    /// Without power, the fans, the lights and all heaters are off.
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

    /// What the goods may be now, in °C. It is higher in a defrost and right after it, if the
    /// goods allow that.
    pub fn limit_now(&self) -> f64 {
        let limits = self.limits();
        if self.since_defrost < AFTER_DEFROST {
            limits.at_most_in_defrost
        } else {
            limits.at_most
        }
    }

    /// How long the goods have been warmer than they may be so far, in s.
    pub fn time_above_limit(&self) -> f64 {
        self.above_limit
    }

    pub fn frost(&self) -> &Frost {
        &self.frost
    }

    /// The metal of the coil where it is coldest, in °C. When it is well above 0 °C, a defrost
    /// is done.
    pub fn coldest_metal(&self) -> f64 {
        self.metal.into_iter().fold(f64::INFINITY, f64::min)
    }

    /// What passes the coil, in kg/s.
    pub fn air_flow(&self) -> f64 {
        self.air_flow
    }

    /// How many doors were open in the last step. Without doors there are none.
    pub fn doors_open(&self) -> usize {
        self.doors_open
    }

    pub fn is_blind_down(&self) -> bool {
        let has_blind = matches!(
            self.front,
            Front::Open {
                has_night_blind: true
            }
        );
        has_blind && !self.is_store_open
    }

    /// What it took from the aisle in the last step.
    pub fn exchange(&self) -> Exchange {
        self.last.exchange
    }

    /// The heat that the refrigerant took in the last step, in W: the cooling need.
    pub fn heat_to_refrigerant(&self) -> f64 {
        self.last.to_refrigerant
    }

    /// The electricity that it used in the last step, in W.
    pub fn power(&self) -> f64 {
        self.last.electricity + self.last.defrost_heater
    }

    /// All water in it, in kg: in the air, on the goods and the shelves, and as frost. What has
    /// run off is in [`Frost::drained`].
    pub fn water(&self) -> f64 {
        self.content.water() + self.frost.mass()
    }

    /// Moves it one step, with this air in front of it and so many customers in the aisle.
    pub fn step(&mut self, aisle: Aisle, customers: f64) {
        let has_power = self.powered_by.is_on();
        let heater = match self.size.defrost {
            Defrost::Electric(power) if has_power && self.is_defrosting => power,
            _ => 0.0,
        };
        let stops_fans = self.is_defrosting && matches!(self.size.defrost, Defrost::Electric(_));
        let runs = has_power && self.has_fans_on && !stops_fans;
        let fans = if runs { self.flow_share() } else { 0.0 };
        self.air_flow = fans.max(STILL) * self.size.air_flow;

        self.doors_open = self.doors.as_mut().map_or(0, |it| it.step(customers));
        let front = self.front_now(fans, aisle.temperature);
        let electricity = Electricity::of(self, runs, has_power);

        let (from_air_to_coil, drying) = self.pass_coil(heater);

        // The aisle, the outside of the goods and the air itself pull the air to where they are.
        let outside = self.goods[0].temperature();
        let goods = self.goods_conductance(fans);
        let seconds = STEP.as_secs_f64();
        let store =
            (self.size.air * AIR_DENSITY * AIR_HEAT_CAPACITY + self.size.metal * STEEL) / seconds;
        let from_aisle = self.walls() + front.conductance + front.air_flow * AIR_HEAT_CAPACITY;
        self.air = (store * self.air
            + from_aisle * aisle.temperature
            + goods * outside
            + electricity.inside
            - from_air_to_coil)
            / (store + from_aisle + goods);

        let given_off = GivenOff {
            co2: 0.0,
            water: -drying,
        };
        self.content
            .step(front.air_flow, aisle.content, given_off, self.air);
        let water = front.air_flow * (aisle.content.water - self.content.content().water);

        let from_air_to_goods = goods * (self.air - outside);
        let radiation = front.radiation * (aisle.temperature - outside);
        self.warm_goods(from_air_to_goods + radiation);
        self.count_time(seconds);

        self.last = Flows {
            exchange: Exchange {
                heat: from_aisle * (aisle.temperature - self.air) + radiation - electricity.outside,
                water,
                air: front.air_flow,
            },
            radiation,
            from_air_to_goods,
            from_air_to_coil,
            electricity: electricity.inside + electricity.outside,
            defrost_heater: heater,
            ..self.last
        };
    }

    /// The air that the fans move, as a share of what they are built for. Frost narrows the
    /// way through the coil, and the fans push harder the less air passes them.
    fn flow_share(&self) -> f64 {
        let way = 1.0 - COIL_PRESSURE + COIL_PRESSURE * self.frost.narrowing();
        (PRESSURE_WITHOUT_FLOW / (way + PRESSURE_WITHOUT_FLOW - 1.0)).sqrt()
    }

    /// Through all of its outside but the front, in W/K.
    fn walls(&self) -> f64 {
        let CabinetSize {
            length,
            height,
            depth,
            ..
        } = self.size;
        let area = length * height + 2.0 * length * depth + 2.0 * height * depth;
        self.size.walls * area
    }

    fn front_now(&self, fans: f64, aisle: f64) -> FrontNow {
        let height = self.size.front_height;
        let area = self.size.length * height;
        let full = flow_through_opening(area, height, [self.air, aisle]);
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
            Front::Open { .. } if self.is_blind_down() => FrontNow {
                conductance: BLIND * area,
                radiation: 0.0,
                air_flow: full * past_curtain * BLIND_LETS_THROUGH,
            },
            Front::Open { .. } => FrontNow {
                conductance: 0.0,
                radiation: RADIATION * area,
                air_flow: full * past_curtain,
            },
        }
    }

    /// Lets the air pass the coil, and moves the coil one step. Returns the heat that the air
    /// lost, in W, and the water, in kg/s.
    fn pass_coil(&mut self, heater: f64) -> (f64, f64) {
        let coil = self.size.coil;
        let each = 1.0 / SECTIONS as f64;
        let heat_capacity = coil.metal * COIL_METAL * each;
        let share = self.air_flow / self.size.air_flow;
        let conductance = coil.air_conductance * share.powf(FLOW_EXPONENT) * each;
        let capacity_flow = self.air_flow * AIR_HEAT_CAPACITY;

        let mut air = self.air;
        let sections: [_; SECTIONS] = std::array::from_fn(|it| {
            let covered = 1.0 / (1.0 / conductance + self.frost.resistance(it));
            let evened_out = -(-covered / capacity_flow).exp_m1();
            let heat = capacity_flow * evened_out * (air - self.metal[it]);
            air -= heat / capacity_flow;
            let section = Section {
                metal: self.metal[it],
                heat,
                conductance,
                heat_capacity,
            };
            (it, section)
        });
        let from_air: f64 = sections.iter().map(|(_, it)| it.heat).sum();

        let entering = self.content.content().water;
        let mut from_frost = [0.0; SECTIONS];
        let leaving = self
            .frost
            .step(self.air_flow, entering, &sections, &mut from_frost);

        let cooling = self.cooling.filter(|_| !self.is_defrosting);
        let evaporates_at = cooling.map_or(0.0, |it| it.evaporates_at);
        let filled = cooling.map_or(0.0, |it| it.filled.clamp(0.0, 1.0)) * SECTIONS as f64;
        let store = heat_capacity / STEP.as_secs_f64();
        self.last.to_refrigerant = 0.0;
        for (it, section) in &sections {
            // The air leaves at the last one, and that is where the liquid comes in.
            let after = (SECTIONS - 1 - it) as f64;
            let has_liquid = (filled - after).clamp(0.0, 1.0);
            let conductance = coil.refrigerant_conductance * each * has_liquid;
            let gets = section.heat + from_frost[*it] + heater * each;
            let metal = (store * section.metal + gets + conductance * evaporates_at)
                / (store + conductance);
            self.metal[*it] = metal;
            self.last.to_refrigerant += conductance * (metal - evaporates_at);
        }
        self.last.from_frost_to_coil = from_frost.iter().sum();
        self.last.from_moisture = self.frost.heat_from_moisture();
        (from_air, self.air_flow * (entering - leaving))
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

    fn count_time(&mut self, seconds: f64) {
        self.since_defrost = if self.is_defrosting {
            0.0
        } else {
            self.since_defrost + seconds
        };
        if self.warmest_goods() > self.limit_now() {
            self.above_limit += seconds;
        }
    }

    /// One for its air, one for each layer of the goods, and those of the coil and its frost.
    /// `name` is that of the cabinet, for example `cabinet-1`.
    pub fn heat_reports(&self, name: &str) -> Vec<HeatReport> {
        let last = &self.last;
        let electricity = self.powered_by.side();
        let air = self.size.air * AIR_DENSITY * AIR_HEAT_CAPACITY + self.size.metal * STEEL;
        let coil = self.size.coil.metal * COIL_METAL / SECTIONS as f64;
        let mut reports = vec![
            HeatReport::new(name, air * self.air)
                .electricity_in(electricity, last.electricity)
                .heat_in(Side::Part, last.exchange.heat - last.radiation)
                .heat_out(Side::Part, last.from_air_to_goods)
                .heat_out(Side::Part, last.from_air_to_coil),
            HeatReport::new(
                format!("{name}/coil"),
                coil * self.metal.iter().sum::<f64>(),
            )
            .electricity_in(electricity, last.defrost_heater)
            .heat_in(Side::Part, last.from_air_to_coil)
            .heat_in(Side::Part, last.from_frost_to_coil)
            .heat_out(Side::Part, last.to_refrigerant),
            HeatReport::new(format!("{name}/frost"), self.frost.stored())
                .heat_in(Side::Outside, last.from_moisture)
                .heat_out(Side::Part, last.from_frost_to_coil),
        ];
        let goods = self.goods.iter().enumerate();
        reports.extend(goods.map(|(it, goods)| goods.heat_report(format!("{name}/goods-{it}"))));
        reports
    }
}

/// How easily heat and air pass the front in a step.
struct FrontNow {
    /// To the air of the cabinet, in W/K.
    conductance: f64,
    /// To the outside of the goods, in W/K.
    radiation: f64,
    /// In each direction, in kg/s.
    air_flow: f64,
}

/// What fans, lighting and door frames use, by where it becomes heat, in W.
struct Electricity {
    inside: f64,
    outside: f64,
}

impl Electricity {
    fn of(cabinet: &Cabinet, has_fans: bool, has_power: bool) -> Self {
        let on = |is_on: bool, power: f64| if is_on { power } else { 0.0 };
        let size = &cabinet.size;
        let fans = on(has_fans, size.fans);
        let light = on(has_power && cabinet.has_lights_on, size.lighting);
        let doors = on(has_power && cabinet.doors.is_some(), size.door_heating);
        Self {
            inside: fans + LIGHT_INSIDE * light + DOOR_HEAT_INSIDE * doors,
            outside: (1.0 - LIGHT_INSIDE) * light + (1.0 - DOOR_HEAT_INSIDE) * doors,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: CabinetSize = CabinetSize {
        length: 3.75,
        height: 2.0,
        depth: 0.9,
        front_height: 1.5,
        walls: 0.45,
        glass: 2.0,
        air: 3.0,
        metal: 200.0,
        air_flow: 0.9,
        fans: 115.0,
        lighting: 100.0,
        door_heating: 150.0,
        coil: CoilSize {
            air_conductance: 1200.0,
            refrigerant_conductance: 4000.0,
            metal: 40.0,
            fin_spacing: 0.006,
        },
        defrost: Defrost::Rest,
        goods: GoodsKind::DairyAndColdCuts,
        goods_size: GoodsSize {
            mass: 800.0,
            water: 0.8,
            conductance: 200.0,
        },
    };
    const DOORS: Front = Front::Doors(TapUse {
        number: 5,
        uses_per_hour: 4.0,
        time: 12.0,
    });
    const OPEN: Front = Front::Open {
        has_night_blind: true,
    };
    const FULL: Option<Cooling> = Some(Cooling {
        evaporates_at: -8.0,
        filled: 1.0,
    });

    fn aisle() -> Aisle {
        Aisle {
            temperature: 20.0,
            content: Content::outdoors(20.0, 0.6),
        }
    }

    fn run(cabinet: &mut Cabinet, minutes: u32) {
        for _ in 0..minutes * 120 {
            cabinet.step(aisle(), 10.0);
        }
    }

    #[test]
    fn frost_lowers_the_air_flow_and_the_cooling() {
        let mut cabinet = Cabinet::new(SIZE, OPEN, 3.0);
        cabinet.set_cooling(FULL);
        run(&mut cabinet, 30);
        let clean = (cabinet.air_flow(), cabinet.heat_to_refrigerant());
        run(&mut cabinet, 24 * 60);
        assert!(cabinet.frost().mass() > 10.0);
        // The air is warmer now, and still gives the coil less heat.
        assert!(cabinet.air_temperature() > 5.0);
        let cooling = cabinet.heat_to_refrigerant();
        assert!(cabinet.air_flow() < 0.7 * clean.0);
        assert!(cooling < 0.9 * clean.1, "{cooling} W of {} W", clean.1);
    }

    #[test]
    fn doors_can_be_fitted_and_removed() {
        let mut cabinet = Cabinet::new(SIZE, OPEN, 3.0);
        cabinet.set_cooling(FULL);
        run(&mut cabinet, 60);
        let before = (cabinet.goods_temperatures(), cabinet.water());
        cabinet.set_front(DOORS);
        assert_eq!(before, (cabinet.goods_temperatures(), cabinet.water()));
        let open = cabinet.exchange().air;
        cabinet.step(aisle(), 0.0);
        assert!(cabinet.exchange().air < 0.05 * open);
        cabinet.hold_doors_open(true);
        cabinet.step(aisle(), 0.0);
        assert_eq!(cabinet.doors_open(), 5);
        assert!((cabinet.exchange().air / open - 1.0).abs() < 0.05);
    }

    #[test]
    fn the_night_blind_comes_down_when_the_store_closes() {
        let without = Front::Open {
            has_night_blind: false,
        };
        for (front, has_blind) in [(OPEN, true), (without, false), (DOORS, false)] {
            let mut cabinet = Cabinet::new(SIZE, front, 3.0);
            assert!(!cabinet.is_blind_down());
            cabinet.set_store_open(false);
            assert_eq!(cabinet.is_blind_down(), has_blind);
        }
    }

    #[test]
    fn frozen_goods_may_be_warmer_only_in_a_defrost_and_right_after_it() {
        let size = CabinetSize {
            goods: GoodsKind::Frozen,
            defrost: Defrost::Electric(2000.0),
            ..SIZE
        };
        let mut cabinet = Cabinet::new(size, DOORS, -17.0);
        cabinet.set_cooling(Some(Cooling {
            evaporates_at: -25.0,
            filled: 0.5,
        }));
        cabinet.set_defrosting(true);
        run(&mut cabinet, 10);
        assert!(cabinet.power() > 2000.0 && cabinet.heat_to_refrigerant() == 0.0);
        assert_eq!(cabinet.limit_now(), -15.0);
        cabinet.set_defrosting(false);
        run(&mut cabinet, 29);
        assert!(cabinet.warmest_goods() > -18.0);
        assert_eq!(cabinet.time_above_limit(), 0.0);
        run(&mut cabinet, 11);
        assert_eq!(cabinet.limit_now(), -18.0);
        assert!((cabinet.time_above_limit() - 600.0).abs() < 1.0);
    }

    #[test]
    fn without_power_nothing_uses_any() {
        let mut cabinet = Cabinet::new(SIZE, DOORS, 3.0);
        cabinet.step(aisle(), 0.0);
        assert!((cabinet.power() - 365.0).abs() < 1e-9);
        let air_flow = cabinet.air_flow();
        cabinet.set_powered_by(PoweredBy::Network { is_on: false });
        cabinet.step(aisle(), 0.0);
        assert_eq!(cabinet.power(), 0.0);
        assert!(cabinet.air_flow() < 0.1 * air_flow);
    }

    /// Through text, as in the file of a saved moment.
    #[test]
    fn it_goes_on_from_a_saved_moment_as_if_it_never_stopped() {
        let mut cabinet = Cabinet::new(SIZE, DOORS, 7.9);
        cabinet.set_cooling(FULL);
        run(&mut cabinet, 47);
        let saved = cabinet.save().to_string();
        let mut restored = Cabinet::new(SIZE, DOORS, 20.0);
        restored.set_cooling(FULL);
        let saved = serde_json::from_str(&saved).expect("JSON");
        assert_eq!(restored.restore(&saved), Some(()));
        for it in [&mut cabinet, &mut restored] {
            run(it, 13);
        }
        assert_eq!(cabinet.save(), restored.save());

        // One without frost in it is no cabinet, and changes nothing.
        let mut wrong = saved.clone();
        wrong["frost"] = Json::Null;
        let before = restored.save();
        assert_eq!(restored.restore(&wrong), None);
        assert_eq!(before, restored.save());
    }
}
