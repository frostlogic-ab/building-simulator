//! Goods that lie in cold air: food on a shelf, with a mass and a heat of its own.
//!
//! All of the goods have one temperature. The air around them warms and cools them
//! through their surface, and because they are heavy, they follow it over hours while the
//! air changes within minutes.
//!
//! Most goods are mostly water. How much of it there is decides how much heat they take
//! for each degree (Siebel, 1892), and what happens when they freeze. The water in food
//! does not freeze at one temperature: what is dissolved in it gets stronger as ice forms,
//! so a little more freezes with each degree. The share that is ice is then
//! `1 - freezes at / temperature`, with both in °C (Raoult's law, as in the ASHRAE
//! Handbook, Refrigeration, "Thermal Properties of Foods"). Frozen goods that get a little
//! warmer therefore melt a little too, and that slows them down.
//!
//! Goods whose outside warms before their middle are several layers of [`Goods`], one inside
//! the other. [`super::cabinet`] does that, and has the heat radiation too.
//!
//! Not included: the water that goods lose to the air, and the heat that fresh fruit and
//! vegetables make.
//!
//! How warm food may be is in [`GoodsKind::limits`].

use super::balance::{HeatReport, Side};
use crate::clock::STEP;
use crate::model::moment::keep;

/// What turns to ice when it freezes, in J/kg of water.
const MELTING_HEAT: f64 = 333_500.0;

/// °C. Of most fresh food (ASHRAE, see above).
const FREEZES_AT: f64 = -1.0;

/// Siebel: the heat capacity of what is not water, and what water and ice add to it, in
/// J/(kg·K).
const DRY: f64 = 837.0;
const WITH_WATER: f64 = 3349.0;
const WITH_ICE: f64 = 1256.0;

/// What goods are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GoodsSize {
    /// kg.
    pub mass: f64,
    /// The share of that which is water, from 0 to 1.
    pub water: f64,
    /// Between the goods and the air, for all of their surface, in W/K.
    pub conductance: f64,
}

/// Food by the temperature that it needs.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GoodsKind {
    FreshFish,
    MincedMeatAndPoultry,
    DairyAndColdCuts,
    Frozen,
}

/// The warmest that goods may be, in °C.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GoodsLimits {
    pub at_most: f64,
    /// For a short time, during a defrost and right after it.
    pub at_most_in_defrost: f64,
}

impl GoodsKind {
    /// As in the Swedish industry guide for food stores: see section 4 of the spec.
    pub fn limits(self) -> GoodsLimits {
        let (at_most, at_most_in_defrost) = match self {
            Self::FreshFish => (2.0, 2.0),
            Self::MincedMeatAndPoultry => (4.0, 4.0),
            Self::DairyAndColdCuts => (8.0, 8.0),
            Self::Frozen => (-18.0, -15.0),
        };
        GoodsLimits {
            at_most,
            at_most_in_defrost,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Goods {
    size: GoodsSize,
    /// °C.
    temperature: f64,
    /// The heat from the air in the last step, or from whatever else is around them, in W.
    from_air: f64,
    /// The heat that came with other goods since the last step, in J.
    brought: f64,
    /// The same in the last step, in W.
    was_brought: f64,
}

keep!(Goods: temperature);

impl Goods {
    /// Goods of `temperature`, in °C.
    pub fn new(size: GoodsSize, temperature: f64) -> Self {
        Self {
            size,
            temperature,
            from_air: 0.0,
            brought: 0.0,
            was_brought: 0.0,
        }
    }

    /// Takes the place of `old`, and continues with its temperature. More or fewer goods
    /// bring heat or take it away. The next report counts that as heat from outside the
    /// building.
    pub fn replace(&mut self, old: &Self) {
        self.temperature = old.temperature;
        self.from_air = old.from_air;
        self.brought = old.brought + self.stored() - old.stored();
        self.was_brought = old.was_brought;
    }

    /// In °C.
    pub fn temperature(&self) -> f64 {
        self.temperature
    }

    /// The heat that they took from the air in the last step, in W. Below zero, they warmed
    /// it.
    pub fn heat_from_air(&self) -> f64 {
        self.from_air
    }

    /// Moves one step in air of this temperature, in °C, and returns the heat that the goods
    /// take from it, in W.
    pub fn step(&mut self, air: f64) -> f64 {
        // They change so little in a step that their temperature before it is good enough.
        self.take(self.size.conductance * (air - self.temperature));
        self.from_air
    }

    /// Moves one step in which they get this heat, in W, from whatever is around them.
    pub fn take(&mut self, heat: f64) {
        let seconds = STEP.as_secs_f64();
        self.from_air = heat;
        let heat = self.heat_at(self.temperature) + heat * seconds / self.size.mass;
        self.temperature = self.temperature_with(heat);
        self.was_brought = self.brought / seconds;
        self.brought = 0.0;
    }

    pub fn heat_report(&self, part: impl Into<String>) -> HeatReport {
        HeatReport::new(part, self.stored())
            .heat_in(Side::Part, self.from_air)
            .heat_in(Side::Outside, self.was_brought)
    }

    /// In J, counted from goods of 0 °C.
    fn stored(&self) -> f64 {
        self.size.mass * self.heat_at(self.temperature)
    }

    /// In J/kg, counted from 0 °C.
    fn heat_at(&self, temperature: f64) -> f64 {
        if temperature >= FREEZES_AT {
            return self.fresh() * temperature;
        }
        let ice = 1.0 - FREEZES_AT / temperature;
        self.fresh() * FREEZES_AT + self.frozen() * (temperature - FREEZES_AT)
            - MELTING_HEAT * self.size.water * ice
    }

    /// The other way round.
    fn temperature_with(&self, heat: f64) -> f64 {
        let freezing = self.fresh() * FREEZES_AT;
        if heat >= freezing {
            return heat / self.fresh();
        }
        // `heat_at` times the temperature is a square equation. The colder answer is right.
        let ice = MELTING_HEAT * self.size.water;
        let a = self.frozen();
        let b = freezing - a * FREEZES_AT - ice - heat;
        let c = ice * FREEZES_AT;
        (-b - (b * b - 4.0 * a * c).sqrt()) / (2.0 * a)
    }

    /// J/(kg·K) above the freezing point.
    fn fresh(&self) -> f64 {
        DRY + WITH_WATER * self.size.water
    }

    /// The same far below it, without the ice that melts.
    fn frozen(&self) -> f64 {
        DRY + WITH_ICE * self.size.water
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: GoodsSize = GoodsSize {
        mass: 1000.0,
        water: 0.75,
        conductance: 50.0,
    };

    #[test]
    fn every_temperature_has_its_own_heat() {
        let goods = Goods::new(SIZE, 0.0);
        let mut before = f64::NEG_INFINITY;
        for tenths in -400..=300 {
            let temperature = f64::from(tenths) / 10.0;
            let heat = goods.heat_at(temperature);
            assert!(heat > before, "{temperature} °C");
            before = heat;
            let again = goods.temperature_with(heat);
            assert!((again - temperature).abs() < 1e-6, "{again} °C");
        }
    }

    /// Above the freezing point they come closer to the air as e^(−t·conductance/capacity).
    #[test]
    fn fresh_goods_follow_the_air_over_hours() {
        let mut goods = Goods::new(SIZE, 3.0);
        let capacity = SIZE.mass * goods.fresh();
        let hours = capacity / SIZE.conductance / 3600.0;
        assert!((18.0..19.0).contains(&hours), "{hours} h");
        for _ in 0..7200 {
            goods.step(20.0);
        }
        let expected = 20.0 - 17.0 * f64::exp(-1.0 / hours);
        assert!((goods.temperature() - expected).abs() < 1e-3);
    }

    /// From −18 to +5 °C, minced beef with 73% water takes about 300 kJ/kg: most of it
    /// melts the ice.
    #[test]
    fn frozen_goods_take_most_of_their_heat_to_thaw() {
        let goods = Goods::new(SIZE, 0.0);
        let to_thaw = goods.heat_at(5.0) - goods.heat_at(-18.0);
        assert!((250_000.0..320_000.0).contains(&to_thaw), "{to_thaw} J/kg");
        let without_ice = 5.0 * goods.fresh() + 18.0 * goods.frozen();
        assert!(to_thaw > 4.0 * without_ice);
    }

    #[test]
    fn the_heat_adds_up() {
        let mut goods = Goods::new(SIZE, -20.0);
        let before = goods.stored();
        let mut taken = 0.0;
        for step in 0..100_000 {
            taken += goods.step(f64::from(step) / 4000.0 - 15.0) * STEP.as_secs_f64();
        }
        assert!(taken > 1e6);
        let stored = goods.stored() - before;
        assert!((stored / taken - 1.0).abs() < 1e-6, "{stored} J of {taken}");
    }
}
