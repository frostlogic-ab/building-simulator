//! Two streams that pass each other in opposite directions, with mass between
//! them. The wheel and the coil are both built on this.
//!
//! The exchanger is cut into layers across the streams. Each layer has two
//! stores of heat, one that the first stream passes and one that the second
//! passes, and heat flows between the two:
//!
//! ```text
//!  first stream  ->  [ first ] [ first ] [ first ]  ->
//!                        |         |         |
//!                <-  [second ] [second ] [second ]  <-  second stream
//! ```
//!
//! In each layer a stream follows the efficiency method: it covers a fixed share
//! of the way from its own temperature to that of the store.

use crate::model::moment::stored;

/// The temperatures of the two stores in one layer, in °C.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layer {
    pub first: f64,
    pub second: f64,
}

stored!(Layer: first, second);

/// A stream where it enters the exchanger.
#[derive(Clone, Copy, Debug)]
pub struct Stream {
    /// W/K.
    pub capacity_flow: f64,
    /// °C.
    pub temperature: f64,
    /// The efficiency of one layer: the share of the way to the temperature of
    /// the store that the stream covers, from 0 to 1.
    pub efficiency: f64,
}

/// What does not depend on the streams, for one layer.
#[derive(Clone, Copy, Debug)]
pub struct Body {
    /// Between the two stores, in W/K.
    pub conductance: f64,
    /// The heat capacity of each store, in J/K. Without any, the layers go
    /// straight to their final temperatures.
    pub first_capacity: f64,
    pub second_capacity: f64,
}

/// The efficiency of one layer, when `conductance` W/K lie between a store and
/// a stream of `capacity_flow` W/K. Air that stands still takes the temperature
/// of the store.
pub fn efficiency(conductance: f64, capacity_flow: f64) -> f64 {
    if capacity_flow == 0.0 {
        1.0
    } else {
        -(-conductance / capacity_flow).exp_m1()
    }
}

/// A value that depends on the temperature of the second stream where it enters
/// the layer, which is not known yet: `fixed + share * temperature`.
#[derive(Clone, Copy, Default)]
struct Open {
    fixed: f64,
    share: f64,
}

impl Open {
    fn at(self, temperature: f64) -> f64 {
        self.fixed + self.share * temperature
    }
}

/// Moves the layers by `seconds`, and returns the temperatures at which the first
/// and the second stream leave.
///
/// All temperatures are those at the end of that time, solved together. This is
/// stable for any flow and any mass, and no heat is lost or made.
pub fn step<const N: usize>(
    layers: &mut [Layer; N],
    seconds: f64,
    body: Body,
    first: Stream,
    second: Stream,
) -> (f64, f64) {
    let (keep_1, keep_2) = (
        body.first_capacity / seconds,
        body.second_capacity / seconds,
    );
    let (give_1, give_2) = (
        first.capacity_flow * first.efficiency,
        second.capacity_flow * second.efficiency,
    );
    let between = body.conductance;
    let diagonal_1 = keep_1 + give_1 + between;
    let diagonal_2 = keep_2 + give_2 + between;

    // Along the first stream, with the second still open.
    let mut stream = Open {
        fixed: first.temperature,
        share: 0.0,
    };
    let mut open = [(Open::default(), Open::default()); N];
    for (layer, open) in layers.iter().zip(&mut open) {
        // `stream` depends on the second stream where it leaves this layer.
        // Written with where it enters, that adds a link to the second store.
        let passed = stream.share * (1.0 - second.efficiency);
        let link = between + give_1 * stream.share * second.efficiency;
        let determinant = diagonal_1 * diagonal_2 - link * between;
        let solve = |right_1: f64, right_2: f64| {
            (
                (right_1 * diagonal_2 + link * right_2) / determinant,
                (right_2 * diagonal_1 + between * right_1) / determinant,
            )
        };
        let (first_fixed, second_fixed) = solve(
            keep_1 * layer.first + give_1 * stream.fixed,
            keep_2 * layer.second,
        );
        let (first_share, second_share) = solve(give_1 * passed, give_2);
        let store_1 = Open {
            fixed: first_fixed,
            share: first_share,
        };
        let store_2 = Open {
            fixed: second_fixed,
            share: second_share,
        };
        let entering = Open {
            fixed: stream.fixed + stream.share * second.efficiency * store_2.fixed,
            share: passed + stream.share * second.efficiency * store_2.share,
        };
        let mix = |stream: f64, store: f64| stream + first.efficiency * (store - stream);
        stream = Open {
            fixed: mix(entering.fixed, store_1.fixed),
            share: mix(entering.share, store_1.share),
        };
        *open = (store_1, store_2);
    }

    // Back along the second stream, which is now known.
    let first_out = stream.at(second.temperature);
    let mut temperature = second.temperature;
    for (layer, (store_1, store_2)) in layers.iter_mut().zip(open).rev() {
        layer.first = store_1.at(temperature);
        layer.second = store_2.at(temperature);
        temperature += second.efficiency * (layer.second - temperature);
    }
    (first_out, temperature)
}
