//! Pipes, the expansion valve and every other opening that refrigerant flows through.
//!
//! The flow follows from the lost pressure and the density where it comes from:
//! `flow = width * sqrt(density * pressure drop)`. Not included: gas that reaches the
//! speed of sound, and liquid that begins to boil in the opening. Both would let a
//! little less through at large pressure drops.

/// As for the ducts: 0.02 is usual for smooth pipes with a turbulent flow.
const FRICTION: f64 = 0.02;

/// What the flow loses where it enters and leaves, in velocity pressures.
const ENDS: f64 = 1.5;

/// How easily refrigerant passes, in kg/s at 1 Pa and 1 kg/m³.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Width(pub(super) f64);

impl Width {
    /// The width that lets `flow` kg/s of `density` kg/m³ through at `pressure_drop` Pa.
    pub fn at(flow: f64, density: f64, pressure_drop: f64) -> Self {
        Self(flow / (density * pressure_drop).sqrt())
    }

    /// From the usual measure of a valve: the water in m³/h that it lets through at 1 bar.
    pub fn from_kvs(kvs: f64) -> Self {
        Self::at(kvs / 3600.0 * 1000.0, 1000.0, 100_000.0)
    }
}

/// Lets high-pressure liquid into the evaporator, where it boils at a low pressure.
///
/// The flow rises evenly with the opening, as in an electronic valve. Nothing passes when
/// it is shut.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExpansionValve {
    open: Width,
    /// From 0 to 1.
    opening: f64,
}

impl ExpansionValve {
    /// A valve that is shut. `open` is its width when it is open.
    pub fn new(open: Width) -> Self {
        Self { open, opening: 0.0 }
    }

    /// Sets how far it is open, from 0 to 1.
    pub fn set_opening(&mut self, opening: f64) {
        self.opening = opening.clamp(0.0, 1.0);
    }

    pub fn width(&self) -> Width {
        Width(self.open.0 * self.opening)
    }
}

/// Lets refrigerant out when the pressure before it is too high, by a spring alone. It needs
/// no electricity and no controller, so nothing can switch it off.
///
/// It begins to open at its set pressure, and is open when that is exceeded by
/// [`OPENS_WITHIN`]. It shuts in the same way.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SafetyValve {
    open: Width,
    /// Pa.
    opens_at: f64,
}

/// As a share of the set pressure. Usual for safety valves: they must be open at 10% more.
const OPENS_WITHIN: f64 = 0.1;

impl SafetyValve {
    /// `open` is its width when it is open, and `opens_at` its set pressure in Pa.
    pub fn new(open: Width, opens_at: f64) -> Self {
        Self { open, opens_at }
    }

    /// How wide it is with `pressure` before it, in Pa.
    pub(super) fn width(&self, pressure: f64) -> Width {
        let above = (pressure / self.opens_at - 1.0) / OPENS_WITHIN;
        Width(self.open.0 * above.clamp(0.0, 1.0))
    }
}

/// A pipe, without any heat through its insulation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pipe {
    /// m.
    length: f64,
    /// Inside, in m.
    diameter: f64,
}

impl Pipe {
    /// Both in m.
    pub fn new(length: f64, diameter: f64) -> Self {
        Self { length, diameter }
    }

    fn area(&self) -> f64 {
        self.diameter * self.diameter * std::f64::consts::FRAC_PI_4
    }

    /// m³.
    pub fn volume(&self) -> f64 {
        self.area() * self.length
    }

    pub fn width(&self) -> Width {
        let loss = FRICTION * self.length / self.diameter + ENDS;
        Width(self.area() * (2.0 / loss).sqrt())
    }
}
