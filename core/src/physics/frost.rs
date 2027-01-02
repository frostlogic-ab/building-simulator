//! Water from the air that settles on a cold coil, as dew or as frost, and frost that
//! melts.
//!
//! The coil is cut into sections, which the air passes one after the other. In each of
//! them:
//!
//! - **Water settles** where the surface is so cold that the air at it can carry less than
//!   the air that passes. It follows the heat: the same share of the difference in water is
//!   evened out as of the difference in temperature (Lewis). Air that is drier than that
//!   takes water from the frost again.
//! - **Below 0 °C it is frost,** and above it is dew, which runs off at once.
//! - **Frost keeps heat out,** because it is a bad conductor, and **narrows the way of the
//!   air** between the fins. The fans then move less air, and the coil cools less.
//! - **It melts** when the metal behind it is warmer than 0 °C, with the heat of that metal,
//!   and runs off.
//!
//! Water that settles gives its heat to the metal, and what melts takes it from there. The
//! heat in the moisture of the air is not counted anywhere else in the building, so it
//! comes from outside in the heat report. All water is counted as liquid of 0 °C.
//!
//! Not included: that frost gets denser with time, the little heat that it takes to warm
//! it, and melted water that stays between the fins or that goes back to the air.

use super::air_content::water_over_ice;
use crate::clock::STEP;
use crate::model::moment::keep;

/// J/kg of water.
const MELTING_HEAT: f64 = 333_500.0;
/// From gas to liquid at 0 °C, in J/kg.
pub(super) const CONDENSING_HEAT: f64 = 2_501_000.0;

/// kg/m³. Assumption: between fresh frost, with about 100, and old frost, with about 400.
const DENSITY: f64 = 250.0;
/// W/(m·K), at that density: `0.02422 + 7.214e-4 d + 1.1797e-6 d²` (Yonko and Sepsy, 1967).
const CONDUCTIVITY: f64 = 0.278;

/// How well metal gives its heat to frost that melts on it, in W/(m²·K). Assumption: there
/// is a film of water in between, of a few tenths of a mm.
const CONTACT: f64 = 200.0;

/// How well air takes heat from fins and tubes at the flow that a coil is built for, in
/// W/(m²·K). Assumption: usual for coils with a fan. It says how large the surface is.
const AIR_COEFFICIENT: f64 = 25.0;

/// The pressure that the air loses grows with this power when its way gets narrower: it
/// then moves faster, in a narrower gap. Assumption, between even flow (3) and rough.
const NARROWING_EXPONENT: f64 = 3.0;

/// The share of the way that always stays open, so that there is a number for the pressure.
/// Hardly any air passes then.
const LEAST_OPEN: f64 = 0.03;

/// What frost can settle on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Surface {
    /// Of all sections together, in m².
    pub area: f64,
    /// Between two fins, in m.
    pub fin_spacing: f64,
}

impl Surface {
    /// The surface of a coil that moves this much heat between air and metal for each
    /// degree, in W/K, at the flow it is built for.
    pub fn of_coil(conductance: f64, fin_spacing: f64) -> Self {
        Self {
            area: conductance / AIR_COEFFICIENT,
            fin_spacing,
        }
    }
}

/// One section while the air passes it in a step.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Section {
    /// Of its metal, in °C.
    pub metal: f64,
    /// That the air gives to it, in W. Below zero, the metal warms the air.
    pub heat: f64,
    /// Between the air and the surface, in W/K, without the frost.
    pub conductance: f64,
    /// The heat that warms its metal by one degree, in J/K.
    pub heat_capacity: f64,
}

/// The frost on a coil.
#[derive(Clone, Debug)]
pub struct Frost {
    surface: Surface,
    /// In each section, in kg.
    layers: Vec<f64>,
    /// All water that has run off so far, in kg.
    drained: f64,
    /// What settled in the last step, less what the air took back, in kg/s.
    settling: f64,
    /// The water that ran off in the last step, in kg/s.
    draining: f64,
}

keep!(Frost: layers, drained);

impl Frost {
    /// A clean coil.
    pub fn new(surface: Surface, sections: usize) -> Self {
        Self {
            surface,
            layers: vec![0.0; sections],
            drained: 0.0,
            settling: 0.0,
            draining: 0.0,
        }
    }

    /// Takes the place of `old`, with its frost.
    pub fn replace(&mut self, old: &Self) {
        self.layers.clone_from(&old.layers);
        self.drained = old.drained;
        self.settling = old.settling;
        self.draining = old.draining;
    }

    /// Of all frost, in kg.
    pub fn mass(&self) -> f64 {
        self.layers.iter().sum()
    }

    /// The share of the room between the fins that the frost takes, from 0 to 1. Twice the mass
    /// takes twice the room.
    pub fn filled(&self) -> f64 {
        let room = self.surface.area * self.surface.fin_spacing / 2.0;
        (self.mass() / DENSITY / room).min(1.0)
    }

    /// All water that has run off the coil so far, as dew or melted, in kg.
    pub fn drained(&self) -> f64 {
        self.drained
    }

    /// The water that ran off the coil in the last step, as dew or melted, in kg/s. What the air
    /// takes back does not run off.
    pub fn draining(&self) -> f64 {
        self.draining
    }

    /// How thick the frost in a section is, in m, if it is the same everywhere there.
    fn thickness(&self, section: usize) -> f64 {
        self.layers[section] / DENSITY / self.section_area()
    }

    /// What the frost puts in the way of the heat between the air and the metal of a
    /// section, in K/W.
    pub fn resistance(&self, section: usize) -> f64 {
        self.thickness(section) / CONDUCTIVITY / self.section_area()
    }

    /// The share of the way between the fins that is open, where it is narrowest.
    pub fn open_share(&self) -> f64 {
        let open = (0..self.layers.len()).map(|it| self.open(it));
        open.fold(1.0, f64::min)
    }

    fn open(&self, section: usize) -> f64 {
        // It grows from both sides.
        let closed = 2.0 * self.thickness(section) / self.surface.fin_spacing;
        (1.0 - closed).max(LEAST_OPEN)
    }

    /// How many times as much pressure the same air loses as without any frost.
    pub fn narrowing(&self) -> f64 {
        let sections = (0..self.layers.len()).map(|it| self.open(it).powf(-NARROWING_EXPONENT));
        sections.sum::<f64>() / self.layers.len() as f64
    }

    /// Lets `flow` kg/s of air pass the `sections` in this order, by their number, and then
    /// melts what is on warm metal. `water` is what each kg of the air carries.
    ///
    /// Returns what each kg carries when it leaves. Adds the heat that each section gets
    /// to `heat`, in W.
    pub fn step(
        &mut self,
        flow: f64,
        mut water: f64,
        sections: &[(usize, Section)],
        heat: &mut [f64],
    ) -> f64 {
        let seconds = STEP.as_secs_f64();
        self.settling = 0.0;
        let drained = self.drained;
        for (index, section) in sections {
            let had = self.layers[*index];
            let settles = self.settles(*index, section, flow, water);
            if flow > 0.0 {
                water -= settles / flow;
            }
            self.settling += settles;
            let is_frost = section.metal < 0.0 || had > 0.0;
            if is_frost {
                self.layers[*index] = (had + settles * seconds).max(0.0);
                heat[*index] += settles * (CONDENSING_HEAT + MELTING_HEAT);
            } else {
                self.drained += settles * seconds;
                heat[*index] += settles * CONDENSING_HEAT;
            }

            let melts = self.melts(*index, section);
            self.layers[*index] = (self.layers[*index] - melts * seconds).max(0.0);
            self.drained += melts * seconds;
            heat[*index] -= melts * MELTING_HEAT;
        }
        self.draining = ((self.drained - drained) / seconds).max(0.0);
        water
    }

    /// The water that settles in a section, in kg/s. Below zero, the air takes it back.
    fn settles(&self, index: usize, section: &Section, flow: f64, water: f64) -> f64 {
        if flow <= 0.0 {
            return 0.0;
        }
        let has = self.layers[index];
        let mut surface = section.metal + section.heat * self.resistance(index);
        if has > 0.0 {
            surface = surface.min(0.0);
        }
        let capacity_flow = flow * super::media::AIR_HEAT_CAPACITY;
        let share = -(-section.conductance / capacity_flow).exp_m1();
        let settles = share * flow * (water - water_over_ice(surface));
        // Dry metal has nothing to give.
        settles.max(-has / STEP.as_secs_f64())
    }

    /// The frost that melts in a section, in kg/s.
    fn melts(&self, index: usize, section: &Section) -> f64 {
        if section.metal <= 0.0 {
            return 0.0;
        }
        let seconds = STEP.as_secs_f64();
        // It cannot cool the metal below 0 °C.
        let conductance = (CONTACT * self.section_area()).min(section.heat_capacity / seconds);
        (conductance * section.metal / MELTING_HEAT).min(self.layers[index] / seconds)
    }

    fn section_area(&self) -> f64 {
        self.surface.area / self.layers.len() as f64
    }

    /// The heat that the moisture of the air brought in the last step, in W.
    pub fn heat_from_moisture(&self) -> f64 {
        self.settling * CONDENSING_HEAT
    }

    /// The heat in the frost, in J. It is below zero, because it takes heat to make water of
    /// it.
    pub fn stored(&self) -> f64 {
        -self.mass() * MELTING_HEAT
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physics::media::AIR_HEAT_CAPACITY;

    const SURFACE: Surface = Surface {
        area: 20.0,
        fin_spacing: 0.006,
    };
    /// kg/s.
    const FLOW: f64 = 1.0;
    /// Damp air at about 3 °C.
    const WATER: f64 = 0.004;

    /// Sections with this metal in air of 3 °C, in the order in which the air passes them.
    fn sections(metal: f64) -> Vec<(usize, Section)> {
        let section = Section {
            metal,
            heat: 60.0 * (3.0 - metal),
            conductance: 60.0,
            heat_capacity: 1000.0,
        };
        (0..4).rev().map(|it| (it, section)).collect()
    }

    /// Frost on all sections, after `hours` in that air.
    fn after(hours: u32, metal: f64) -> Frost {
        let mut frost = Frost::new(SURFACE, 4);
        for _ in 0..hours * 7200 {
            frost.step(FLOW, WATER, &sections(metal), &mut [0.0; 4]);
        }
        frost
    }

    #[test]
    fn the_air_loses_what_settles() {
        let mut frost = Frost::new(SURFACE, 4);
        let mut heat = [0.0; 4];
        let water = frost.step(FLOW, WATER, &sections(-8.0), &mut heat);
        assert!(water < WATER && water > water_over_ice(-8.0));
        let settled = (WATER - water) * FLOW * STEP.as_secs_f64();
        assert!((frost.mass() / settled - 1.0).abs() < 1e-9);
        assert_eq!(frost.drained(), 0.0);
        // The air meets the last section first, and is drier in the next.
        assert!(frost.layers[3] > frost.layers[0]);
        // What comes from the air and the frost is what the metal gets.
        let given = frost.heat_from_moisture() - frost.stored() / STEP.as_secs_f64();
        assert!((heat.iter().sum::<f64>() / given - 1.0).abs() < 1e-9);
    }

    #[test]
    fn frost_takes_room_between_the_fins_by_its_mass() {
        // Between fins that are 6 mm apart, each side of 10 m² has 3 mm of room: 30 litres.
        let surface = Surface {
            area: 10.0,
            fin_spacing: 0.006,
        };
        let with = |mass: f64| Frost {
            layers: vec![mass / 2.0; 2],
            ..Frost::new(surface, 2)
        };
        assert_eq!(with(0.0).filled(), 0.0);
        assert!((with(1.5).filled() - 0.2).abs() < 1e-12);
        assert!((with(3.0).filled() - 0.4).abs() < 1e-12);
        assert_eq!(with(20.0).filled(), 1.0);
    }

    #[test]
    fn frost_keeps_heat_out_and_narrows_the_way() {
        let clean = Frost::new(SURFACE, 4);
        assert_eq!((clean.resistance(0), clean.narrowing()), (0.0, 1.0));
        let frosted = after(6, -8.0);
        assert!(frosted.mass() > 3.0, "{} kg", frosted.mass());
        assert!(frosted.resistance(0) > 0.0);
        assert!(frosted.narrowing() > 1.5, "{}", frosted.narrowing());
        assert!(frosted.open_share() < 0.9);
    }

    #[test]
    fn dew_runs_off_at_once() {
        // The metal is above 0 °C, but colder than the dew point of the air.
        let mut frost = Frost::new(SURFACE, 4);
        let mut heat = [0.0; 4];
        let water = frost.step(FLOW, 0.010, &sections(2.0), &mut heat);
        assert_eq!(frost.mass(), 0.0);
        let settled = (0.010 - water) * FLOW * STEP.as_secs_f64();
        assert!((frost.drained() / settled - 1.0).abs() < 1e-9);
        assert!((frost.draining() * STEP.as_secs_f64() / settled - 1.0).abs() < 1e-9);
    }

    #[test]
    fn dry_air_takes_the_frost_back() {
        let mut frost = after(1, -8.0);
        let before = frost.mass();
        let mut heat = [0.0; 4];
        let water = frost.step(FLOW, 0.001, &sections(-2.0), &mut heat);
        assert!(water > 0.001);
        assert!(frost.mass() < before);
        assert!(heat.iter().all(|it| *it < 0.0), "that takes heat: {heat:?}");
        assert_eq!((frost.drained(), frost.draining()), (0.0, 0.0));
    }

    /// With warm metal and no air, all of it becomes water, for 333.5 kJ/kg.
    #[test]
    fn melting_takes_heat_and_all_of_the_water_runs_off() {
        let mut frost = after(2, -8.0);
        let before = frost.mass();
        let mut given = 0.0;
        while frost.mass() > 0.0 {
            let mut heat = [0.0; 4];
            frost.step(0.0, WATER, &sections(5.0), &mut heat);
            given -= heat.iter().sum::<f64>() * STEP.as_secs_f64();
            assert!(frost.draining() > 0.0);
        }
        frost.step(0.0, WATER, &sections(5.0), &mut [0.0; 4]);
        assert_eq!(frost.draining(), 0.0);
        assert!((frost.drained() / before - 1.0).abs() < 1e-9);
        assert!((given / (before * MELTING_HEAT) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn a_coil_gets_the_surface_that_its_heat_needs() {
        let surface = Surface::of_coil(500.0, 0.006);
        assert!((surface.area - 20.0).abs() < 1e-9);
        // The conductance of all sections together takes the usual share of the heat.
        let share = 1.0 - f64::exp(-500.0 / (FLOW * AIR_HEAT_CAPACITY));
        assert!((0.3..0.5).contains(&share));
    }
}
