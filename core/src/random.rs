//! The random numbers of a run.

/// The one source of random numbers in a run. The clock owns it and hands it to
/// each step, so the numbers are always drawn in the same order.
///
/// It is the SplitMix64 generator. It is written out here because a library may
/// change its numbers between versions, and the same seed must keep giving the
/// same run.
#[derive(Clone, Debug)]
pub struct Random {
    state: u64,
}

impl Random {
    pub fn new(seed: u32) -> Self {
        Self { state: seed.into() }
    }

    /// The numbers that follow after [`Self::state`].
    pub(crate) fn from_state(state: u64) -> Self {
        Self { state }
    }

    /// All that the next numbers depend on.
    pub(crate) fn state(&self) -> u64 {
        self.state
    }

    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// A number from 0 up to but not including 1, each equally likely.
    pub fn next_f64(&mut self) -> f64 {
        // An f64 holds 53 bits exactly.
        const STEPS: f64 = (1_u64 << 53) as f64;
        (self.next_u64() >> 11) as f64 / STEPS
    }

    /// A number around 0 with a standard deviation of 1, normally distributed
    /// and never beyond 6.
    ///
    /// It adds twelve numbers from [`Self::next_f64`], which comes close to a
    /// normal distribution. Unlike a logarithm, a sum is the same on every
    /// computer.
    pub fn next_normal(&mut self) -> f64 {
        (0..12).map(|_| self.next_f64()).sum::<f64>() - 6.0
    }
}
