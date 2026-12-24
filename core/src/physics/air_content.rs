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
//! the moisture that walls and furniture take up and give back. Coils and wheels
//! leave both as they are.

use super::media::AIR_DENSITY;
use crate::clock::STEP;
use crate::model::moment::{keep, stored};

/// The CO₂ in the air outdoors, in ppm. Rounded from the yearly means that NOAA
/// publishes for the years around 2023.
pub const OUTDOOR_CO2: f64 = 420.0;

/// Of the air at sea level, in Pa.
const PRESSURE: f64 = 101_325.0;
/// The weight of a molecule of water, compared with one of air.
const WATER_TO_AIR: f64 = 0.622;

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

    /// The relative humidity at `temperature` in °C, as a share. As in weather
    /// reports, it is counted over water, also below 0 °C.
    pub fn relative_humidity(self, temperature: f64) -> f64 {
        let pressure = PRESSURE * self.water / (WATER_TO_AIR + self.water);
        pressure / saturated(temperature)
    }
}

/// The pressure of water vapour in air at `temperature` that can carry no more, in Pa.
/// With the Magnus formula, and the values that the World Meteorological Organization
/// uses for −45 to 60 °C.
fn saturated(temperature: f64) -> f64 {
    611.2 * (17.62 * temperature / (243.12 + temperature)).exp()
}

/// kg of water for each kg of dry air, when its vapour has this pressure in Pa.
fn water_at(pressure: f64) -> f64 {
    WATER_TO_AIR * pressure / (PRESSURE - pressure)
}

/// What is given off in a room.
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
}

keep!(RoomAir: content);

impl RoomAir {
    pub fn new(volume: f64, content: Content) -> Self {
        Self { volume, content }
    }

    pub fn content(&self) -> Content {
        self.content
    }

    /// Moves it one [`STEP`] ahead. `flow` kg/s of air enters with `supply` in it, and
    /// as much room air leaves. `temperature` is that of the room in °C.
    ///
    /// Water that the air cannot carry at that temperature becomes dew, and is gone.
    pub fn step(&mut self, flow: f64, supply: Content, given_off: GivenOff, temperature: f64) {
        let flow = flow / AIR_DENSITY;
        let store = self.volume / STEP.as_secs_f64();
        let after = |now: f64, supply: f64, given_off: f64| {
            (store * now + flow * supply + given_off) / (store + flow)
        };
        let Content { co2, water } = self.content;
        let water = after(water, supply.water, given_off.water / AIR_DENSITY);
        self.content = Content {
            co2: after(co2, supply.co2, given_off.co2 * 1e6),
            water: water.min(water_at(saturated(temperature))),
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
    fn flows_mix_by_their_size() {
        let with = |co2| Content { co2, water: 0.0 };
        let mixed = Content::mixed([(3.0, with(400.0)), (1.0, with(800.0))].into_iter());
        assert_eq!(mixed, Some(with(500.0)));
        assert_eq!(Content::mixed([(0.0, with(400.0))].into_iter()), None);
    }
}
