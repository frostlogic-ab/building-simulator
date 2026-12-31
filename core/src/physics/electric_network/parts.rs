//! What the current passes on its way to the loads.

use num_complex::Complex64;
use serde_json::{Value as Json, json};

use super::solver::Link;
use crate::clock::STEP;
use crate::model::Id;
use crate::model::moment::{Keep, Stored, field, keep};

/// Something between two junctions.
#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    Cable(Cable),
    /// It loses no voltage. In a real one it is a few watts at full current.
    Breaker(Breaker),
    /// It loses no voltage.
    Meter(Meter),
    /// Two places that are one, such as the two ends of a copper bar.
    Joint,
}

impl Part {
    pub(super) fn link(&self) -> Link {
        match self {
            Self::Cable(it) => Link::Closed(it.impedance()),
            Self::Breaker(it) if it.state != BreakerState::On => Link::Open,
            Self::Breaker(_) | Self::Meter(_) | Self::Joint => Link::Closed(Complex64::ZERO),
        }
    }

    /// Moves it for one step, with the current in each phase in A and the power that
    /// passed in W.
    /// Whether what passes changes it, so that it needs [`Self::step`].
    pub(super) fn changes(&self) -> bool {
        matches!(self, Self::Breaker(_) | Self::Meter(_))
    }

    /// The room that gets its heat.
    pub(super) fn room(&self) -> Option<&Id> {
        match self {
            Self::Cable(cable) => cable.room(),
            Self::Breaker(_) | Self::Meter(_) | Self::Joint => None,
        }
    }

    pub(super) fn step(&mut self, currents: [f64; 3], power: f64) {
        match self {
            Self::Cable(_) | Self::Joint => {}
            Self::Breaker(it) => it.step(currents),
            Self::Meter(it) => it.energy += power * STEP.as_secs_f64(),
        }
    }

    /// Goes on with what `old` had from step to step, if it is of the same kind.
    pub(super) fn continue_from(&mut self, old: &Self) {
        match (self, old) {
            (Self::Breaker(new), Self::Breaker(old)) => {
                new.state = old.state;
                new.heat = old.heat;
            }
            (Self::Meter(new), Self::Meter(old)) => new.energy = old.energy,
            _ => {}
        }
    }
}

/// A copper cable with three phases and a neutral of the same size.
///
/// What it loses becomes heat in the room where it is, in the same step. The heat
/// that its own metal holds is left out.
#[derive(Clone, Debug, PartialEq)]
pub struct Cable {
    length: f64,
    cross_section: f64,
    room: Option<Id>,
}

impl Cable {
    // Both are the values for calculating voltage drop in IEC 60364-5-52, annex G.
    /// The resistivity of copper as warm as it is in use, in Ω·mm²/m. That is 1.25
    /// times the one at 20 °C.
    const RESISTIVITY: f64 = 0.0225;
    /// In Ω/m.
    const REACTANCE: f64 = 0.08e-3;

    /// A cable that is not in a room, so its heat leaves the building. `length` is in
    /// m and `cross_section`, of each conductor, in mm².
    ///
    /// # Panics
    /// If one of them is not above zero.
    pub fn new(length: f64, cross_section: f64) -> Self {
        Self {
            length: above_zero(length),
            cross_section: above_zero(cross_section),
            room: None,
        }
    }

    /// The same cable in a room, which gets its heat.
    #[must_use]
    pub fn in_room(self, room: Id) -> Self {
        Self {
            room: Some(room),
            ..self
        }
    }

    pub fn room(&self) -> Option<&Id> {
        self.room.as_ref()
    }

    /// Of one conductor, in Ω.
    pub(super) fn impedance(&self) -> Complex64 {
        let resistance = Self::RESISTIVITY * self.length / self.cross_section;
        Complex64::new(resistance, Self::REACTANCE * self.length)
    }
}

/// An energy meter.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Meter {
    /// J
    energy: f64,
}

impl Keep for Meter {
    fn save(&self) -> Json {
        json!({ "energy": self.energy.store() })
    }

    fn restore(&mut self, saved: &Json) -> Option<()> {
        let energy: f64 = field(saved, "energy")?;
        self.energy = Some(energy).filter(|it| it.is_finite())?;
        Some(())
    }
}

impl Meter {
    /// A meter that shows zero.
    pub fn new() -> Self {
        Self::default()
    }

    /// What has passed since it was new, in kWh.
    pub fn energy(&self) -> f64 {
        self.energy / 3.6e6
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BreakerState {
    On,
    /// Switched off by hand.
    Off,
    /// Switched off by its own protection.
    Tripped,
}

/// The current at which a breaker trips at once (IEC 60898-1).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Curve {
    /// Between 3 and 5 times its rating. For sockets and lighting.
    B,
    /// Between 5 and 10 times. For small motors.
    C,
    /// Between 10 and 20 times. For motors that are hard to start.
    D,
}

impl Curve {
    /// Where it trips at once here, in times the rating: the middle of its band.
    pub fn at_once(self) -> f64 {
        match self {
            Self::B => 4.0,
            Self::C => 7.5,
            Self::D => 15.0,
        }
    }
}

/// A circuit breaker with one pole for each phase. All of them open together.
///
/// Each pole has a strip of metal that the current warms, and that trips the breaker
/// when it is too hot. It takes minutes at a small overload and seconds at a large
/// one, and less when it is warm already. A magnet trips it at once at a very high
/// current.
///
/// Only a hand on it or its own protection changes its state. It is a physical part,
/// as in [`crate::points::Kind::Physical`]: nothing on the network may reach
/// [`Breaker::switch_on`] and [`Breaker::switch_off`].
#[derive(Clone, Debug, PartialEq)]
pub struct Breaker {
    rating: f64,
    curve: Curve,
    state: BreakerState,
    /// How much warmer each strip is than its surroundings. 1 is where it ends up at
    /// the rated current.
    heat: [f64; 3],
}

// Where its handle stands is a point.
keep!(Breaker: heat);

impl Breaker {
    /// The current that is just enough to trip it after a long time, in times its
    /// rating. IEC 60898-1 says that 1.13 may not trip it in an hour, and that 1.45
    /// must.
    const LIMIT: f64 = 1.3;
    /// How fast the strip warms, in s. Assumption: 2.55 times the rating then trips it
    /// from cold in 30 s. IEC 60898-1 says between 1 and 60 s, or 120 s above 32 A.
    const TIME_CONSTANT: f64 = 100.0;

    /// A cold breaker that is on. `rating` is in A.
    ///
    /// # Panics
    /// If `rating` is not above zero.
    pub fn new(rating: f64, curve: Curve) -> Self {
        Self {
            rating: above_zero(rating),
            curve,
            state: BreakerState::On,
            heat: [0.0; 3],
        }
    }

    pub fn state(&self) -> BreakerState {
        self.state
    }

    /// Switches it on by hand, also after it has tripped. While it is still warm it
    /// trips sooner.
    pub fn switch_on(&mut self) {
        self.state = BreakerState::On;
    }

    /// Switches it off by hand.
    pub fn switch_off(&mut self) {
        self.state = BreakerState::Off;
    }

    /// Its curve: how long it takes to trip from cold at a steady `current` in A, in
    /// s. `None` when it never does.
    pub fn trip_time(&self, current: f64) -> Option<f64> {
        let times = current / self.rating;
        let square = times * times;
        if times >= self.curve.at_once() {
            Some(0.0)
        } else if times > Self::LIMIT {
            let left = square - Self::LIMIT * Self::LIMIT;
            Some(Self::TIME_CONSTANT * (square / left).ln())
        } else {
            None
        }
    }

    fn step(&mut self, currents: [f64; 3]) {
        let keeps = (-STEP.as_secs_f64() / Self::TIME_CONSTANT).exp();
        let mut trips = false;
        for (heat, current) in self.heat.iter_mut().zip(currents) {
            let times = current / self.rating;
            let end = times * times;
            *heat = end + (*heat - end) * keeps;
            trips |= *heat >= Self::LIMIT * Self::LIMIT || times >= self.curve.at_once();
        }
        if trips && self.state == BreakerState::On {
            self.state = BreakerState::Tripped;
        }
    }
}

#[track_caller]
pub(super) fn above_zero(size: f64) -> f64 {
    assert!(size > 0.0 && size.is_finite(), "{size} is not above zero");
    size
}

#[track_caller]
pub(super) fn zero_or_more(size: f64) -> f64 {
    assert!(size >= 0.0 && size.is_finite(), "{size} is below zero");
    size
}

#[track_caller]
pub(super) fn share(share: f64) -> f64 {
    assert!((0.0..=1.0).contains(&share), "{share} is not from 0 to 1");
    share
}
