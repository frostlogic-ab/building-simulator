//! Which part of a step is done, for whoever wants to know how long each takes.
//!
//! The simulation may not see the time of the computer. So it only says what it has just
//! finished, and the one who listens looks at a clock.

use std::fmt;

/// A part of a step. Everything in a step belongs to one of them.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Domain {
    /// Breakers, controllers, actuators, and what the devices remember.
    Control,
    /// Pressure and flow of the air.
    AirFlow,
    /// Pressure and flow of the water.
    WaterFlow,
    /// The heat in the air, with its coils, wheels and frost.
    AirHeat,
    /// The heat in the water, with exchangers, radiators, beams and tanks.
    WaterHeat,
    Refrigerant,
    Electricity,
    /// Rooms, people, sun, doors, goods and display cases.
    Rooms,
    /// What the sensors feel and measure.
    Sensors,
}

impl Domain {
    pub const ALL: [Self; 9] = [
        Self::Control,
        Self::AirFlow,
        Self::WaterFlow,
        Self::AirHeat,
        Self::WaterHeat,
        Self::Refrigerant,
        Self::Electricity,
        Self::Rooms,
        Self::Sensors,
    ];
}

impl fmt::Display for Domain {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(match self {
            Self::Control => "control",
            Self::AirFlow => "air flow",
            Self::WaterFlow => "water flow",
            Self::AirHeat => "air heat",
            Self::WaterHeat => "water heat",
            Self::Refrigerant => "refrigerant",
            Self::Electricity => "electricity",
            Self::Rooms => "rooms",
            Self::Sensors => "sensors",
        })
    }
}

/// Hears of each domain, right after the work on it. A domain can come more than once in a
/// step.
pub type Listener = Box<dyn FnMut(Domain) + Send>;
