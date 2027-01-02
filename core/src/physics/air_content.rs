//! What the air carries besides heat: moisture and CO₂.
//!
//! Both follow the air through the building. In a room they mix with all its air at
//! once, and people add to them:
//!
//! ```text
//! supply air ──► room ──► extract air
//!                 ▲
//!               people
//! ```
//!
//! They change no temperature here: the heat in the moisture is left out, and so is
//! the moisture that walls and furniture take up and give back. Metal that is colder than the
//! dew point of the air takes water out of it: a coil with cold water ([`super::coil`]), an
//! evaporator ([`super::frost`]), and a heat recovery wheel, which gives most of it back to the
//! air on its other side ([`super::wheel`]).
//!
//! Water that the air of a room cannot carry settles on its surfaces, as dew or as frost
//! on the floor and the goods. It goes back when the air is drier. All water is thus
//! somewhere.

use super::frost::CONDENSING_HEAT;
use super::media::{AIR_DENSITY, AIR_HEAT_CAPACITY};
use crate::clock::STEP;
use crate::model::moment::{keep, stored};

/// The CO₂ in the air outdoors, in ppm. Rounded from the yearly means that NOAA
/// publishes for the years around 2023.
pub const OUTDOOR_CO2: f64 = 420.0;

/// Of the air at sea level, in Pa.
const PRESSURE: f64 = 101_325.0;
/// The weight of a molecule of water, compared with one of air.
const WATER_TO_AIR: f64 = 0.622;

/// Water that has settled goes back to the air as if this much dry air came in, in air
/// changes for each second. Assumption: three in an hour, which is what 3 W/(m²·K) between
/// the air and the floor means in a room of 3 m.
const DRYING: f64 = 3.0 / 3600.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Content {
    /// ppm of the volume.
    pub co2: f64,
    /// kg of water for each kg of dry air.
    pub water: f64,
}

stored!(Content: co2, water);

impl Content {
    /// Outdoors at `temperature` in °C. `humidity` is the relative humidity as a
    /// share.
    pub fn outdoors(temperature: f64, humidity: f64) -> Self {
        Self {
            co2: OUTDOOR_CO2,
            water: water_at(humidity * saturated(temperature)),
        }
    }

    /// Several flows of air together, each with its size. `None` when nothing flows.
    pub fn mixed(flows: impl Iterator<Item = (f64, Self)>) -> Option<Self> {
        let mut total = 0.0;
        let mut sum = Self::default();
        for (flow, it) in flows {
            total += flow;
            sum.co2 += flow * it.co2;
            sum.water += flow * it.water;
        }
        (total > 0.0).then(|| Self {
            co2: sum.co2 / total,
            water: sum.water / total,
        })
    }

    /// What `flow` kg/s of this air brings to a room, when as much air with `other` leaves it.
    pub fn brought_by(self, flow: f64, other: Self) -> GivenOff {
        GivenOff {
            // From ppm of the volume.
            co2: flow / AIR_DENSITY * (self.co2 - other.co2) / 1e6,
            water: flow * (self.water - other.water),
        }
    }

    /// The relative humidity at `temperature` in °C, as a share. As in weather
    /// reports, it is counted over water, also below 0 °C.
    pub fn relative_humidity(self, temperature: f64) -> f64 {
        let pressure = PRESSURE * self.water / (WATER_TO_AIR + self.water);
        pressure / saturated(temperature)
    }

    /// The temperature at which water from it begins to settle, in °C. Below 0 °C too, it is
    /// counted over water.
    pub fn dew_point(self) -> f64 {
        let pressure = PRESSURE * self.water / (WATER_TO_AIR + self.water);
        dew_point_at(pressure)
    }
}

/// The dew point of air at `temperature` in °C with this relative humidity as a share, in °C.
pub fn dew_point(temperature: f64, humidity: f64) -> f64 {
    dew_point_at(humidity * saturated(temperature))
}

/// The other way round than [`saturated`].
fn dew_point_at(pressure: f64) -> f64 {
    // Air without any water has none. This is far below what anything here gets to.
    let exponent = (pressure.max(1e-3) / 611.2).ln();
    243.12 * exponent / (17.62 - exponent)
}

/// The pressure of water vapour in air at `temperature` that can carry no more, in Pa.
/// With the Magnus formula, and the values that the World Meteorological Organization
/// uses for −45 to 60 °C.
fn saturated(temperature: f64) -> f64 {
    611.2 * (17.62 * temperature / (243.12 + temperature)).exp()
}

/// The same at ice of `temperature`, with the values of the World Meteorological
/// Organization for −65 to 0 °C. Above 0 °C it is at water.
fn saturated_over_ice(temperature: f64) -> f64 {
    if temperature >= 0.0 {
        saturated(temperature)
    } else {
        611.2 * (22.46 * temperature / (272.62 + temperature)).exp()
    }
}

/// What the air right at ice or water of `temperature` in °C carries, in kg of water for
/// each kg of dry air.
pub fn water_over_ice(temperature: f64) -> f64 {
    water_at(saturated_over_ice(temperature))
}

/// Metal while air passes it, which water settles on or goes away from.
#[derive(Clone, Copy, Debug)]
pub(super) struct WetMetal {
    /// In °C.
    pub temperature: f64,
    /// J/K.
    pub heat_capacity: f64,
    /// The water on it, in kg.
    pub water: f64,
}

/// The water that settles on metal in `seconds` while `flow` kg/s of air passes with `water` in
/// each kg, in kg/s. Below zero, the air takes back what is there.
///
/// It follows the heat: the air evens out the same `share` of the difference in water as of the
/// difference in temperature (Lewis). The heat of the water warms the metal meanwhile, which then
/// takes less. That is included, so that it is stable also for thin metal.
pub(super) fn settles(metal: WetMetal, flow: f64, water: f64, share: f64, seconds: f64) -> f64 {
    let at_metal = water_over_ice(metal.temperature);
    let difference = water - at_metal;
    if flow <= 0.0 || (difference <= 0.0 && metal.water <= 0.0) {
        return 0.0;
    }
    // How much more the air at the metal carries when that is one degree warmer.
    let rises = water_over_ice(metal.temperature + 0.5) - water_over_ice(metal.temperature - 0.5);
    let warms = CONDENSING_HEAT * seconds / metal.heat_capacity;
    let settles = share * flow * difference / (1.0 + share * flow * rises * warms);
    settles.max(-metal.water / seconds)
}

/// kg of water for each kg of dry air, when its vapour has this pressure in Pa.
fn water_at(pressure: f64) -> f64 {
    WATER_TO_AIR * pressure / (PRESSURE - pressure)
}

/// What is given off in a room. Below zero, it is taken away.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GivenOff {
    /// m³/s
    pub co2: f64,
    /// kg/s
    pub water: f64,
}

/// The moisture and CO₂ in the air of a room.
#[derive(Clone, Copy, Debug)]
pub struct RoomAir {
    /// m³
    volume: f64,
    content: Content,
    /// The water on the surfaces of the room, in kg.
    settled: f64,
    /// It goes back to the air as if this much dry air came in, in m³/s.
    drying: f64,
}

keep!(RoomAir: content);

impl RoomAir {
    pub fn new(volume: f64, content: Content) -> Self {
        Self {
            volume,
            content,
            settled: 0.0,
            drying: DRYING * volume,
        }
    }

    /// The same where air is blown over the surfaces. `conductance` is that between them and
    /// the air, in W/K: water follows heat (Lewis).
    pub fn with_surfaces(self, conductance: f64) -> Self {
        Self {
            drying: conductance / AIR_HEAT_CAPACITY / AIR_DENSITY,
            ..self
        }
    }

    pub fn content(&self) -> Content {
        self.content
    }

    /// The water that has settled on the surfaces of the room, in kg.
    pub fn settled(&self) -> f64 {
        self.settled
    }

    /// For a saved moment.
    pub fn set_settled(&mut self, kilograms: f64) {
        self.settled = kilograms.max(0.0);
    }

    /// Water that has settled on a cold part and drips into the room, in kg. The caller takes it
    /// out of the air.
    pub fn drip(&mut self, kilograms: f64) {
        self.settled += kilograms;
    }

    /// All water in the room: in its air and on its surfaces, in kg.
    pub fn water(&self) -> f64 {
        self.volume * AIR_DENSITY * self.content.water + self.settled
    }

    /// Moves it one [`STEP`] ahead. `flow` kg/s of air enters with `supply` in it, and
    /// as much room air leaves. `temperature` is that of the room in °C.
    ///
    /// Water that the air cannot carry at that temperature settles on the surfaces. The
    /// air takes it back when it is drier than it would be right at them.
    pub fn step(&mut self, flow: f64, supply: Content, given_off: GivenOff, temperature: f64) {
        let flow = flow / AIR_DENSITY;
        let seconds = STEP.as_secs_f64();
        let store = self.volume / seconds;
        let after = |now: f64, supply: f64, given_off: f64| {
            (store * now + flow * supply + given_off) / (store + flow)
        };
        let Content { co2, water } = self.content;
        let given_water = given_off.water / AIR_DENSITY;
        let mut water = after(water, supply.water, given_water).max(0.0);

        let most = water_at(saturated(temperature));
        let dry = water_over_ice(temperature) - water;
        if water > most {
            self.settled += (water - most) * (store + flow) * AIR_DENSITY * seconds;
            water = most;
        } else if self.settled > 0.0 && dry > 0.0 {
            // As if so much air came in that is damp enough.
            let drying = self.drying;
            let goes = drying * dry * (store + flow) / (store + flow + drying);
            let goes = goes.min(self.settled / (AIR_DENSITY * seconds));
            self.settled -= goes * AIR_DENSITY * seconds;
            water += goes / (store + flow);
        }
        self.content = Content {
            co2: after(co2, supply.co2, given_off.co2 * 1e6),
            water,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn air_carries_as_much_water_as_in_the_tables() {
        // From a table of saturated steam: 2.339 kPa at 20 °C, which is 14.7 g/kg.
        assert!((saturated(20.0) - 2339.0).abs() < 10.0);
        assert!((water_at(saturated(20.0)) - 0.0147).abs() < 0.0001);
        // Cold air is dry when it has been warmed.
        let outdoors = Content::outdoors(-10.0, 0.8);
        assert!((outdoors.relative_humidity(-10.0) - 0.8).abs() < 1e-9);
        let indoors = outdoors.relative_humidity(21.0);
        assert!((0.08..0.11).contains(&indoors), "{indoors}");
    }

    #[test]
    fn a_closed_room_never_gets_damper_than_the_air_can_carry() {
        let mut room = RoomAir::new(30.0, Content::outdoors(5.0, 0.8));
        let wet = GivenOff {
            co2: 0.0,
            water: 0.001,
        };
        for _ in 0..7200 {
            room.step(0.0, Content::default(), wet, 5.0);
        }
        assert!((room.content().relative_humidity(5.0) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn at_its_dew_point_air_is_full() {
        for (temperature, humidity) in [(23.0, 0.5), (18.0, 0.95), (-5.0, 0.7)] {
            let air = Content::outdoors(temperature, humidity);
            let dew_point = air.dew_point();
            assert!(dew_point < temperature);
            assert!((air.relative_humidity(dew_point) - 1.0).abs() < 1e-9);
            assert!((super::dew_point(temperature, humidity) - dew_point).abs() < 1e-9);
        }
        // From a table: 23 °C and 50% is 12.0 °C.
        assert!((super::dew_point(23.0, 0.5) - 12.0).abs() < 0.1);
    }

    #[test]
    fn water_that_settles_goes_back_when_the_air_is_dry() {
        let mut room = RoomAir::new(30.0, Content::outdoors(5.0, 0.8));
        let before = room.water();
        let wet = GivenOff {
            co2: 0.0,
            water: 0.0001,
        };
        for _ in 0..7200 {
            room.step(0.0, Content::default(), wet, 5.0);
        }
        let settled = room.settled();
        assert!(settled > 0.2, "{settled} kg");
        // Nothing is lost.
        assert!((room.water() - before - 0.36).abs() < 1e-9);

        let dry = Content::outdoors(-10.0, 0.8);
        for _ in 0..12 * 7200 {
            room.step(0.03, dry, GivenOff::default(), 5.0);
        }
        assert!(room.settled() < 0.5 * settled, "{} kg", room.settled());
    }

    #[test]
    fn ice_dries_the_air_more_than_water_as_cold() {
        // From a table: 103.2 Pa over ice of −20 °C, and 125.4 Pa over water.
        assert!((saturated_over_ice(-20.0) - 103.2).abs() < 0.5);
        assert!((saturated(-20.0) - 125.4).abs() < 1.0);
        assert!((water_over_ice(0.0) - water_at(611.2)).abs() < 1e-12);
    }

    #[test]
    fn flows_mix_by_their_size() {
        let with = |co2| Content { co2, water: 0.0 };
        let mixed = Content::mixed([(3.0, with(400.0)), (1.0, with(800.0))].into_iter());
        assert_eq!(mixed, Some(with(500.0)));
        assert_eq!(Content::mixed([(0.0, with(400.0))].into_iter()), None);
    }
}
