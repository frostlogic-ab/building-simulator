//! Display cabinets: goods that warm slowly, doors and open fronts, frost and defrost, and the
//! cooling that they need.
//!
//! The coil has a refrigerant that always evaporates at the same temperature. The controller
//! here is a simple one: a thermostat for the air, and defrosts by the clock.
//!
//! To see the numbers:
//!
//! ```text
//! cargo test -p bsim-core --test cabinet -- --nocapture
//! ```

use std::time::Duration;

use bsim_core::clock::{STEP, steps_in};
use bsim_core::physics::air_content::Content;
use bsim_core::physics::balance::{Balance, Balanced, HeatReport, Side, TOLERANCE};
use bsim_core::physics::cabinet::{
    Aisle, Cabinet, CabinetSize, CoilSize, Cooling, Defrost, Exchange, Front,
};
use bsim_core::physics::goods::{GoodsKind, GoodsSize};
use bsim_core::physics::media::{AIR_DENSITY, AIR_HEAT_CAPACITY};
use bsim_core::physics::powered::PoweredBy;
use bsim_core::physics::tap::TapUse;

const HOUR: Duration = Duration::from_secs(3600);
const DAY: Duration = Duration::from_secs(24 * 3600);

/// The drinks cabinet of the design, MC-3: 3.75 m, with 7 kW of cooling. The other chilled
/// cabinets there are the same with doors.
const CHILLED: CabinetSize = CabinetSize {
    length: 3.75,
    height: 2.0,
    depth: 0.9,
    front_height: 1.5,
    walls: 0.45,
    glass: 2.0,
    air: 3.0,
    metal: 200.0,
    air_flow: 0.9,
    fans: 115.0,
    lighting: 100.0,
    door_heating: 150.0,
    coil: CoilSize {
        air_conductance: 1200.0,
        refrigerant_conductance: 4000.0,
        metal: 40.0,
        fin_spacing: 0.006,
    },
    defrost: Defrost::Rest,
    goods: GoodsKind::DairyAndColdCuts,
    goods_size: GoodsSize {
        mass: 800.0,
        water: 0.8,
        conductance: 200.0,
    },
};

/// A tall freezer with doors that keep more heat out, and an electric defrost.
const FREEZER: CabinetSize = CabinetSize {
    walls: 0.35,
    glass: 1.6,
    door_heating: 300.0,
    air_flow: 0.6,
    coil: CoilSize {
        air_conductance: 400.0,
        refrigerant_conductance: 1200.0,
        metal: 30.0,
        fin_spacing: 0.008,
    },
    defrost: Defrost::Electric(2000.0),
    goods: GoodsKind::Frozen,
    goods_size: GoodsSize {
        mass: 800.0,
        water: 0.7,
        conductance: 200.0,
    },
    ..CHILLED
};

/// Each customer in the aisle opens one of its doors four times in an hour. It stays open for
/// 12 s, the mean in the store of Fricke and Becker (see below).
const DOORS: Front = Front::Doors(TapUse {
    number: 5,
    uses_per_hour: 4.0,
    time: 12.0,
});

/// Then each door is opened ten times in an hour, as in the test of ISO 23953.
const CUSTOMERS: f64 = 12.5;

/// For the freezer: each door is opened about once in an hour, as T. Månsson and others saw in
/// a store ("Analysis of door openings of refrigerated display cabinets in an operational
/// supermarket", Journal of Building Engineering 26, 2019, 100899).
const FREEZER_CUSTOMERS: f64 = 1.25;

const OPEN: Front = Front::Open {
    has_night_blind: true,
};

fn aisle(temperature: f64, humidity: f64) -> Aisle {
    Aisle {
        temperature,
        content: Content::outdoors(temperature, humidity),
    }
}

/// The air right in front of a cabinet, which mixes with that of the store and gets as cold
/// as the cabinet makes it.
struct ColdAisle {
    store: Aisle,
    now: Aisle,
}

impl ColdAisle {
    /// As long as the cabinet, 3 m wide and 3 m high, in m³.
    const VOLUME: f64 = 34.0;
    /// What goes round between it and the store, in kg/s. In the design, 3160 W/K hold between
    /// the cold aisle and the rooms around it, and it has five cabinets.
    const MIXES: f64 = 3160.0 / 5.0 / AIR_HEAT_CAPACITY;

    fn new(store: Aisle) -> Self {
        Self { store, now: store }
    }

    /// The heat and the water that came from the store in this step, in W and kg/s.
    fn step(&mut self, taken: Exchange) -> (f64, f64) {
        let mass = Self::VOLUME * AIR_DENSITY;
        let seconds = STEP.as_secs_f64();
        let heat =
            Self::MIXES * AIR_HEAT_CAPACITY * (self.store.temperature - self.now.temperature);
        let water = Self::MIXES * (self.store.content.water - self.now.content.water);
        self.now.temperature += (heat - taken.heat) * seconds / (mass * AIR_HEAT_CAPACITY);
        self.now.content.water += (water - taken.water) * seconds / mass;
        (heat, water)
    }

    fn stored(&self) -> f64 {
        Self::VOLUME * AIR_DENSITY * AIR_HEAT_CAPACITY * self.now.temperature
    }

    fn water(&self) -> f64 {
        Self::VOLUME * AIR_DENSITY * self.now.content.water
    }
}

/// How a cabinet is run.
#[derive(Clone, Copy)]
struct Control {
    evaporates_at: f64,
    /// The valve is shut at this temperature of the air, in °C, and fully open at `BAND` more.
    setpoint: f64,
    /// A defrost starts this often.
    defrost_every: Duration,
    /// It ends when all of the coil is this warm, in °C.
    defrost_until: f64,
}

/// In K.
const BAND: f64 = 2.0;

/// For the chilled cabinet.
const CHILLING: Control = Control {
    evaporates_at: -8.0,
    setpoint: 2.0,
    defrost_every: Duration::from_secs(6 * 3600),
    defrost_until: 2.0,
};

const FREEZING: Control = Control {
    evaporates_at: -32.0,
    setpoint: -23.0,
    defrost_every: Duration::from_secs(12 * 3600),
    defrost_until: 8.0,
};

/// A cabinet at work, with everything that its balances need around it.
struct Run {
    cabinet: Cabinet,
    control: Control,
    aisle: ColdAisle,
    /// In W and kg/s, in the last step.
    from_store: (f64, f64),
    customers: f64,
    has_cooling: bool,
    is_room_large: bool,
    /// Since the last defrost started.
    steps: u64,
    /// The one that goes on now.
    defrost: Option<Thawed>,
    /// Those that have ended since the last [`Self::count_anew`].
    defrosts: Vec<Thawed>,
    /// Added up since the last [`Self::count_anew`], in J, kg and s.
    cooled: f64,
    water: f64,
    aisle_warmth: f64,
    time: f64,
}

/// A defrost.
#[derive(Clone, Copy, Debug)]
struct Thawed {
    /// kg, when it started.
    frost: f64,
    left: f64,
    minutes: f64,
    /// The warmest that the goods were in it, in °C.
    goods: f64,
}

impl Run {
    fn new(size: CabinetSize, front: Front, control: Control, store: Aisle) -> Self {
        Self {
            cabinet: Cabinet::new(size, front, control.setpoint + BAND / 2.0),
            control,
            aisle: ColdAisle::new(store),
            from_store: (0.0, 0.0),
            customers: 0.0,
            has_cooling: true,
            is_room_large: false,
            steps: 0,
            defrost: None,
            defrosts: Vec::new(),
            cooled: 0.0,
            water: 0.0,
            aisle_warmth: 0.0,
            time: 0.0,
        }
    }

    fn step(&mut self) {
        let Control {
            evaporates_at,
            setpoint,
            defrost_every,
            defrost_until,
        } = self.control;
        self.steps += 1;
        if self.has_cooling && self.defrost.is_none() && self.steps >= steps_in(defrost_every) {
            self.steps = 0;
            self.defrost = Some(Thawed {
                frost: self.cabinet.frost().mass(),
                left: 0.0,
                minutes: 0.0,
                goods: f64::NEG_INFINITY,
            });
        }
        if let Some(defrost) = &mut self.defrost {
            defrost.goods = defrost.goods.max(self.cabinet.warmest_goods());
            if self.cabinet.coldest_metal() >= defrost_until {
                defrost.minutes = self.steps as f64 * STEP.as_secs_f64() / 60.0;
                defrost.left = self.cabinet.frost().mass();
                self.defrosts.extend(self.defrost.take());
            }
        }
        let air = self.cabinet.air_temperature();
        let cooling = Cooling {
            evaporates_at,
            filled: ((air - setpoint) / BAND).clamp(0.0, 1.0),
        };
        self.cabinet
            .set_cooling(self.has_cooling.then_some(cooling));
        self.cabinet.set_defrosting(self.defrost.is_some());

        self.cabinet.step(self.aisle.now, self.customers);
        let taken = self.cabinet.exchange();
        if !self.is_room_large {
            self.from_store = self.aisle.step(taken);
        }
        let seconds = STEP.as_secs_f64();
        self.cooled += self.cabinet.heat_to_refrigerant() * seconds;
        self.water += taken.water * seconds;
        self.aisle_warmth += self.aisle.now.temperature * seconds;
        self.time += seconds;
    }

    /// In air that the cabinet cannot cool, as in the room of a test.
    fn in_a_large_room(mut self) -> Self {
        self.is_room_large = true;
        self
    }

    fn run(&mut self, time: Duration) {
        for _ in 0..steps_in(time) {
            self.step();
        }
    }

    fn count_anew(&mut self) {
        (self.cooled, self.water, self.aisle_warmth, self.time) = (0.0, 0.0, 0.0, 0.0);
        self.defrosts.clear();
    }

    /// The mean of a day in W, after half a day of the same.
    fn day(&mut self) -> f64 {
        self.run(DAY / 2);
        self.count_anew();
        self.run(DAY);
        self.cooling_need()
    }

    /// The mean since [`Self::count_anew`], in W.
    fn cooling_need(&self) -> f64 {
        self.cooled / self.time
    }

    /// The same of the aisle, in °C.
    fn aisle_temperature(&self) -> f64 {
        self.aisle_warmth / self.time
    }

    /// The minutes from now until the air and the goods are warmer than the goods may be.
    fn minutes_to_limit(&mut self) -> (f64, f64) {
        let limit = self.cabinet.limits().at_most;
        let mut air = None;
        for step in 0..steps_in(3 * DAY) {
            self.step();
            let minutes = step as f64 * STEP.as_secs_f64() / 60.0;
            if self.cabinet.air_temperature() > limit {
                air.get_or_insert(minutes);
            }
            if self.cabinet.warmest_goods() > limit {
                return (air.expect("the air warms the goods"), minutes);
            }
        }
        panic!("the goods stay cold");
    }
}

impl Balanced for Run {
    /// Those of the cabinet, of the aisle, and of a plant that sends all heat outside.
    fn heat_reports(&self) -> Vec<HeatReport> {
        let taken = self.cabinet.exchange().heat;
        let cooled = self.cabinet.heat_to_refrigerant();
        let mut reports = self.cabinet.heat_reports("cabinet-1");
        reports.push(
            HeatReport::new("aisle", self.aisle.stored())
                .heat_in(Side::Outside, self.from_store.0)
                .heat_out(Side::Part, taken),
        );
        reports.push(
            HeatReport::new("plant", 0.0)
                .heat_in(Side::Part, cooled)
                .heat_out(Side::Outside, cooled),
        );
        reports
    }
}

/// Criterion: with the cooling off, the air passes the limit long before the goods do.
///
/// | | Limit | Air | Goods |
/// |---|---|---|---|
/// | Dairy, the refrigerant stops and the fans go on | +8 °C | 3 h 17 min | 7 h 44 min |
/// | Dairy, the power is off | +8 °C | 21 min | 9 h 58 min |
/// | Frozen, the power is off | −18 °C | 12 min | 3 h 21 min |
///
/// While the fans go on, the goods keep the air cold. Without them the air stands still, and
/// follows the warm aisle instead. The goods then last longer, also because nothing in the
/// cabinet gives off heat any more. The goods count by their outside.
#[test]
fn with_the_cooling_off_the_air_passes_the_limit_long_before_the_goods() {
    let dairy = (CHILLED, CHILLING, CUSTOMERS);
    let frozen = (FREEZER, FREEZING, FREEZER_CUSTOMERS);
    for (what, (size, control, customers), has_power, expected) in [
        ("dairy, no refrigerant", dairy, true, (196.0, 462.0)),
        ("dairy, no power", dairy, false, (21.0, 596.0)),
        ("frozen, no power", frozen, false, (12.0, 201.0)),
    ] {
        let mut run = Run::new(size, DOORS, control, aisle(20.0, 0.5));
        run.customers = customers;
        // Until half an hour after the first defrost of the chilled cabinet.
        run.run(7 * HOUR);
        run.has_cooling = false;
        run.cabinet
            .set_powered_by(PoweredBy::Network { is_on: has_power });
        let (air, goods) = run.minutes_to_limit();
        println!("{what}: the air passes the limit after {air:.0} min, the goods after {goods:.0}");
        assert!(goods > 2.0 * air, "{what}");
        for (found, expected) in [(air, expected.0), (goods, expected.1)] {
            let off = f64::abs(found - expected);
            assert!(off < 0.1 * expected + 2.0, "{what}: {found:.0} min");
        }
    }
}

/// Criterion: humid store air gives more frost and a longer defrost than dry air.
#[test]
fn humid_air_gives_more_frost_and_a_longer_defrost() {
    for (what, size, front, control, customers) in [
        ("chilled with doors", CHILLED, DOORS, CHILLING, CUSTOMERS),
        ("chilled and open", CHILLED, OPEN, CHILLING, CUSTOMERS),
        ("frozen", FREEZER, DOORS, FREEZING, FREEZER_CUSTOMERS),
    ] {
        let [dry, humid] = [0.3, 0.6].map(|humidity| {
            let mut run = Run::new(size, front, control, aisle(20.0, humidity));
            run.customers = customers;
            run.day();
            let defrost = *run.defrosts.last().expect("a defrost");
            println!(
                "{what}, {:.0}%: {defrost:.2?}, {:.1} kg in a day, {:.0} W",
                humidity * 100.0,
                run.water,
                run.cooling_need()
            );
            assert!(defrost.left < 0.01 * defrost.frost, "{defrost:?}");
            defrost
        });
        assert!(humid.frost > 1.5 * dry.frost, "{what}");
        assert!(humid.minutes > 1.1 * dry.minutes, "{what}");
    }
}

/// Criterion: doors that stand open, or no doors, raise the cooling need and lower the
/// temperature in the aisle. A night blind lowers the cooling need.
#[test]
fn an_open_front_needs_more_cooling_and_cools_the_aisle() {
    let day = |what: &str, front: Front, change: fn(&mut Run)| {
        let mut run = Run::new(CHILLED, front, CHILLING, aisle(20.0, 0.4));
        run.customers = CUSTOMERS;
        change(&mut run);
        let need = run.day();
        let aisle = run.aisle_temperature();
        println!("{what}: {need:.0} W, and {aisle:.1} °C in the aisle");
        (need, aisle)
    };
    let doors = day("doors", DOORS, |_| ());
    let held = day("doors that stand open", DOORS, |it| {
        it.cabinet.hold_doors_open(true)
    });
    let open = day("no doors", OPEN, |_| ());
    // Nobody opens a door at night, and the front without a blind is as open as in the day.
    let night = day("no doors, at night with the blind", OPEN, |it| {
        it.cabinet.set_store_open(false);
    });
    for (need, aisle) in [held, open] {
        assert!(need > 2.5 * doors.0, "{need} W");
        assert!(aisle < doors.1 - 1.5, "{aisle} °C");
    }
    assert!(
        night.0 < 0.75 * open.0 && night.0 > doors.0,
        "{} W",
        night.0
    );
    assert!(night.1 > open.1 + 0.5, "{} °C", night.1);
}

/// The five-door RVCC30 of Zero Zone, a tall cabinet for chilled goods with doors of 30" x 63".
///
/// From the data sheet of the maker (SS-01-H, 2016), for fans with electronic motors, LED
/// lighting of low power and doors with heat only in the frame ("ELM"):
///
/// - 153 3/8" long, 81 3/8" high, 36 5/8" deep, five doors 63" high
/// - fans 55 W, lighting 90 W, door frames 230 W
/// - refrigerant that evaporates at 28 °F (−2.2 °C), in a store of 75 °F (23.9 °C) and 55%
/// - 2,680 Btu/h of cooling with a pair of end panels
///
/// <https://www.zero-zone.com/wp-content/uploads/2023/10/RVCC30-BB_SS-01-H_specs.pdf>
///
/// The rest is not in the sheet. Assumptions: 63 mm of foam with its edges and joints lets
/// 0.45 W/(m²·K) through, and doors of two panes with a coating and a frame of metal 2.0.
const ZERO_ZONE: CabinetSize = CabinetSize {
    length: 3.90,
    height: 2.07,
    depth: 0.93,
    front_height: 1.60,
    walls: 0.45,
    glass: 2.0,
    air: 3.0,
    metal: 250.0,
    air_flow: 0.35,
    fans: 55.0,
    lighting: 90.0,
    door_heating: 230.0,
    coil: CoilSize {
        air_conductance: 500.0,
        refrigerant_conductance: 1500.0,
        metal: 25.0,
        fin_spacing: 0.006,
    },
    ..CHILLED
};

/// Holds the air at 2 to 4 °C, for refrigerant that evaporates only a little below 0 °C.
const MILD: Control = Control {
    evaporates_at: -2.2,
    setpoint: 2.0,
    defrost_every: DAY,
    defrost_until: 2.0,
};

/// How far the cooling need may be from published figures.
const NEAR: f64 = 0.15;

#[track_caller]
fn assert_near(what: &str, need: f64, published: f64) {
    let off = need / published - 1.0;
    println!(
        "{what}: {need:.0} W, and {published:.0} W is published: {:+.1}%",
        off * 100.0
    );
    assert!(off.abs() < NEAR, "{what}: {need:.0} W of {published:.0} W");
}

/// Criterion: the cooling need at normal use agrees with published figures for one tall
/// cabinet with doors.
///
/// Normal use is that of ASHRAE Standard 72, by which such cabinets are rated in the USA: each
/// door is opened six times in an hour for 6 s, for eight hours of the day.
#[test]
fn a_cabinet_with_doors_needs_the_cooling_that_its_maker_says() {
    let doors = Front::Doors(TapUse {
        number: 5,
        uses_per_hour: 6.0,
        time: 6.0,
    });
    let mut run = Run::new(ZERO_ZONE, doors, MILD, aisle(23.9, 0.55)).in_a_large_room();
    run.run(DAY / 2);
    run.count_anew();
    run.customers = 5.0;
    run.run(8 * HOUR);
    run.customers = 0.0;
    run.run(16 * HOUR);
    let btu_per_hour = 0.293_071;
    assert_near("the maker", run.cooling_need(), 2680.0 * btu_per_hour);
}

/// Two line-ups that were measured in stores for 42 days, one with ten doors of the cabinet
/// above and one without doors: B. A. Fricke and B. R. Becker, "Comparison of Vertical Display
/// Cases: Energy and Productivity Impacts of Glass Doors Versus Open Vertical Display Cases",
/// ASHRAE Transactions 117(1), 2011, LV-11-018 (RP-1402).
///
/// The lengths, the height of the front, the electricity (table 1, as a mean of the day), the
/// refrigerant and the 6.3 openings in an hour for 12 s are from there. It can also be read as
/// 6.3 for all ten doors together. Here it is for each door; the other way, the need is 7% less
/// and 12% below what was measured. The humidity was from 20 to 45%. The temperature is not
/// given. Assumption: 21 °C and 35%.
///
/// The line-up with doors is a prediction. The open one is where the hold of the air curtain
/// comes from, so it only shows that the number still fits.
#[test]
fn cabinets_with_and_without_doors_need_what_was_measured_in_stores() {
    let store = aisle(21.0, 0.35);
    let with_doors = CabinetSize {
        length: 7.79,
        front_height: 1.64,
        air: 6.0,
        metal: 500.0,
        air_flow: 0.7,
        fans: 4580.0 / 24.0,
        lighting: 11_930.0 / 24.0,
        door_heating: 15_500.0 / 24.0,
        coil: CoilSize {
            air_conductance: 1000.0,
            refrigerant_conductance: 3000.0,
            metal: 50.0,
            fin_spacing: 0.006,
        },
        ..ZERO_ZONE
    };
    let doors = Front::Doors(TapUse {
        number: 10,
        uses_per_hour: 6.3,
        time: 12.0,
    });
    let control = Control {
        evaporates_at: -1.7,
        ..MILD
    };
    let mut run = Run::new(with_doors, doors, control, store).in_a_large_room();
    run.customers = 10.0;
    assert_near("with doors", run.day(), 2059.0);

    let without_doors = CabinetSize {
        length: 7.32,
        front_height: 1.53,
        air_flow: 1.8,
        fans: 5690.0 / 24.0,
        lighting: 5180.0 / 24.0,
        coil: CoilSize {
            air_conductance: 3500.0,
            refrigerant_conductance: 10_000.0,
            metal: 100.0,
            fin_spacing: 0.006,
        },
        ..with_doors
    };
    let open = Front::Open {
        has_night_blind: false,
    };
    let control = Control {
        evaporates_at: -2.3,
        defrost_every: 6 * HOUR,
        ..MILD
    };
    let mut run = Run::new(without_doors, open, control, store).in_a_large_room();
    assert_near("without doors", run.day(), 7351.0);
}

/// Criterion: the water and the energy balance hold over a day with defrost, within 0.5%.
///
/// The store is open from 08:00 to 22:00. At 12:00 all doors are held open for an hour.
fn a_day_adds_up(size: CabinetSize, front: Front, control: Control, customers: f64) {
    let mut run = Run::new(size, front, control, aisle(20.0, 0.5));
    let mut balance = Balance::default();
    balance.record(&run);
    let water = |run: &Run| (run.cabinet.water(), run.cabinet.frost().drained());
    let (first, first_drained) = water(&run);
    let first_in_aisle = run.aisle.water();
    let mut from_store = 0.0;
    for hour in 0..24 {
        let is_open = (8..22).contains(&hour);
        run.cabinet.set_store_open(is_open);
        run.cabinet.set_lights_on(is_open);
        run.cabinet.hold_doors_open(hour == 12);
        run.customers = if is_open { customers } else { 0.0 };
        for _ in 0..steps_in(HOUR) {
            run.step();
            from_store += run.from_store.1 * STEP.as_secs_f64();
            balance.record(&run);
        }
    }
    let (last, drained) = water(&run);
    let (more, ran_off) = (last - first, drained - first_drained);
    println!(
        "{:.3} kg came in: {ran_off:.3} kg ran off and {more:.3} kg more is in it, after {} \
         defrosts",
        run.water,
        run.defrosts.len()
    );
    assert!(!run.defrosts.is_empty() && ran_off > 0.5);
    let missing = run.water - ran_off - more;
    assert!(missing.abs() < TOLERANCE * run.water, "{missing} kg");
    // It is what the store gave to the aisle.
    let missing = from_store - (run.aisle.water() - first_in_aisle) - run.water;
    assert!(missing.abs() < TOLERANCE * from_store, "{missing} kg");
    if let Err(wrong) = balance.check(TOLERANCE) {
        panic!("the heat does not add up: {wrong:#?}");
    }
}

#[test]
fn the_water_and_the_heat_add_up_with_doors() {
    a_day_adds_up(CHILLED, DOORS, CHILLING, CUSTOMERS);
}

#[test]
fn the_water_and_the_heat_add_up_with_an_open_front() {
    a_day_adds_up(CHILLED, OPEN, CHILLING, CUSTOMERS);
}

#[test]
fn the_water_and_the_heat_add_up_in_a_freezer() {
    a_day_adds_up(FREEZER, DOORS, FREEZING, FREEZER_CUSTOMERS);
}

/// All goods stay within their limits in normal use, also in a defrost, and none of the time
/// counts as too warm.
#[test]
fn goods_stay_within_their_limits_in_normal_use() {
    let at = |setpoint: f64| Control {
        setpoint,
        ..CHILLING
    };
    let chilled = (CHILLED, CUSTOMERS);
    let frozen = (FREEZER, FREEZER_CUSTOMERS);
    for (goods, at_most, (size, customers), control) in [
        (GoodsKind::FreshFish, 2.0, chilled, at(-1.5)),
        (GoodsKind::MincedMeatAndPoultry, 4.0, chilled, at(0.5)),
        (GoodsKind::DairyAndColdCuts, 8.0, chilled, CHILLING),
        (GoodsKind::Frozen, -18.0, frozen, FREEZING),
    ] {
        let mut run = Run::new(
            CabinetSize { goods, ..size },
            DOORS,
            control,
            aisle(20.0, 0.5),
        );
        assert_eq!(run.cabinet.limits().at_most, at_most);
        run.customers = customers;
        run.day();
        let warmest = run.defrosts.iter().map(|it| it.goods);
        let warmest = warmest.fold(f64::NEG_INFINITY, f64::max);
        println!("{goods:?}: at most {warmest:.1} °C in a defrost, of {at_most} °C");
        assert_eq!(run.cabinet.time_above_limit(), 0.0, "{goods:?}");
        assert!(run.defrosts.iter().all(|it| it.left < 0.01), "{goods:?}");
    }
}

/// The time counts from when the goods pass their limit, and stops when they are cold again.
#[test]
fn time_above_the_limit_is_counted() {
    let mut run = Run::new(CHILLED, DOORS, CHILLING, aisle(20.0, 0.5));
    run.run(HOUR);
    run.has_cooling = false;
    run.minutes_to_limit();
    let before = run.cabinet.time_above_limit();
    assert!(before <= STEP.as_secs_f64(), "{before} s");
    run.run(HOUR);
    let counted = run.cabinet.time_above_limit() - before;
    assert!((counted - 3600.0).abs() < 1.0, "{counted} s");
    run.has_cooling = true;
    run.run(DAY);
    let counted = run.cabinet.time_above_limit();
    assert!(run.cabinet.warmest_goods() < 8.0 && counted < 12.0 * 3600.0);
    run.run(6 * HOUR);
    assert_eq!(run.cabinet.time_above_limit(), counted);
}
