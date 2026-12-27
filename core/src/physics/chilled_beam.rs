//! A chilled beam: cold water in a finned coil under the ceiling, which takes heat from the
//! air of the room.
//!
//! Air of the room gets to the coil in two ways, which add up:
//!
//! - **By itself,** because the air that the coil cools is heavier and sinks.
//! - **With the supply air,** which comes out of nozzles in the beam and drags several times as
//!   much air of the room along. More supply air therefore takes more heat into the water,
//!   besides what it cools or warms by itself.
//!
//! The water passes [`ELEMENTS`] elements, one after the other. In each of them:
//!
//! ```text
//! water ──[ to the metal ]──> surface ──[ to the air ]──> air of the room
//!
//! to the air    K · ( s · (ΔT / ΔT₀)^¼ + (1 − s) · (supply air / supply air₀)^0.6 )
//! ```
//!
//! `s` is the share that the beam takes without any supply air, and `₀` is what it is built
//! for, from which `K` follows.
//!
//! **Water settles on it** where the surface is colder than the dew point of the room. It
//! follows the heat, as on every [cold coil](super::frost). It then drips into the room, and
//! the air takes it back when it is dry enough. A chilled beam has no drain, so its controller
//! must shut the water before that. The heat of that moisture is not counted: the water takes
//! up as much on the beam as the room gives again to dry the floor.
//!
//! Not included: radiation, which is less than a tenth of the heat of a beam like this, and that
//! the air under the ceiling is a little warmer than the rest of the room.

use std::fmt;

use super::air_content::water_over_ice;
use super::balance::{HeatReport, Side};
use super::media::{AIR_HEAT_CAPACITY, WATER_HEAT_CAPACITY, Water};
use crate::clock::STEP;
use crate::model::moment::keep;

/// As in a [radiator](super::radiator).
const ELEMENTS: usize = 10;

/// J/(kg·K), copper with some aluminium. Assumption: that of the metal of a coil with tubes of
/// copper and fins of aluminium, by weight half of each.
const METAL_HEAT_CAPACITY: f64 = 640.0;

/// At the flows it is built for, how much of the resistance to heat is between the water and
/// the surface. Hand calculation: water at 0.8 m/s in tubes of 12 mm gives about 3,500 W/(m²·K),
/// and air on the fins about 10. The fins have some 20 times the surface of the tubes.
const WATER_RESISTANCE_SHARE: f64 = 0.1;

/// As in a [coil](super::coil): slower water takes up less heat, and water that stands still
/// this share of it.
const WATER_EXPONENT: f64 = 0.85;
const STILL_WATER: f64 = 0.064;

/// How the heat grows with the supply air. Assumption: as air along plates, between smooth
/// (0.5) and rough flow (0.8).
const SUPPLY_AIR_EXPONENT: f64 = 0.6;
/// How the conductance grows with the temperature difference where air moves by itself.
const STILL_AIR_EXPONENT: f64 = 0.25;

/// What a chilled beam is built for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChilledBeamSize {
    /// The heat that the water takes up at the temperatures and the supply air below, in W.
    pub power: f64,
    /// °C.
    pub water_in: f64,
    /// °C.
    pub water_out: f64,
    /// Of the air of the room, in °C.
    pub room: f64,
    /// Of the supply air, in kg/s.
    pub air_flow: f64,
    /// The share of the power that is left without any supply air, from 0 to 1.
    pub still_share: f64,
    /// The water in it, in kg.
    pub water_mass: f64,
    /// kg.
    pub metal_mass: f64,
}

impl ChilledBeamSize {
    /// The water flow that it is built for, in kg/s.
    pub fn water_flow(&self) -> f64 {
        self.power / (WATER_HEAT_CAPACITY * (self.water_out - self.water_in))
    }

    fn mean_difference(&self) -> f64 {
        self.room - f64::midpoint(self.water_in, self.water_out)
    }
}

/// No beam can take up that heat at those temperatures.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ImpossibleBeam;

impl fmt::Display for ImpossibleBeam {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the water must enter colder than it leaves, and leave colder than the room")
    }
}

impl std::error::Error for ImpossibleBeam {}

/// The air around a beam.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Around {
    /// °C.
    pub temperature: f64,
    /// What it carries, in kg of water for each kg of dry air.
    pub water: f64,
    /// The supply air that passes the beam, in kg/s.
    pub supply_air: f64,
}

/// A chilled beam with its temperatures.
#[derive(Clone, Debug)]
pub struct ChilledBeam {
    size: ChilledBeamSize,
    /// Between the water and the surface, and between the surface and the air, for one
    /// element, in W/K.
    to_surface: f64,
    to_air: f64,
    /// J/K for one element.
    capacity: f64,
    /// Of the water and the tubes, from where the water enters to where it leaves, in °C.
    elements: [f64; ELEMENTS],
    /// All water that has settled on it so far, in kg.
    condensed: f64,
    /// The heat that came with new water and metal since the last step, in J.
    brought: f64,
    last: Flows,
}

/// The last step.
#[derive(Clone, Copy, Debug, Default)]
struct Flows {
    water_in: Water,
    water_out: Water,
    /// W.
    from_room: f64,
    /// Where the surface is coldest, in °C. `None` before the first step.
    coldest: Option<f64>,
    /// The water that settled, in kg/s.
    condensing: f64,
    /// W on average.
    brought: f64,
}

keep!(ChilledBeam: elements, condensed);

impl ChilledBeam {
    /// A beam that has `temperature` everywhere, in °C.
    ///
    /// # Errors
    /// If the water does not warm on its way to a temperature below that of the room, or if
    /// another size makes no sense.
    pub fn new(size: ChilledBeamSize, temperature: f64) -> Result<Self, ImpossibleBeam> {
        let above_zero = [
            size.power,
            size.water_out - size.water_in,
            size.room - size.water_out,
            size.air_flow,
            size.water_mass,
            size.metal_mass,
        ];
        let is_possible = above_zero.iter().all(|it| *it > 0.0 && it.is_finite())
            && (0.0..=1.0).contains(&size.still_share);
        if !is_possible {
            return Err(ImpossibleBeam);
        }
        let conductance = conductance_of_an_element(size);
        let heat_capacity =
            size.water_mass * WATER_HEAT_CAPACITY + size.metal_mass * METAL_HEAT_CAPACITY;
        Ok(Self {
            size,
            to_surface: conductance / WATER_RESISTANCE_SHARE,
            to_air: conductance / (1.0 - WATER_RESISTANCE_SHARE),
            capacity: heat_capacity / ELEMENTS as f64,
            elements: [temperature; ELEMENTS],
            condensed: 0.0,
            brought: 0.0,
            last: Flows::default(),
        })
    }

    /// Takes the place of `old`, and continues with its temperatures.
    ///
    /// New water and metal bring heat, or take it away. The next report counts that as heat
    /// from outside the building.
    pub fn replace(&mut self, old: &Self) {
        self.elements = old.elements;
        self.condensed = old.condensed;
        self.last = old.last;
        self.brought = old.brought + (self.stored() - old.stored());
    }

    /// Of its surface where that is coldest, in °C.
    pub fn coldest_surface(&self) -> f64 {
        let coldest = || self.elements.iter().copied().fold(f64::INFINITY, f64::min);
        self.last.coldest.unwrap_or_else(coldest)
    }

    /// The heat that it took from the room in the last step, in W. Below zero, it warmed it.
    pub fn heat_from_room(&self) -> f64 {
        self.last.from_room
    }

    /// The water from the air that settled on it in the last step, in kg/s.
    pub fn condensing(&self) -> f64 {
        self.last.condensing
    }

    /// All water that has settled on it so far, in kg.
    pub fn condensed(&self) -> f64 {
        self.condensed
    }

    /// Moves one step. Returns the water that leaves.
    ///
    /// The temperatures at the end of the step are solved from those before (implicit Euler),
    /// so heat adds up exactly. Only the conductance, which changes slowly, is taken from
    /// before the step.
    pub fn step(&mut self, water: Water, around: Around) -> Water {
        debug_assert!(water.flow >= 0.0 && around.supply_air >= 0.0);
        let keep = self.capacity / STEP.as_secs_f64();
        let flow = water.capacity_flow();
        let water_share = (water.flow / self.size.water_flow()).powf(WATER_EXPONENT);
        let to_surface = self.to_surface * water_share.max(STILL_WATER);
        let supply_share = (around.supply_air / self.size.air_flow).powf(SUPPLY_AIR_EXPONENT);
        let still = self.size.still_share;
        let usual_difference = self.size.mean_difference();

        let mut passing = water.temperature;
        let mut from_room = 0.0;
        let mut coldest = f64::INFINITY;
        let mut condensing = 0.0;
        for element in &mut self.elements {
            let difference = (around.temperature - *element).abs() / usual_difference;
            let by_itself = still * difference.powf(STILL_AIR_EXPONENT);
            let to_air = self.to_air * (by_itself + (1.0 - still) * supply_share);
            let conductance = to_surface * to_air / (to_surface + to_air);
            let heat = keep * *element + flow * passing + conductance * around.temperature;
            *element = heat / (keep + flow + conductance);
            let taken = conductance * (around.temperature - *element);
            from_room += taken;
            let surface = *element + taken / to_surface;
            coldest = coldest.min(surface);
            let too_much = around.water - water_over_ice(surface);
            condensing += to_air / AIR_HEAT_CAPACITY * too_much.max(0.0);
            passing = *element;
        }
        let leaving = Water {
            temperature: passing,
            ..water
        };
        self.condensed += condensing * STEP.as_secs_f64();
        self.last = Flows {
            water_in: water,
            water_out: leaving,
            from_room,
            coldest: Some(coldest),
            condensing,
            brought: self.brought / STEP.as_secs_f64(),
        };
        self.brought = 0.0;
        leaving
    }

    /// The water comes from other parts and goes to other parts, and the room must report the
    /// same heat.
    pub fn heat_report(&self, part: impl Into<String>) -> HeatReport {
        HeatReport::new(part, self.stored())
            .heat_in(Side::Part, self.last.water_in.heat())
            .heat_out(Side::Part, self.last.water_out.heat())
            .heat_in(Side::Part, self.last.from_room)
            .heat_in(Side::Outside, self.last.brought)
    }

    /// Counted from 0 °C, in J.
    fn stored(&self) -> f64 {
        self.elements.iter().sum::<f64>() * self.capacity
    }
}

/// Between the water and the air in one element, in W/K, so that the water leaves as warm as
/// the size says when it flows steadily.
fn conductance_of_an_element(size: ChilledBeamSize) -> f64 {
    let flow = size.water_flow() * WATER_HEAT_CAPACITY;
    // An element has the temperature of the water that leaves it, and the way to the room gets
    // shorter by the same share in each.
    let left = (size.room - size.water_out) / (size.room - size.water_in);
    flow * (left.powf(-1.0 / ELEMENTS as f64) - 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physics::air_content::Content;

    const SIZE: ChilledBeamSize = ChilledBeamSize {
        power: 3000.0,
        water_in: 14.5,
        water_out: 17.5,
        room: 23.0,
        air_flow: 0.1,
        still_share: 0.35,
        water_mass: 10.0,
        metal_mass: 20.0,
    };
    const DRY: Around = Around {
        temperature: 23.0,
        water: 0.005,
        supply_air: 0.1,
    };

    fn cold(flow: f64) -> Water {
        Water {
            flow,
            temperature: 14.5,
        }
    }

    /// After an hour, when nothing changes any more.
    fn settled(size: ChilledBeamSize, water: Water, around: Around) -> ChilledBeam {
        let mut beam = ChilledBeam::new(size, around.temperature).expect("a beam");
        for _ in 0..7200 {
            beam.step(water, around);
        }
        beam
    }

    #[test]
    fn it_takes_up_what_it_is_built_for() {
        let beam = settled(SIZE, cold(SIZE.water_flow()), DRY);
        // The conductance follows a little from how warm each element is.
        assert!(
            (beam.heat_from_room() / 3000.0 - 1.0).abs() < 0.01,
            "{beam:?}"
        );
        assert!((beam.last.water_out.temperature - 17.5).abs() < 0.05);
        let given = beam.last.water_out.heat() - beam.last.water_in.heat();
        assert!((given / beam.heat_from_room() - 1.0).abs() < 1e-6);
    }

    #[test]
    fn supply_air_makes_it_take_up_more() {
        let flow = SIZE.water_flow();
        let with = |supply_air| {
            let around = Around { supply_air, ..DRY };
            settled(SIZE, cold(flow), around).heat_from_room()
        };
        let [still, half, full] = [0.0, 0.05, 0.1].map(with);
        // Less than in proportion, because the water stays colder.
        assert!(
            (0.35..0.55).contains(&(still / full)),
            "{still} W of {full} W"
        );
        assert!(half > still * 1.3 && half < full, "{half} W");
    }

    #[test]
    fn it_takes_up_nothing_when_the_water_stands_still() {
        let beam = settled(SIZE, cold(0.0), DRY);
        assert!(beam.heat_from_room().abs() < 1.0, "{beam:?}");
    }

    #[test]
    fn water_settles_only_where_the_surface_is_colder_than_the_dew_point() {
        let flow = SIZE.water_flow();
        let coldest = settled(SIZE, cold(flow), DRY).coldest_surface();
        // Between the water and the air, and near the water.
        assert!((15.0..15.8).contains(&coldest), "{coldest} °C");
        for (dew_point, settles) in [(coldest - 0.05, false), (coldest + 0.05, true)] {
            let water = Content::outdoors(dew_point, 1.0).water;
            let beam = settled(SIZE, cold(flow), Around { water, ..DRY });
            assert_eq!(beam.condensed() > 0.0, settles, "at {dew_point} °C");
        }
    }

    #[test]
    fn a_beam_that_cannot_be_is_refused() {
        for size in [
            ChilledBeamSize {
                water_out: 14.0,
                ..SIZE
            },
            ChilledBeamSize { room: 17.0, ..SIZE },
            ChilledBeamSize {
                still_share: 1.5,
                ..SIZE
            },
        ] {
            assert_eq!(ChilledBeam::new(size, 20.0).err(), Some(ImpossibleBeam));
        }
    }
}
