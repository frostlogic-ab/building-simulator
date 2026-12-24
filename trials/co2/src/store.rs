//! The measured store: what it asks of the plant, from the paper [N6].
//!
//! D. Steuer, A. Matos Martins, F. Strengbohm, S. Sawalha and J. Arias, "Supermarket retrofit of
//! a refrigeration system with heat recovery and geothermal integration: A Swedish case study",
//! Gustav Lorentzen Conference 2026, paper 0071.

/// Measured in a year, in MWh.
pub const MEASURED_CHILLED: f64 = 175.0;
pub const MEASURED_FROZEN: f64 = 39.0;
pub const MEASURED_HEAT: f64 = 175.0;
pub const MEASURED_BOREHOLES: f64 = 248.0;

pub const HOURS: usize = 8760;

/// Hours from the start of the year at which the measured heat begins: 24 September 2024, where
/// figure 5, "for the heating season", begins. Its curve goes on to the end of the year.
const HEATING_FROM: f64 = 162.0 * 24.0;

/// The cooling by the boreholes in kW, on average in each month from 15 April 2024 on. Read from
/// figure 6, and then all multiplied by 0.951: the year has to give the 248 MWh of the text.
const BOREHOLES: [f64; 12] = [
    43.9, 31.8, 25.8, 25.3, 25.2, 23.6, 21.2, 25.0, 19.8, 23.7, 38.0, 37.4,
];

/// The same months, in days from the start.
const MONTHS: [f64; 13] = [
    0.0, 30.0, 61.0, 91.0, 122.0, 153.0, 183.0, 214.0, 244.0, 275.0, 306.0, 334.0, 365.0,
];

/// When the store asks for heat.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Heating {
    /// In the heating season of figure 5.
    Season,
    /// Whenever figure 7 gives a demand, also on summer nights.
    AllYear,
}

/// What the plant has to do at one moment.
#[derive(Clone, Copy, Debug)]
pub struct Demand {
    /// °C.
    pub outdoor: f64,
    /// In W, all four.
    pub chilled: f64,
    pub frozen: f64,
    pub heat: f64,
    pub boreholes: f64,
}

impl Demand {
    /// Figure 7: how the loads follow the outdoor temperature.
    pub fn at(outdoor: f64, boreholes: f64) -> Self {
        let ventilation = if outdoor <= 14.0 {
            30.0 - outdoor
        } else {
            16.0 * (15.0 - outdoor).max(0.0)
        };
        let radiators = if outdoor <= 14.0 {
            (40.0 - 2.5 * outdoor) / 3.0
        } else {
            5.0 / 3.0 * (15.0 - outdoor).max(0.0)
        };
        Self {
            outdoor,
            chilled: 1000.0 * (46.0 + 22.0 * outdoor.max(0.0) / 35.0),
            frozen: 20_000.0,
            heat: 1000.0 * (ventilation + radiators),
            boreholes,
        }
    }
}

/// The year that was measured, from 15 April 2024.
pub struct Year {
    /// °C, every hour.
    outdoor: Vec<f64>,
    pub heating: Heating,
    pub has_boreholes: bool,
}

impl Year {
    pub fn new(heating: Heating, has_boreholes: bool) -> Self {
        let text = include_str!("../data/orebro-2024-2025.csv");
        let lines = text.lines().filter(|it| !it.starts_with('#'));
        let outdoor: Vec<f64> = lines.map(|it| it.parse().expect("a number")).collect();
        assert_eq!(outdoor.len(), HOURS);
        Self {
            outdoor,
            heating,
            has_boreholes,
        }
    }

    /// `hour` hours after the start.
    pub fn demand(&self, hour: f64) -> Demand {
        let last = HOURS - 1;
        let index = (hour as usize).min(last);
        let (now, next) = (self.outdoor[index], self.outdoor[(index + 1).min(last)]);
        let outdoor = now + (hour - index as f64).clamp(0.0, 1.0) * (next - now);
        let month = MONTHS[1..].partition_point(|it| it * 24.0 <= hour).min(11);
        let boreholes = if self.has_boreholes {
            1000.0 * BOREHOLES[month]
        } else {
            0.0
        };
        let mut demand = Demand::at(outdoor, boreholes);
        if self.heating == Heating::Season && hour < HEATING_FROM {
            demand.heat = 0.0;
        }
        demand
    }
}
