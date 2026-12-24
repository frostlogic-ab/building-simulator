//! A vessel that holds the refrigerant that the rest of the circuit does not need now.
//!
//! Liquid lies at its bottom, where the outlet is, and gas is above it, where the inlet
//! is. Only when there is hardly any liquid left does gas come out too.
//!
//! A branch that is a [`Part::GasOutlet`](super::Part::GasOutlet) is a second outlet at the
//! top, for gas alone. It begins where the receiver begins, and what flows through it comes
//! from the gas in the receiver.

use std::fmt;

use super::passage::Width;
use super::table::{Phase, Refrigerant, State};

/// The share of the volume that the liquid has when gas begins to come out with it, or
/// that the gas has when liquid begins to leave through the inlet.
const LEAST: f64 = 0.02;

/// A receiver may be this full of liquid at [`FILLED_AT`]. The liquid needs room to
/// expand when it gets warmer.
const FULLEST: f64 = 0.9;

/// °C.
const FILLED_AT: f64 = 20.0;

/// The openings are this wide, as a share of the side of a cube with the same volume.
/// Assumption: about 17 mm for 5 l.
const OPENING: f64 = 0.1;

/// What a receiver is built for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Receiver {
    /// m³.
    pub volume: f64,
    /// The refrigerant in it when the circuit is filled, before anything has moved, in kg.
    pub charge: f64,
}

/// The refrigerant does not fit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Overfilled {
    /// The largest charge, in kg.
    pub most: f64,
}

impl fmt::Display for Overfilled {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "the charge does not fit in its volume, which can take {:.2} kg",
            self.most
        )
    }
}

impl std::error::Error for Overfilled {}

impl Receiver {
    /// # Errors
    /// If the refrigerant needs more room.
    pub fn check(&self, refrigerant: &Refrigerant) -> Result<(), Overfilled> {
        let pressure = refrigerant.boiling_pressure(FILLED_AT);
        let pressure = pressure.unwrap_or(refrigerant.critical().pressure);
        let most = FULLEST * self.volume / refrigerant.saturation(pressure).liquid_volume;
        if self.charge <= most {
            Ok(())
        } else {
            Err(Overfilled { most })
        }
    }

    pub(super) fn opening(&self) -> Width {
        let side = OPENING * self.volume.cbrt();
        // An opening loses the velocity pressure, a little more than once.
        Width(side * side)
    }

    /// The enthalpy of what leaves through the outlet and through the inlet, when `state`
    /// is that of everything in it.
    pub(super) fn leaving(refrigerant: &Refrigerant, state: &State) -> (f64, f64) {
        if state.phase != Phase::Mixture {
            return (state.enthalpy, state.enthalpy);
        }
        let near = refrigerant.saturation(state.pressure);
        let liquid = (1.0 - state.gas_share) * near.liquid_volume / state.volume;
        let part = |share: f64| (share / LEAST).min(1.0);
        let mix = |pure: f64, part: f64| state.enthalpy + part * (pure - state.enthalpy);
        (
            mix(near.liquid_enthalpy, part(liquid)),
            mix(near.gas_enthalpy, part(1.0 - liquid)),
        )
    }
}
