//! Doors to the outdoors that open by themselves for everyone who passes, and the outdoor air
//! that they let in.
//!
//! - **How often they are open.** People come by chance. The time from one to the next follows an
//!   exponential distribution, as for all who come independently of each other. The doors stay open
//!   for so long after each, so people who come right after each other share one opening. With more
//!   of them, the doors are open for more of the time, but never for more than all of it.
//! - **How much air passes.** Wind and the difference in temperature drive it, by the equation of
//!   de Gids and Phaff (1982) for an opening in one wall, which they found from measurements at 33
//!   buildings:
//!
//!   ```text
//!   flow = area / 2 · √(0.001 · wind² + 0.0035 · height · difference + 0.01)
//!   ```
//!
//!   The last number is turbulence: some air passes also in calm weather without any difference.
//!   Against measurements it is off by about 30% on average. The equation and its error were read
//!   in articles that quote them, not in the report itself.
//! - **As much air leaves as comes in.** The ventilation of the building brings as much air as it
//!   takes away here, so it neither presses air out through the doors nor sucks any in.
//! - **An air curtain** blows air down across the doors and holds some of it back.
//!
//! Not included: that the wind comes from a direction, the vestibule of a second pair of doors,
//! that the doors need some time to open and to shut, and that they stand still without power.

use crate::clock::STEP;
use crate::model::moment::keep;

use super::media::AIR_DENSITY;

/// The numbers of the equation above: for wind in (m/s)², for height times temperature in m·K,
/// and for turbulence.
const WIND: f64 = 0.001;
const STACK: f64 = 0.0035;
const TURBULENCE: f64 = 0.01;

/// What the doors are built for, and how they are used.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EntranceSize {
    /// Of the opening when they are open, in m.
    pub width: f64,
    pub height: f64,
    /// How often each person in the building passes them, for each hour that they are there. Who
    /// stays for half an hour comes in once and goes out once, so that is 4.
    pub uses_per_hour: f64,
    /// For how long they are open for each of them, in s.
    pub time: f64,
}

/// What is on both sides of the doors.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sides {
    /// In °C.
    pub room: f64,
    pub outdoor: f64,
    /// Outdoors, in m/s.
    pub wind: f64,
}

/// The doors of an entrance.
#[derive(Clone, Debug)]
pub struct Entrance {
    size: EntranceSize,
    /// Someone holds them open.
    is_held_open: bool,
    /// The share of the air that a curtain holds back now.
    held_back: f64,

    // The state.
    /// How many people have passed so far. It decides when the next one comes.
    passed: f64,
    /// How many more people there would have to be for the next one to come.
    until_next: f64,
    /// For how long the doors stay open, in s.
    left: f64,

    // The last step.
    is_open: bool,
    flow: f64,
}

keep!(Entrance: passed, until_next, left);

impl Entrance {
    /// Doors that are shut.
    pub fn new(size: EntranceSize) -> Self {
        Self {
            size,
            is_held_open: false,
            held_back: 0.0,
            passed: 0.0,
            until_next: gap(0.0),
            left: 0.0,
            is_open: false,
            flow: 0.0,
        }
    }

    /// Takes the place of `old`. Who is in the doors there goes on.
    pub fn replace(&mut self, old: &Self) {
        self.passed = old.passed;
        self.until_next = old.until_next;
        self.left = old.left.min(self.size.time);
        self.is_open = old.is_open;
        self.flow = old.flow;
    }

    /// Lets them stand open, or leaves them to the people again.
    pub fn hold_open(&mut self, is_held_open: bool) {
        self.is_held_open = is_held_open;
    }

    /// Says how much of the air a curtain holds back from now on, from 0 to 1.
    pub fn hold_back(&mut self, share: f64) {
        self.held_back = share.clamp(0.0, 1.0);
    }

    /// Whether they were open in the last step.
    pub fn is_open(&self) -> bool {
        self.is_open
    }

    /// The air that passed in each direction in the last step, in kg/s.
    pub fn flow(&self) -> f64 {
        self.flow
    }

    /// How many people have passed so far.
    pub fn passed(&self) -> f64 {
        self.passed
    }

    /// Goes on for one step, in which `people` in the building use these doors. Returns the air
    /// that passes in each direction, in kg/s.
    pub fn step(&mut self, people: f64, sides: Sides) -> f64 {
        let seconds = STEP.as_secs_f64();
        self.left = (self.left - seconds).max(0.0);
        self.until_next -= people * self.size.uses_per_hour * seconds / 3600.0;
        while self.until_next <= 0.0 {
            self.passed += 1.0;
            self.until_next += gap(self.passed);
            self.left = self.size.time;
        }
        self.is_open = self.is_held_open || self.left > 0.0;
        self.flow = if self.is_open {
            (1.0 - self.held_back) * self.through(sides)
        } else {
            0.0
        };
        self.flow
    }

    /// The air that passes the open doors without a curtain, in kg/s.
    fn through(&self, sides: Sides) -> f64 {
        let Sides {
            room,
            outdoor,
            wind,
        } = sides;
        let EntranceSize { width, height, .. } = self.size;
        let stack = STACK * height * (room - outdoor).abs();
        let speed = (WIND * wind * wind + stack + TURBULENCE).sqrt();
        AIR_DENSITY * width * height / 2.0 * speed
    }
}

/// How long it takes from person number `passed` to the next one, compared with the mean.
///
/// It is exponentially distributed. The places in that distribution come from the golden ratio,
/// which spreads them evenly, so that a run needs no random numbers and even one hour has the
/// right mean.
fn gap(passed: f64) -> f64 {
    const GOLDEN: f64 = 0.618_033_988_749_894_9;
    let place = ((passed + 0.5) * GOLDEN).fract();
    -(1.0 - place).ln()
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOORS: EntranceSize = EntranceSize {
        width: 2.0,
        height: 2.2,
        uses_per_hour: 4.0,
        time: 8.0,
    };
    const WINTER: Sides = Sides {
        room: 20.0,
        outdoor: -10.0,
        wind: 4.0,
    };

    /// The share of `hours` in which the doors are open, and how many people pass in an hour.
    fn open_share(people: f64, hours: u32) -> (f64, f64) {
        let mut doors = Entrance::new(DOORS);
        let steps = 7200 * hours;
        let open = (0..steps).filter(|_| doors.step(people, WINTER) > 0.0);
        let share = open.count() as f64 / f64::from(steps);
        (share, doors.passed() / f64::from(hours))
    }

    /// The share of the time that is within so long after someone who comes by chance.
    #[test]
    fn doors_are_open_as_long_as_for_people_who_come_by_chance() {
        for people in [5.0, 25.0, 50.0, 100.0] {
            let passes = people * DOORS.uses_per_hour;
            let expected = 1.0 - (-passes * DOORS.time / 3600.0).exp();
            let (share, passed) = open_share(people, 20);
            println!("{passes} people/h: open for {share:.3}, {expected:.3} expected");
            assert!((passed - passes).abs() < 0.02 * passes, "{passed} people/h");
            assert!((share - expected).abs() < 0.02, "{share} of the time");
        }
        assert_eq!(open_share(0.0, 1), (0.0, 0.0));
    }

    /// By hand for 30 K and 4 m/s: 2.2 m² · √(0.016 + 0.231 + 0.01) = 1.115 m³/s.
    #[test]
    fn wind_and_cold_bring_more_air() {
        let mut doors = Entrance::new(DOORS);
        doors.hold_open(true);
        let flow = doors.step(0.0, WINTER);
        assert!((flow / AIR_DENSITY - 1.115).abs() < 0.001, "{flow} kg/s");
        let calm = doors.step(
            0.0,
            Sides {
                wind: 0.0,
                ..WINTER
            },
        );
        let mild = Sides {
            outdoor: 20.0,
            ..WINTER
        };
        assert!(calm < flow && doors.step(0.0, mild) < calm);
        doors.hold_back(0.75);
        let held = doors.step(0.0, WINTER);
        assert!((held - 0.25 * flow).abs() < 1e-12);
    }
}
