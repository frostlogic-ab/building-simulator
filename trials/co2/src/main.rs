//! Runs the trial. See `docs/trials/co2-trial.md`.

use std::process::ExitCode;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use bsim_core::physics::refrigerant::Refrigerant;
use co2_trial::plant::{Flows, HEATING_RETURN, Plant, carbon_dioxide};
use co2_trial::runs::{Outcome, Smoothness, run, swept};
use co2_trial::store::{
    Demand, HOURS, Heating, MEASURED_BOREHOLES, MEASURED_CHILLED, MEASURED_FROZEN, MEASURED_HEAT,
    Year,
};

const USAGE: &str = "\
co2-trial year [--every DAYS] [--heat-all-year] [--no-boreholes] [--return CELSIUS]
    the measured year, day by day, or only every so many days
co2-trial sweep
    the outdoor temperature from 10 to 35 °C and back, 2 K an hour
co2-trial speed
    the time for each step, on one thread
co2-trial at CELSIUS
    six hours at one outdoor temperature
co2-trial loads
    the plant alone, without heat recovery and boreholes, at fixed loads: the numbers that
    core/tests/co2_plant.rs compares the equipment with";

/// Each day starts with a plant at rest, which runs this many hours before anything counts.
const SETTLING: f64 = 4.0;

/// K/h.
const SWEEP: f64 = 2.0;

/// The largest difference from the measured store that passes. A proposal in the spec.
const ALLOWED: f64 = 0.10;

fn main() -> ExitCode {
    let arguments: Vec<_> = std::env::args().skip(1).collect();
    let arguments: Vec<_> = arguments.iter().map(String::as_str).collect();
    let co2 = carbon_dioxide();
    let is_right = match arguments.as_slice() {
        ["year", options @ ..] => match YearOptions::read(options) {
            Some(options) => year(&co2, options),
            None => false,
        },
        ["sweep"] => sweep(&co2),
        ["speed"] => speed(&co2),
        ["loads"] => loads(&co2),
        ["at", outdoor] => match outdoor.parse() {
            Ok(outdoor) => at(&co2, outdoor),
            Err(_) => false,
        },
        _ => {
            eprintln!("{USAGE}");
            false
        }
    };
    if is_right {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

struct YearOptions {
    every: usize,
    heating: Heating,
    has_boreholes: bool,
    heating_return: f64,
}

impl YearOptions {
    fn read(options: &[&str]) -> Option<Self> {
        let mut found = Self {
            every: 1,
            heating: Heating::Season,
            has_boreholes: true,
            heating_return: HEATING_RETURN,
        };
        let mut options = options.iter();
        while let Some(option) = options.next() {
            let is_right = match *option {
                "--heat-all-year" => {
                    found.heating = Heating::AllYear;
                    true
                }
                "--no-boreholes" => {
                    found.has_boreholes = false;
                    true
                }
                "--every" => options
                    .next()
                    .and_then(|it| it.parse().ok())
                    .filter(|it| *it >= 1)
                    .map(|it| found.every = it)
                    .is_some(),
                "--return" => options
                    .next()
                    .and_then(|it| it.parse().ok())
                    .map(|it| found.heating_return = it)
                    .is_some(),
                _ => false,
            };
            if !is_right {
                eprintln!("{option} is not right here\n{USAGE}");
                return None;
            }
        }
        Some(found)
    }
}

/// The year, as separate days so that they can run side by side on half of the processors.
fn year(co2: &Arc<Refrigerant>, options: YearOptions) -> bool {
    let start = Instant::now();
    let year = Year::new(options.heating, options.has_boreholes);
    let days: Vec<usize> = (0..HOURS / 24).step_by(options.every).collect();
    let next = AtomicUsize::new(0);
    let outcomes = Mutex::new(vec![Outcome::default(); days.len()]);
    let threads = std::thread::available_parallelism().map_or(1, |it| it.get().div_ceil(2));
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                while let Some(day) = days.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let hours = (24.0 * *day as f64, 24.0 * (*day + 1) as f64);
                    let outcome = run(
                        co2,
                        options.heating_return,
                        |hour| year.demand(hour),
                        SETTLING,
                        hours,
                        |_, _| {},
                    );
                    outcomes.lock().expect("no thread panics")[day / options.every] = outcome;
                }
            });
        }
    });
    let outcomes = outcomes.into_inner().expect("no thread panics");
    let mut is_right = true;
    for (day, outcome) in days.iter().zip(&outcomes) {
        if let Some(problem) = &outcome.problem {
            eprintln!("day {day}: {problem}");
            is_right = false;
        }
    }

    println!("Each line is for the days of a twelfth of the year from 15 April 2024 on, in MWh\n");
    println!("  part  chilled  frozen    heat  wanted  boreholes  wanted  outdoor air  cooling");
    let mut total = Outcome::default();
    let of_year = |watts: f64| watts * HOURS as f64 / 1e6;
    let line = |name: &str, it: &Outcome, share: f64| {
        let Flows {
            chilled,
            frozen,
            to_outdoors,
            ..
        } = it.flows;
        let numbers = [
            it.flows.chilled_power,
            it.flows.frozen_power,
            it.flows.recovered,
            it.wanted_heat,
            it.flows.to_boreholes,
            it.wanted_boreholes,
            to_outdoors,
            chilled + frozen,
        ];
        let [a, b, c, d, e, f, g, h] = numbers.map(|watts| of_year(watts) * share);
        println!("{name:>6} {a:8.1} {b:7.1} {c:7.1} {d:7.1} {e:10.1} {f:7.1} {g:12.1} {h:8.1}");
    };
    for month in 0..12 {
        let mut sum = Outcome::default();
        for (day, outcome) in days.iter().zip(&outcomes) {
            if day * 12 / 365 == month {
                sum.add(outcome, 1.0 / days.len() as f64);
            }
        }
        line(&(month + 1).to_string(), &sum, 1.0);
        total.add(&sum, 1.0);
    }
    line("year", &total, 1.0);

    let sample = if options.every == 1 {
        "all 365 days".to_owned()
    } else {
        format!("{} days, every {}th", days.len(), options.every)
    };
    println!("\nFrom {sample}. Compared with the measured store, in MWh a year:\n");
    let mut compare = |name: &str, found: f64, measured: f64, counts: bool| {
        let off = found / measured - 1.0;
        let passes = off.abs() <= ALLOWED;
        is_right &= passes || !counts;
        let verdict = match (counts, passes) {
            (false, _) => "",
            (true, true) => "within 10%",
            (true, false) => "MORE THAN 10% OFF",
        };
        println!(
            "  {name:<32} {found:6.1}  {measured:6.1}  {:+6.1}%  {verdict}",
            off * 100.0
        );
    };
    let flows = total.flows;
    let chilled = of_year(flows.chilled_power);
    let frozen = of_year(flows.frozen_power);
    compare("electricity, chilled", chilled, MEASURED_CHILLED, true);
    compare("electricity, frozen", frozen, MEASURED_FROZEN, true);
    let measured = MEASURED_CHILLED + MEASURED_FROZEN;
    compare("electricity, both", chilled + frozen, measured, true);
    let heat = of_year(flows.recovered);
    compare("recovered heat", heat, MEASURED_HEAT, true);
    let boreholes = of_year(flows.to_boreholes);
    compare(
        "to the boreholes (an input)",
        boreholes,
        MEASURED_BOREHOLES,
        false,
    );

    println!();
    print_work(&total);
    println!(
        "highest pressure {:.1} bar, above the critical one {:.0}% of the time",
        total.highest_pressure / 1e5,
        total.above_critical * 100.0
    );
    println!(
        "all days: energy in and out within {:.3}%; took {:.0} s on {threads} threads",
        total.imbalance * 100.0,
        start.elapsed().as_secs_f64()
    );
    is_right
}

fn print_work(outcome: &Outcome) {
    let steps = outcome.steps as f64;
    println!(
        "{:.0} µs for each step of 0.5 s, with {:.2} smaller steps in it, {:.4} of them refused; at most {} tries",
        outcome.time.as_secs_f64() / steps * 1e6,
        outcome.small_steps as f64 / steps,
        outcome.refused as f64 / steps,
        outcome.most_small_steps,
    );
}

/// With the heat outlet in use below 15 °C, and with 25 kW to the boreholes.
fn sweep(co2: &Arc<Refrigerant>) -> bool {
    let mut smoothness = Smoothness::default();
    let mut ways = [[(0.0, 0.0); 26]; 2];
    let demand = |hour| Demand::at(swept(hour, SWEEP), 25_000.0);
    let look = |hour: f64, plant: &Plant| {
        smoothness.look(plant);
        let degree = swept(hour, SWEEP).round();
        let way = usize::from(hour * SWEEP > 25.0);
        if (swept(hour, SWEEP) - degree).abs() < 1e-3 {
            let power = plant.flows.chilled_power + plant.flows.frozen_power;
            ways[way][degree as usize - 10] =
                (plant.state("discharge").pressure / 1e5, power / 1e3);
        }
    };
    let outcome = run(
        co2,
        HEATING_RETURN,
        demand,
        SETTLING,
        (0.0, 50.0 / SWEEP),
        look,
    );
    println!("outdoor   high pressure, bar    electricity, kW");
    println!("     °C      up      down          up    down");
    for (degree, (up, down)) in ways[0].iter().zip(&ways[1]).enumerate() {
        println!(
            "{:7} {:8.1} {:8.1}    {:8.1} {:7.1}",
            degree + 10,
            up.0,
            down.0,
            up.1,
            down.1
        );
    }
    println!("\nThe largest change in one step of 0.5 s:");
    for (name, largest) in Smoothness::NAMES.iter().zip(smoothness.largest) {
        println!("  {name:<42} {largest:.3}");
    }
    println!();
    print_work(&outcome);
    println!("energy in and out within {:.4}%", outcome.imbalance * 100.0);
    is_possible(&outcome)
}

fn is_possible(outcome: &Outcome) -> bool {
    match &outcome.problem {
        None => {
            println!("no impossible value");
            true
        }
        Some(problem) => {
            println!("{problem}");
            false
        }
    }
}

fn speed(co2: &Arc<Refrigerant>) -> bool {
    [-15.0, 0.0, 12.0, 24.0, 28.0].into_iter().all(|outdoor| {
        let demand = Demand::at(outdoor, 25_000.0);
        let outcome = run(co2, HEATING_RETURN, |_| demand, 1.0, (0.0, 1.0), |_, _| {});
        print!("{outdoor:5.0} °C: ");
        print_work(&outcome);
        is_possible(&outcome)
    })
}

/// The outdoor temperature in °C, and the share of the largest cooling, 130 and 25 kW.
const LOADS: [(f64, f64); 6] = [
    (5.0, 0.6),
    (15.0, 0.2),
    (15.0, 1.0),
    (24.0, 0.6),
    (30.0, 0.6),
    (30.0, 1.0),
];

fn loads(co2: &Arc<Refrigerant>) -> bool {
    println!("outdoor  load  high pressure, bar  electricity chilled, kW  frozen, kW");
    LOADS.into_iter().all(|(outdoor, share)| {
        let demand = Demand {
            outdoor,
            chilled: 130_000.0 * share,
            frozen: 25_000.0 * share,
            heat: 0.0,
            boreholes: 0.0,
        };
        let outcome = run(
            co2,
            HEATING_RETURN,
            |_| demand,
            SETTLING,
            (0.0, 0.5),
            |_, _| {},
        );
        print!(
            "{outdoor:4.0} °C {:4.0}% {:19.1} {:24.2} {:11.2}  ",
            share * 100.0,
            outcome.highest_pressure / 1e5,
            outcome.flows.chilled_power / 1e3,
            outcome.flows.frozen_power / 1e3,
        );
        is_possible(&outcome)
    })
}

fn at(co2: &Arc<Refrigerant>, outdoor: f64) -> bool {
    let demand = Demand::at(outdoor, 25_000.0);
    let mut next = 0.0;
    let look = |hour: f64, plant: &Plant| {
        if hour < next {
            return;
        }
        next += 0.5;
        let bar = |port: &str| plant.state(port).pressure / 1e5;
        let warm = |port: &str| plant.state(port).temperature;
        let Flows {
            chilled_power,
            frozen_power,
            recovered,
            to_outdoors,
            to_boreholes,
            chilled,
            frozen,
            ..
        } = plant.flows;
        let [a, b, c, d, e, f, g] = [
            chilled_power,
            frozen_power,
            recovered,
            to_outdoors,
            to_boreholes,
            chilled,
            frozen,
        ]
        .map(|it| it / 1e3);
        println!(
            "{hour:4.1} h | bar: high {:6.2}, receiver {:5.2}, suction {:5.2} and {:5.2} | °C: discharge {:5.1}, after recovery {:5.1}, cooler {:5.1}, boreholes {:5.1}, suction {:4.1} | cabinets {:4.1} {:5.1} °C | liquid {:.2} | kW: electricity {a:4.1} {b:3.1}, heat {c:4.1}, outdoors {d:5.1}, boreholes {e:4.1}, cooling {f:4.1} {g:4.1}",
            bar("discharge"),
            plant.receiver().pressure / 1e5,
            bar("suction"),
            bar("lt-suction"),
            warm("discharge"),
            warm("recovered"),
            warm("cooled"),
            warm("subcooled"),
            warm("suction"),
            plant.chilled_air,
            plant.frozen_air,
            plant.liquid_level(),
        );
    };
    let outcome = run(co2, HEATING_RETURN, |_| demand, 0.0, (0.0, 6.0), look);
    is_possible(&outcome)
}
