//! How a part writes its state to JSON and reads it again.

use std::collections::VecDeque;

use chrono::NaiveDateTime;
use serde::Deserialize;
use serde_json::{Value as Json, json};

use crate::model::values::Value;
use crate::model::weather::RealWeather;

/// A part that has a state besides its sizes, for example a coil with the temperature of
/// its water. [`keep!`] writes this from a list of the fields that are its state.
pub(crate) trait Keep {
    fn save(&self) -> Json;

    /// Takes over what [`Self::save`] gave. `None` when something in it does not fit, for
    /// example because it is from a part that was built differently. That then stays as it
    /// is.
    fn restore(&mut self, saved: &Json) -> Option<()>;
}

/// A value that is all state, for example the temperature of a layer. [`stored!`] writes
/// this for a struct from the list of its fields.
pub(crate) trait Stored: Sized {
    fn store(&self) -> Json;

    fn read(json: &Json) -> Option<Self>;
}

/// `keep!(Coil: layers, brought, last)` says that these fields are the state of a coil.
/// Every other field must follow from the building or from these.
macro_rules! keep {
    ($type:ty: $($field:ident),*) => {
        impl $crate::model::moment::Keep for $type {
            #[allow(unused_mut, reason = "there may be no field")]
            fn save(&self) -> ::serde_json::Value {
                let mut saved = ::serde_json::Map::new();
                $(saved.insert(
                    stringify!($field).to_owned(),
                    $crate::model::moment::Stored::store(&self.$field),
                );)*
                saved.into()
            }

            #[allow(unused_variables, reason = "there may be no field")]
            fn restore(&mut self, saved: &::serde_json::Value) -> Option<()> {
                // All of them, before the first one is changed.
                $(let $field = $crate::model::moment::field(saved, stringify!($field))?;)*
                $(self.$field = $field;)*
                Some(())
            }
        }
    };
}

/// `stored!(Layer: first, second)` for a struct that has these fields and no others.
macro_rules! stored {
    ($type:ident: $($field:ident),+) => {
        impl $crate::model::moment::Stored for $type {
            fn store(&self) -> ::serde_json::Value {
                let mut stored = ::serde_json::Map::new();
                $(stored.insert(
                    stringify!($field).to_owned(),
                    $crate::model::moment::Stored::store(&self.$field),
                );)+
                stored.into()
            }

            fn read(json: &::serde_json::Value) -> Option<Self> {
                Some(Self {
                    $($field: $crate::model::moment::field(json, stringify!($field))?,)+
                })
            }
        }
    };
}

pub(crate) use {keep, stored};

/// One field of a state.
pub(crate) fn field<T: Stored>(json: &Json, name: &str) -> Option<T> {
    T::read(json.get(name)?)
}

/// JSON has no infinity. Some timers start there.
const INFINITY: &str = "infinity";

impl Stored for f64 {
    fn store(&self) -> Json {
        if *self == Self::INFINITY {
            return INFINITY.into();
        }
        debug_assert!(self.is_finite(), "{self} is not a state");
        json!(self)
    }

    fn read(json: &Json) -> Option<Self> {
        match json {
            Json::String(text) if text == INFINITY => Some(Self::INFINITY),
            _ => json.as_f64(),
        }
    }
}

/// What JSON has a way to write already.
macro_rules! stored_as_json {
    ($($type:ty),+) => {
        $(impl Stored for $type {
            fn store(&self) -> Json {
                json!(self)
            }

            fn read(json: &Json) -> Option<Self> {
                Self::deserialize(json).ok()
            }
        })+
    };
}

stored_as_json!(u64, NaiveDateTime, RealWeather);

impl Stored for bool {
    fn store(&self) -> Json {
        json!(self)
    }

    fn read(json: &Json) -> Option<Self> {
        json.as_bool()
    }
}

impl Stored for String {
    fn store(&self) -> Json {
        json!(self)
    }

    fn read(json: &Json) -> Option<Self> {
        Some(json.as_str()?.to_owned())
    }
}

impl Stored for Value {
    fn store(&self) -> Json {
        match self {
            Self::Switch(is_on) => is_on.store(),
            Self::Number(number) => number.store(),
        }
    }

    fn read(json: &Json) -> Option<Self> {
        let switch = bool::read(json).map(Self::Switch);
        switch.or_else(|| f64::read(json).map(Self::Number))
    }
}

impl<T: Stored> Stored for Option<T> {
    fn store(&self) -> Json {
        self.as_ref().map_or(Json::Null, T::store)
    }

    fn read(json: &Json) -> Option<Self> {
        match json {
            Json::Null => Some(None),
            _ => T::read(json).map(Some),
        }
    }
}

impl<T: Stored> Stored for Vec<T> {
    fn store(&self) -> Json {
        self.iter().map(T::store).collect()
    }

    fn read(json: &Json) -> Option<Self> {
        json.as_array()?.iter().map(T::read).collect()
    }
}

impl<T: Stored> Stored for VecDeque<T> {
    fn store(&self) -> Json {
        self.iter().map(T::store).collect()
    }

    fn read(json: &Json) -> Option<Self> {
        Vec::read(json).map(Self::from)
    }
}

impl<T: Stored, const N: usize> Stored for [T; N] {
    fn store(&self) -> Json {
        self.iter().map(T::store).collect()
    }

    fn read(json: &Json) -> Option<Self> {
        Vec::read(json)?.try_into().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, PartialEq)]
    struct Part {
        size: f64,
        temperatures: [f64; 3],
        since: f64,
        trip: Option<Trip>,
    }

    #[derive(Debug, PartialEq)]
    struct Trip {
        is_acknowledged: bool,
    }

    keep!(Part: temperatures, since, trip);
    stored!(Trip: is_acknowledged);

    /// Through text, as in a file.
    fn read_again(json: &Json) -> Json {
        serde_json::from_str(&json.to_string()).expect("JSON")
    }

    #[test]
    fn every_number_comes_back_to_the_last_bit() {
        let numbers = [
            0.0,
            -0.0,
            0.1 + 0.2,
            1.0 / 3.0,
            f64::MIN_POSITIVE,
            5e-324,
            f64::MAX,
            -21.000_000_000_000_004,
            150.0,
            f64::INFINITY,
        ];
        for number in numbers {
            let read = f64::read(&read_again(&number.store())).expect("a number");
            assert_eq!(read.to_bits(), number.to_bits(), "{number}");
        }
    }

    #[test]
    fn a_part_gets_its_state_back_but_keeps_its_size() {
        let old = Part {
            size: 1.0,
            temperatures: [20.0, 21.5, 23.0],
            since: f64::INFINITY,
            trip: Some(Trip {
                is_acknowledged: true,
            }),
        };
        let new = || Part {
            size: 2.0,
            temperatures: [20.0; 3],
            since: 0.0,
            trip: None,
        };
        let mut part = new();
        assert_eq!(part.restore(&read_again(&old.save())), Some(()));
        assert_eq!(part, Part { size: 2.0, ..old });

        // What does not fit changes nothing.
        let mut part = new();
        let mut saved = part.save();
        saved["since"] = json!(7);
        saved["temperatures"] = json!([1, 2]);
        assert_eq!(part.restore(&saved), None);
        assert_eq!(part, new());
    }
}
