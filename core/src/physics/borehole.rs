//! Boreholes that share their heat with the rock around them.
//!
//! A pump moves water down one leg of a pipe in each borehole and up the other. On its way it
//! gives heat to the rock, or takes heat from it. Water answers in minutes. Rock answers in
//! days near a borehole, and in years around a whole field:
//!
//! ```text
//! water ──[ pipe and filling ]──> wall of the borehole ──[ rock ]──> rock far away
//!            R, always the same      q/(2πk) · g(time)
//! ```
//!
//! **The rock** is a solid that conducts heat, and every metre of borehole gives it the same
//! heat `q`. `g(time)` says how warm the wall gets under a heat that stays as it is. It is the
//! finite line source: all heat comes from the axis of a borehole that ends at its bottom, with
//! the surface of the ground always as warm as the rock far away. The neighbours count too,
//! and `g` is the mean of all boreholes:
//!
//! - Claesson and Javed (2011), *An analytical method to calculate borehole fluid temperatures
//!   for time-scales from minutes to decades*, ASHRAE Transactions 117(2), 279–288.
//!
//! In the first hours the heat comes from the wall of a cylinder rather than from its axis.
//! The difference between the two, both without an end, is added:
//!
//! - Carslaw and Jaeger (1959), *Conduction of heat in solids*, 2nd edition, section 13.5.
//! - Li, Li, Chan and Lai (2014), *Full-scale temperature response function (G-function) for
//!   heat transfer by borehole ground heat exchangers from sub-hour to decades*, Applied Energy
//!   136, 197–205, which joins the two in this way.
//!
//! **Heat that changes** is a sum of such steps, one for each minute since the beginning.
//! Minutes of long ago count together, in [cells](CELLS) that get wider with their age:
//!
//! - Claesson and Javed (2012), *A load-aggregation method to calculate extraction temperatures
//!   of borehole heat exchangers*, ASHRAE Transactions 118(1), 530–539.
//!
//! Not included: water that flows through the rock, the summer and winter at its surface, and
//! the heat of the filling between the pipe and the wall. Every metre gives the same heat,
//! while in a real field the water sees the same wall everywhere. After some decades a large
//! field therefore gets a little too warm here: 8% for two rows of five after 80 years.

use std::f64::consts::{FRAC_PI_2, PI};

use super::balance::{HeatReport, Side};
use super::media::{WATER_HEAT_CAPACITY, Water};
use crate::clock::STEP;
use crate::model::moment::keep;

/// Pieces of the pipe, down and up again, each with one temperature.
const ELEMENTS: usize = 10;

/// The heat of this many steps counts together for the rock: one minute.
const STEPS_IN_PERIOD: u64 = 120;
/// After this many cells of one width come those of twice that. As in the paper of 2012.
const CELLS_OF_A_WIDTH: usize = 5;
/// So many widths, for 80 years. Heat of before that is forgotten.
const WIDTHS: usize = 23;
/// All heat that the rock remembers is in this many numbers.
const CELLS: usize = CELLS_OF_A_WIDTH * WIDTHS;

/// Rock, as far away as no borehole reaches.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rock {
    /// W/(m·K).
    pub conductivity: f64,
    /// Of one cubic metre, in J/(m³·K).
    pub heat_capacity: f64,
    /// Before anything was drilled, as a mean over the depth, in °C.
    pub temperature: f64,
}

impl Rock {
    /// How fast warmth spreads in it, in m²/s.
    fn diffusivity(&self) -> f64 {
        self.conductivity / self.heat_capacity
    }
}

/// Boreholes that stand upright in rows, all alike.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Field {
    /// How many there are.
    pub count: usize,
    /// How many rows they stand in.
    pub rows: usize,
    /// From one to the next, in a row and between rows, in m.
    pub spacing: f64,
    /// How much of each gives heat to the rock, in m.
    pub length: f64,
    /// How far below the ground that begins, in m. No heat leaves a dry borehole above it.
    pub top: f64,
    /// Of the borehole, in m.
    pub radius: f64,
}

impl Field {
    /// All metres of borehole that give heat.
    fn metres(&self) -> f64 {
        self.count as f64 * self.length
    }

    /// Each distance between two boreholes, squared, with how often it is there for each
    /// borehole on average. One is its own neighbour, as far away as its wall.
    fn distances(&self) -> Vec<(f64, f64)> {
        let at = |index: usize| (index / self.rows, index % self.rows);
        // In steps of the spacing, so that equal ones are found.
        let mut counts: Vec<(usize, usize)> = Vec::new();
        for one in 0..self.count {
            for other in 0..one {
                let ((a, b), (c, d)) = (at(one), at(other));
                let squared = a.abs_diff(c).pow(2) + b.abs_diff(d).pow(2);
                match counts.iter_mut().find(|it| it.0 == squared) {
                    Some(known) => known.1 += 2,
                    None => counts.push((squared, 2)),
                }
            }
        }
        let others = counts.into_iter().map(|(squared, count)| {
            let distance = squared as f64 * self.spacing.powi(2);
            (distance, count as f64 / self.count as f64)
        });
        std::iter::once((self.radius.powi(2), 1.0))
            .chain(others)
            .collect()
    }
}

/// How much warmer the walls of the boreholes are on average, after each of these times in s,
/// when every metre of them gives the rock the same heat all the time.
///
/// It has no unit: times the heat of one metre in W/m, divided by `2π` and the conductivity of
/// the rock, it is a temperature difference. The times must get longer.
pub fn step_response(field: &Field, rock: &Rock, times: &[f64]) -> Vec<f64> {
    /// So far apart are the places where the integral is taken, in the logarithm of `s`.
    const WIDTH: f64 = 0.04;

    let distances = field.distances();
    let (length, top) = (field.length, field.top);
    let integrand = |logarithm: f64| {
        let s = logarithm.exp();
        let along = 2.0 * overlap(length * s) + 2.0 * overlap((length + 2.0 * top) * s)
            - overlap(2.0 * (length + top) * s)
            - overlap(2.0 * top * s);
        let neighbours: f64 = distances
            .iter()
            .map(|(squared, count)| count * (-squared * s * s).exp())
            .sum();
        // Without an end, `along / (length * s)` would be 2. That source is taken away again
        // below, where the cylinder comes in its place.
        let line = 2.0 * (-field.radius.powi(2) * s * s).exp();
        0.5 * (neighbours * along / (length * s) - line)
    };
    // Warmth gets no closer than this to where it comes from, however short the time.
    let nearest = (6.0 / field.radius).ln();
    let cylinder = Cylinder::new();
    let (mut from, mut sum) = (nearest, 0.0);
    times
        .iter()
        .map(|time| {
            let spread = rock.diffusivity() * time;
            let to = (-0.5 * (4.0 * spread).ln()).min(from);
            let pieces = ((from - to) / WIDTH).ceil();
            if pieces > 0.0 {
                let width = (from - to) / pieces;
                for piece in 0..pieces as usize {
                    let at = to + piece as f64 * width;
                    // Simpson's rule
                    sum += width / 6.0
                        * (integrand(at)
                            + 4.0 * integrand(at + width / 2.0)
                            + integrand(at + width));
                }
                from = to;
            }
            sum + cylinder.response(spread / field.radius.powi(2))
        })
        .collect()
}

/// `∫ erf` from 0 to `x`, for how much of two lines each sees of the other.
fn overlap(x: f64) -> f64 {
    x * erf(x) - (1.0 - (-x * x).exp()) / PI.sqrt()
}

/// The error function for `x` of zero and more, to 1.5e-7: formula 7.1.26 in Abramowitz and
/// Stegun (1964), *Handbook of mathematical functions*.
fn erf(x: f64) -> f64 {
    let t = 1.0 / (1.0 + 0.327_591_1 * x);
    let terms = [
        0.254_829_592,
        -0.284_496_736,
        1.421_413_741,
        -1.453_152_027,
        1.061_405_429,
    ];
    let sum = terms.iter().rev().fold(0.0, |sum, it| (sum + it) * t);
    1.0 - sum * (-x * x).exp()
}

/// A cylinder without an end that gives heat from its wall: Carslaw and Jaeger, section 13.5,
/// at the wall itself.
struct Cylinder {
    /// The places `β²` where the integral is taken, each with its weight.
    weights: Vec<(f64, f64)>,
    /// What comes after the last of them, where the exponential is gone.
    rest: f64,
}

impl Cylinder {
    fn new() -> Self {
        const WIDTH: f64 = 0.05;
        const LOWEST: f64 = 1e-6;
        /// Enough for a minute in a borehole as wide as an arm is long.
        const HIGHEST: f64 = 200.0;
        let count = ((HIGHEST / LOWEST).ln() / WIDTH).ceil() as usize;
        let scale = 4.0 / (PI * PI);
        let weights = (0..=count)
            .map(|index| {
                let beta = LOWEST * (index as f64 * WIDTH).exp();
                let share = if index == 0 || index == count {
                    0.5
                } else {
                    1.0
                };
                let weight = share * WIDTH * scale / (beta * beta * bessel_squares(beta));
                (beta * beta, weight)
            })
            .collect();
        let last = LOWEST * (count as f64 * WIDTH).exp();
        Self {
            weights,
            rest: scale * FRAC_PI_2 / last,
        }
    }

    /// As [`step_response`], for a time as `time · diffusivity / radius²`.
    fn response(&self, time: f64) -> f64 {
        let sum: f64 = self
            .weights
            .iter()
            .map(|(squared, weight)| weight * -(-squared * time).exp_m1())
            .sum();
        sum + self.rest
    }
}

/// `J₁² + Y₁²`, of the Bessel functions of the first order: for small `x` from their power
/// series, and for large `x` as in formula 9.2.28 of Abramowitz and Stegun.
fn bessel_squares(x: f64) -> f64 {
    const EULER: f64 = 0.577_215_664_901_532_9;
    if x > 8.0 {
        let t = (2.0 * x).powi(-2);
        return 2.0 / (PI * x) * (1.0 + 1.5 * t - 5.625 * t * t);
    }
    let half = x / 2.0;
    let mut term = half;
    // The sums of 1/n up to k and up to k + 1
    let mut harmonics = (0.0, 1.0);
    let (mut first, mut second) = (0.0, 0.0);
    for k in 0_u32.. {
        first += term;
        second += term * (harmonics.0 + harmonics.1);
        let next = f64::from(k + 1);
        term *= -half * half / (next * (next + 1.0));
        harmonics = (harmonics.1, harmonics.1 + 1.0 / (next + 1.0));
        if term.abs() < 1e-16 {
            break;
        }
    }
    let y = 2.0 / PI * (half.ln() + EULER) * first - 2.0 / (PI * x) - second / PI;
    first * first + y * y
}

/// What a field of boreholes is built for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoreholeSize {
    pub field: Field,
    pub rock: Rock,
    /// From the water to the wall of a borehole, for one metre of it, in m·K/W. What one leg
    /// of the pipe gives the other is part of it, as in a measured one.
    pub resistance: f64,
    /// The water in all pipes, in kg.
    pub water_mass: f64,
}

/// A field of boreholes, with the temperatures of its water and all that the rock remembers.
#[derive(Clone, Debug)]
pub struct Boreholes {
    size: BoreholeSize,
    /// How much warmer the wall is for the heat in each cell, in K for each W/m.
    responses: Vec<f64>,
    /// Of the water, from where it enters to where it leaves, in °C.
    elements: [f64; ELEMENTS],
    /// The heat that the rock got, in W/m, as means over times that get longer. The first is
    /// the minute before this one.
    cells: Vec<f64>,
    /// What one metre gave the rock in this minute so far, in J/m, and how many steps of it
    /// have passed.
    given: f64,
    steps: u64,
    /// Of the wall, in °C.
    wall: f64,
    /// All heat that the rock got, in J.
    rock_heat: f64,
    /// The heat that came with new water since the last step, in J.
    brought: f64,
    last: Flows,
}

keep!(Boreholes: elements, cells, given, steps, wall, rock_heat);

/// The last step, in W.
#[derive(Clone, Copy, Debug, Default)]
struct Flows {
    water_in: f64,
    water_out: f64,
    to_rock: f64,
    brought: f64,
}

impl Boreholes {
    /// New boreholes, in which the water is as warm as the rock.
    pub fn new(size: BoreholeSize) -> Self {
        let BoreholeSize { field, rock, .. } = size;
        let period = (STEPS_IN_PERIOD as f64) * STEP.as_secs_f64();
        let ends: Vec<f64> = (0..CELLS)
            .scan(0.0, |end, cell| {
                *end += width(cell) * period;
                Some(*end)
            })
            .collect();
        let mut before = 0.0;
        let responses = step_response(&field, &rock, &ends)
            .into_iter()
            .map(|response| {
                let more = response - before;
                before = response;
                more / (2.0 * PI * rock.conductivity)
            })
            .collect();
        Self {
            size,
            responses,
            elements: [rock.temperature; ELEMENTS],
            cells: vec![0.0; CELLS - 1],
            given: 0.0,
            steps: 0,
            wall: rock.temperature,
            rock_heat: 0.0,
            brought: 0.0,
            last: Flows::default(),
        }
    }

    /// Takes the place of `old`, in rock that has had as much heat for each metre. More or
    /// less water brings heat or takes it away. The next report counts that as heat from
    /// outside the building.
    pub fn replace(&mut self, old: &Self) {
        self.elements = old.elements;
        self.cells.clone_from(&old.cells);
        self.given = old.given;
        self.steps = old.steps;
        self.wall = old.wall;
        self.rock_heat = old.rock_heat;
        self.last = old.last;
        self.brought = old.brought + (self.stored() - old.stored());
    }

    /// Of the rock at the walls of the boreholes, as their mean, in °C.
    pub fn rock_temperature(&self) -> f64 {
        self.wall
    }

    /// The heat that the rock got in the last step, in W. Below zero, the rock gave it.
    pub fn heat_to_rock(&self) -> f64 {
        self.last.to_rock
    }

    /// Of the water, from where it enters to where it leaves, in °C.
    pub fn water_temperatures(&self) -> &[f64] {
        &self.elements
    }

    /// Moves one step with the water that enters, and returns the temperature at which it
    /// leaves, in °C.
    ///
    /// The water and the wall at the end of the step are solved together from those before
    /// (implicit Euler), so heat adds up exactly.
    pub fn step(&mut self, entering: Water) -> f64 {
        let seconds = STEP.as_secs_f64();
        let metres = self.size.field.metres();
        let keep = self.element_heat_capacity() / seconds;
        let flow = entering.capacity_flow();
        let to_wall = metres / self.size.resistance / ELEMENTS as f64;
        // The wall at the end of this minute is `old + now * heat`, with the heat of this step.
        let old = self.size.rock.temperature + self.remembered();
        let now = self.responses[0] / metres;

        // Each element as `known + share * wall`, one after the other.
        let mut solved = [(0.0, 0.0); ELEMENTS];
        let (mut known, mut share) = (entering.temperature, 0.0);
        for (it, before) in solved.iter_mut().zip(self.elements) {
            let all = keep + flow + to_wall;
            known = (keep * before + flow * known) / all;
            share = (flow * share + to_wall) / all;
            *it = (known, share);
        }
        let (from_water, from_wall) = solved.iter().fold((0.0, 0.0), |(known, share), it| {
            (known + it.0, share + it.1)
        });
        let back = to_wall * (ELEMENTS as f64 - from_wall);
        self.wall = (old + now * to_wall * from_water) / (1.0 + now * back);
        for (element, (known, share)) in self.elements.iter_mut().zip(solved) {
            *element = known + share * self.wall;
        }

        let to_rock = to_wall * from_water - back * self.wall;
        self.rock_heat += to_rock * seconds;
        self.given += to_rock * seconds / metres;
        self.steps += 1;
        if self.steps == STEPS_IN_PERIOD {
            self.end_period();
        }
        let leaving = self.elements[ELEMENTS - 1];
        self.last = Flows {
            water_in: entering.heat(),
            water_out: flow * leaving,
            to_rock,
            brought: self.brought / seconds,
        };
        self.brought = 0.0;
        leaving
    }

    /// How much warmer the heat of all minutes before this one leaves the wall at the end of
    /// this one, in K.
    fn remembered(&self) -> f64 {
        let later = self.responses[1..].iter();
        later.zip(&self.cells).map(|(more, heat)| more * heat).sum()
    }

    /// Every cell passes on the share of its heat that gets too old for it.
    fn end_period(&mut self) {
        for cell in (1..self.cells.len()).rev() {
            let younger = self.cells[cell - 1];
            // The cells begin one minute ago, and the widths at the minute of now.
            self.cells[cell] += (younger - self.cells[cell]) / width(cell + 1);
        }
        self.cells[0] = self.given / (STEPS_IN_PERIOD as f64 * STEP.as_secs_f64());
        self.given = 0.0;
        self.steps = 0;
    }

    pub fn heat_report(&self, part: impl Into<String>) -> HeatReport {
        HeatReport::new(part, self.stored())
            .heat_in(Side::Part, self.last.water_in)
            .heat_out(Side::Part, self.last.water_out)
            .heat_in(Side::Outside, self.last.brought)
    }

    /// J/K.
    fn element_heat_capacity(&self) -> f64 {
        self.size.water_mass * WATER_HEAT_CAPACITY / ELEMENTS as f64
    }

    /// In the water, counted from 0 °C, and in the rock, counted from when it was drilled, in
    /// J.
    fn stored(&self) -> f64 {
        self.element_heat_capacity() * self.elements.iter().sum::<f64>() + self.rock_heat
    }
}

/// How many minutes are in a cell, where the first is the minute of now.
fn width(cell: usize) -> f64 {
    2.0_f64.powi((cell / CELLS_OF_A_WIDTH) as i32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physics::balance::{Balance, Balanced};

    const ROCK: Rock = Rock {
        conductivity: 3.5,
        heat_capacity: 2.2e6,
        temperature: 8.5,
    };
    const FIELD: Field = Field {
        count: 4,
        rows: 1,
        spacing: 7.0,
        length: 200.0,
        top: 4.0,
        radius: 0.0575,
    };
    const SIZE: BoreholeSize = BoreholeSize {
        field: FIELD,
        rock: ROCK,
        resistance: 0.1,
        water_mass: 1_600.0,
    };

    const HOUR: u32 = 7_200;

    fn water(flow: f64, temperature: f64) -> Water {
        Water { flow, temperature }
    }

    impl Balanced for Boreholes {
        fn heat_reports(&self) -> Vec<HeatReport> {
            // The water here comes from outside.
            let to_outside = HeatReport::new("boreholes", self.stored())
                .heat_in(Side::Outside, self.last.water_in)
                .heat_out(Side::Outside, self.last.water_out)
                .heat_in(Side::Outside, self.last.brought);
            vec![to_outside]
        }
    }

    /// Runs boreholes that get `power` in W all the time.
    fn run(boreholes: &mut Boreholes, power: f64, steps: u32) {
        let flow = 3.0;
        for _ in 0..steps {
            let back = boreholes.elements[ELEMENTS - 1];
            let entering = back + power / (flow * WATER_HEAT_CAPACITY);
            boreholes.step(water(flow, entering));
        }
    }

    #[test]
    fn the_bessel_functions_are_those_of_a_table() {
        // From SciPy 1.16, j1(x)**2 + y1(x)**2
        for (x, squares) in [
            (0.01, 4054.963_649_453),
            (1.0, 0.803_937_990_178),
            (5.0, 0.129_171_600_559),
            (7.9, 0.081_062_159_278),
            (8.1, 0.079_038_208_133),
            (30.0, 0.021_229_491_854),
        ] {
            let off = bessel_squares(x) / squares - 1.0;
            assert!(off.abs() < 2e-5, "{x}: {off}");
        }
    }

    #[test]
    fn a_cylinder_without_an_end_warms_as_the_integral_says() {
        // From SciPy 1.16, quad over formula 13.5 in Carslaw and Jaeger
        let cylinder = Cylinder::new();
        for (time, response) in [
            (0.1, 0.314_233_471),
            (1.0, 0.802_144_530),
            (10.0, 1.650_894_068),
            (100.0, 2.722_893_807),
            (1_000.0, 3.860_589_959),
            (10_000.0, 5.009_984_288),
        ] {
            let off = cylinder.response(time) / response - 1.0;
            assert!(off.abs() < 1e-3, "{time}: {off}");
        }
    }

    #[test]
    fn many_minutes_add_up_to_the_answer_for_a_heat_that_stays() {
        // With almost no water, all heat goes into the rock from the first minute.
        let water_mass = 10.0;
        let mut boreholes = Boreholes::new(BoreholeSize { water_mass, ..SIZE });
        let mut passed = 0;
        for hours in [6, 48, 24 * 20] {
            run(&mut boreholes, 20_000.0, (hours - passed) * HOUR);
            passed = hours;
            let heat = boreholes.rock_heat / f64::from(hours) / 3_600.0 / FIELD.metres();
            let time = f64::from(hours) * 3_600.0;
            let response = step_response(&FIELD, &ROCK, &[time])[0];
            let expected = heat * response / (2.0 * PI * ROCK.conductivity);
            let warmer = boreholes.rock_temperature() - ROCK.temperature;
            let off = warmer / expected - 1.0;
            assert!(off.abs() < 0.02, "{hours} h: {warmer} and {expected}");
        }
    }

    #[test]
    fn water_is_as_much_warmer_than_the_wall_as_the_resistance_says() {
        let mut boreholes = Boreholes::new(SIZE);
        run(&mut boreholes, 20_000.0, 6 * HOUR);
        let mean = boreholes.elements.iter().sum::<f64>() / ELEMENTS as f64;
        let expected = boreholes.heat_to_rock() / FIELD.metres() * SIZE.resistance;
        let warmer = mean - boreholes.rock_temperature();
        assert!((warmer / expected - 1.0).abs() < 1e-3, "{warmer}");
    }

    #[test]
    fn rock_that_gave_or_got_heat_comes_back_slowly() {
        let mut boreholes = Boreholes::new(SIZE);
        run(&mut boreholes, 30_000.0, 24 * HOUR);
        let warm = boreholes.rock_temperature();
        assert!(warm > ROCK.temperature + 1.0, "{warm}");
        for _ in 0..24 * HOUR {
            boreholes.step(water(0.0, 20.0));
        }
        let later = boreholes.rock_temperature();
        assert!(later < warm && later > ROCK.temperature + 0.1, "{later}");
    }

    #[test]
    fn heat_adds_up_also_when_other_boreholes_take_their_place() {
        let mut balance = Balance::default();
        let mut boreholes = Boreholes::new(SIZE);
        balance.record(&boreholes);
        for step in 0..3 * HOUR {
            if step == HOUR {
                let old = boreholes.clone();
                let field = Field { count: 6, ..FIELD };
                let water_mass = 2_400.0;
                boreholes = Boreholes::new(BoreholeSize {
                    field,
                    water_mass,
                    ..SIZE
                });
                boreholes.replace(&old);
            }
            let flow = if step % 3_000 < 2_000 { 2.0 } else { 0.0 };
            boreholes.step(water(flow, 20.0));
            balance.record(&boreholes);
        }
        let missing = balance.check(crate::physics::balance::TOLERANCE);
        assert!(missing.is_ok(), "{missing:?}");
    }
}
