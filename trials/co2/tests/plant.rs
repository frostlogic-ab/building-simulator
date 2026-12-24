//! What must be true of the plant at any time. The comparison with the store is a run of its own.

use bsim_core::physics::refrigerant::Refrigerant;
use co2_trial::plant::{HEATING_RETURN, Plant, carbon_dioxide};
use co2_trial::runs::{Outcome, Smoothness, run, swept};
use co2_trial::store::{Demand, HOURS, Heating, Year};

#[track_caller]
fn assert_is_right(outcome: &Outcome) {
    assert_eq!(outcome.problem, None);
    assert!(outcome.imbalance < 0.005, "{}", outcome.imbalance);
    assert!(outcome.largest_error < 0.01, "{}", outcome.largest_error);
}

/// Faster than in the trial itself, so that it does not take long.
#[test]
fn the_plant_follows_the_outdoor_temperature_up_and_down_without_a_jump() {
    let speed = 5.0;
    let mut smoothness = Smoothness::default();
    let demand = |hour| Demand::at(swept(hour, speed), 25_000.0);
    let look = |_: f64, plant: &Plant| smoothness.look(plant);
    let co2 = carbon_dioxide();
    let outcome = run(&co2, HEATING_RETURN, demand, 4.0, (0.0, 50.0 / speed), look);
    assert_is_right(&outcome);
    println!("{:?}", smoothness.largest);
    let [high, receiver, discharge, cooled, liquid, power] = smoothness.largest;
    // Bar, K and kW in half a second.
    assert!(high < 0.5 && receiver < 0.1);
    assert!(discharge < 0.5 && cooled < 0.5 && liquid < 0.5);
    assert!(power < 0.5);
    // It crossed the critical pressure both ways.
    assert!((0.1..0.9).contains(&outcome.above_critical));
}

#[test]
fn the_plant_does_what_the_store_asks_on_a_cold_day() {
    let co2 = carbon_dioxide();
    let demand = Demand::at(-10.0, 20_000.0);
    let outcome = run(&co2, HEATING_RETURN, |_| demand, 4.0, (0.0, 1.0), |_, _| {});
    assert_is_right(&outcome);
    let near = |found: f64, wanted: f64| (found / wanted - 1.0).abs() < 0.02;
    let flows = outcome.flows;
    assert!(near(flows.recovered, demand.heat), "{flows:?}");
    assert!(near(flows.to_boreholes, demand.boreholes), "{flows:?}");
    assert!(near(flows.chilled, demand.chilled), "{flows:?}");
    assert!(near(flows.frozen, demand.frozen), "{flows:?}");
}

/// The loads of figure 7, read at the ends of its lines.
#[test]
fn the_loads_are_those_of_the_paper() {
    let near = |found: f64, wanted: f64| (found / 1000.0 - wanted).abs() < 0.1;
    let cold = Demand::at(-20.0, 0.0);
    assert!(near(cold.chilled, 46.0) && near(cold.frozen, 20.0) && near(cold.heat, 80.0));
    let hot = Demand::at(35.0, 0.0);
    assert!(near(hot.chilled, 68.0) && near(hot.frozen, 20.0) && hot.heat == 0.0);
    let mild = [13.999, 14.001].map(|it| Demand::at(it, 0.0).heat);
    assert!((mild[0] - mild[1]).abs() < 50.0, "{mild:?}");
}

/// The paper gives the lowest and the highest outdoor temperature of its year, and the heat to
/// the boreholes.
#[test]
fn the_year_is_that_of_the_paper() {
    let year = Year::new(Heating::Season, true);
    let demands: Vec<_> = (0..HOURS).map(|it| year.demand(it as f64)).collect();
    let coldest = demands.iter().map(|it| it.outdoor).fold(f64::MAX, f64::min);
    let warmest = demands.iter().map(|it| it.outdoor).fold(f64::MIN, f64::max);
    assert_eq!((coldest, warmest), (-18.1, 28.6));
    let boreholes: f64 = demands.iter().map(|it| it.boreholes / 1e6).sum();
    assert!((boreholes - 248.0).abs() < 1.0, "{boreholes}");
}

/// The rule for low pressures and the one for high pressures meet.
#[test]
fn the_wanted_pressure_has_no_jump() {
    let co2: &Refrigerant = &carbon_dioxide();
    let pressures: Vec<_> = (0..=3500)
        .map(|it| Plant::floating_pressure(co2, f64::from(it) / 100.0))
        .collect();
    let steps = pressures.windows(2).map(|it| it[1] - it[0]);
    let (least, most) = steps.fold((f64::MAX, f64::MIN), |(least, most), it| {
        (least.min(it), most.max(it))
    });
    // Pa for a hundredth of a degree.
    assert!(least >= -1.0 && most < 5000.0, "{least} {most}");
}
