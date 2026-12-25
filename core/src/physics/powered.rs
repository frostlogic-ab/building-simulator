//! Where a part gets its electricity.

use super::balance::Side;

/// Where a fan, a pump or anything else that uses electricity gets it.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum PoweredBy {
    /// From outside the simulated building. There is always some.
    #[default]
    Outside,
    /// From the electrical network of the building, which reports the same power.
    Network {
        /// Whether it has power and is switched on. Without that the part uses none.
        is_on: bool,
    },
}

impl PoweredBy {
    pub fn is_on(self) -> bool {
        match self {
            Self::Outside => true,
            Self::Network { is_on } => is_on,
        }
    }

    /// Where the electricity comes from in a heat report.
    pub fn side(self) -> Side {
        match self {
            Self::Outside => Side::Outside,
            Self::Network { .. } => Side::Part,
        }
    }
}
