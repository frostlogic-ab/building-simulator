//! Counts what the clients wrote down, and holds it against the limits in
//! `docs/trials/bacnet-trial.md`.

use std::fmt::Write;

use crate::plan::{Plan, Record};

const LOST_ANSWERS: f64 = 1.0 / 10_000.0;
const SLOW_MS: f32 = 200.0;
const SLOW_ANSWERS: f64 = 1.0 / 1_000.0;
const LOST_NOTICES: f64 = 1.0 / 10_000.0;
const LATE_MS: f64 = 1_000.0;
const LATE_NOTICES: f64 = 1.0 / 1_000.0;
const MEMORY_GROWTH_MB: f64 = 10.0;
/// Memory is judged from this minute on, when everything has been used once.
pub const MEMORY_FROM_MINUTE: u64 = 10;

pub struct Report {
    pub text: String,
    pub passed: bool,
}

impl Report {
    fn row(&mut self, who: &str, what: &str, result: String, limit: &str, holds: bool) {
        self.passed &= holds;
        let verdict = if holds { "pass" } else { "FAIL" };
        writeln!(
            self.text,
            "| {who} | {what} | {result} | {limit} | {verdict} |"
        )
        .unwrap();
    }
}

/// The number of notices a client should have got from one device, and how many it did not get.
fn lost_notices(plan: &Plan, device: u32, record: &Record) -> (u64, u64) {
    // The client is still told about a change that comes just before the end, so only changes
    // well before it count. It subscribes within the first 15 seconds.
    let (from_ms, to_ms) = (plan.start_ms + 15_000, plan.end_ms - 5_000);
    let expected = (1..)
        .map(|count| (count, plan.count_due_ms(device, count)))
        .skip_while(|(_, due)| *due < from_ms)
        .take_while(|(_, due)| *due <= to_ms)
        .map(|(count, _)| count);
    let got = record.notices.get(&device);
    expected.fold((0, 0), |(all, lost), count| {
        let missing = got.is_none_or(|notices| !notices.late_ms.contains_key(&count));
        (all + 1, lost + u64::from(missing))
    })
}

/// The value that this share of the values are at or below.
fn percentile(sorted: &[f32], share: f64) -> f32 {
    let index = (sorted.len() as f64 * share).ceil() as usize;
    sorted
        .get(index.saturating_sub(1))
        .copied()
        .unwrap_or(f32::NAN)
}

/// `memory_mb` is the memory at `MEMORY_FROM_MINUTE` and at the end, for a run that is long enough.
pub fn judge(plans: &[Plan], records: &[Option<Record>], memory_mb: Option<(f64, f64)>) -> Report {
    let mut report = Report {
        text: "| Client | What | Result | Limit | |\n|---|---|---|---|---|\n".into(),
        passed: true,
    };
    let mut problems = String::new();
    for (plan, record) in plans.iter().zip(records) {
        let Some(record) = record else {
            let who = format!("{}", plan.client);
            report.row(&who, "Finished", "no".into(), "yes", false);
            continue;
        };
        let who = &format!("{}, {}", plan.client, record.library);

        let found = record
            .searches
            .iter()
            .map(|search| search.found)
            .min()
            .unwrap_or(0);
        let searches = record.searches.len();
        report.row(
            who,
            "Devices found, in the worst search",
            format!("{found} in {searches} searches"),
            &format!("{}", plan.devices),
            found == plan.devices,
        );
        let slowest = record
            .searches
            .iter()
            .map(|search| search.ms)
            .fold(0.0, f32::max);
        report.row(
            who,
            "Time to find them all",
            format!("{slowest:.0} ms"),
            &format!("{} ms", plan.search_ms),
            searches > 0 && slowest <= plan.search_ms as f32,
        );

        let mut answers = record.answers_ms.clone();
        answers.sort_by(f32::total_cmp);
        let asked = answers.len() as u64 + record.lost + record.refused;
        report.row(
            who,
            "Wrong answers",
            format!("{} of {asked}", record.wrong),
            "0",
            record.wrong == 0 && asked > 0,
        );
        report.row(
            who,
            "Refused requests",
            format!("{} of {asked}", record.refused),
            "0",
            record.refused == 0,
        );
        report.row(
            who,
            "Lost answers",
            format!("{} of {asked}", record.lost),
            "1 in 10,000",
            record.lost as f64 <= asked as f64 * LOST_ANSWERS,
        );
        let slow = answers.iter().filter(|ms| **ms > SLOW_MS).count();
        report.row(
            who,
            "Answers slower than 200 ms",
            format!(
                "{slow} of {} (half within {:.1} ms, 99% within {:.1} ms, slowest {:.0} ms)",
                answers.len(),
                percentile(&answers, 0.5),
                percentile(&answers, 0.99),
                percentile(&answers, 1.0),
            ),
            "1 in 1,000",
            slow as f64 <= answers.len() as f64 * SLOW_ANSWERS,
        );

        let tests: u64 = record.priority_passed.values().sum();
        let devices = record.priority_passed.len();
        report.row(
            who,
            "Priority 8 over 16, and released",
            format!(
                "{} wrong, {tests} right, on {devices} devices",
                record.priority_wrong
            ),
            &format!("0 wrong, {} devices", plan.devices),
            record.priority_wrong == 0 && devices as u32 == plan.devices,
        );

        for confirmed in [true, false] {
            let kind = if confirmed {
                "confirmed"
            } else {
                "unconfirmed"
            };
            let devices = plan
                .device_instances()
                .filter(|&device| plan.confirms_notices(device) == confirmed);
            let (mut all, mut lost) = (0, 0);
            let mut late: Vec<f32> = Vec::new();
            for device in devices {
                let (all_here, lost_here) = lost_notices(plan, device, record);
                (all, lost) = (all + all_here, lost + lost_here);
                if let Some(notices) = record.notices.get(&device) {
                    // The first notice tells the value at the subscription, not a change.
                    late.extend(notices.late_ms.values().skip(1).map(|&ms| ms as f32));
                }
            }
            late.sort_by(f32::total_cmp);
            report.row(
                who,
                &format!("Lost change notices, {kind}"),
                format!("{lost} of {all}"),
                "1 in 10,000",
                all > 0 && lost as f64 <= all as f64 * LOST_NOTICES,
            );
            let too_late = late.iter().filter(|ms| f64::from(**ms) > LATE_MS).count();
            report.row(
                who,
                &format!("Change notices later than 1 s, {kind}"),
                format!(
                    "{too_late} of {} (99% within {:.0} ms, latest {:.0} ms)",
                    late.len(),
                    percentile(&late, 0.99),
                    percentile(&late, 1.0),
                ),
                "1 in 1,000",
                !late.is_empty() && too_late as f64 <= late.len() as f64 * LATE_NOTICES,
            );
        }
        for problem in &record.problems {
            writeln!(problems, "- Client {}: {problem}", plan.client).unwrap();
        }
    }

    if let Some((from, to)) = memory_mb {
        report.row(
            "Devices and router",
            &format!("Memory from minute {MEMORY_FROM_MINUTE} to the end"),
            format!("{from:.1} MB to {to:.1} MB"),
            &format!("at most {MEMORY_GROWTH_MB:.0} MB more"),
            to - from <= MEMORY_GROWTH_MB,
        );
    }
    if !problems.is_empty() {
        write!(report.text, "\nWhat went wrong first:\n\n{problems}").unwrap();
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::{Notices, Search};

    fn plan() -> Plan {
        Plan::new(1, 1_000_000, 10)
    }

    /// What a client writes down when all goes well.
    fn good() -> Record {
        let plan = plan();
        let notices = |device| Notices {
            late_ms: (1..=119)
                .map(|count| (count, f64::from(device % 7)))
                .collect(),
        };
        Record {
            library: "a library".into(),
            searches: vec![Search {
                found: 50,
                ms: 40.0,
            }],
            answers_ms: vec![2.0; 10_000],
            priority_passed: plan.device_instances().map(|device| (device, 3)).collect(),
            notices: plan
                .device_instances()
                .map(|device| (device, notices(device)))
                .collect(),
            ..Record::default()
        }
    }

    fn passes(record: Record) -> bool {
        judge(&[plan()], &[Some(record)], None).passed
    }

    #[test]
    fn a_good_run_passes() {
        let report = judge(&[plan()], &[Some(good())], Some((50.0, 60.0)));
        assert!(report.passed, "{}", report.text);
    }

    #[test]
    fn each_limit_can_fail_the_run() {
        type Spoil = fn(&mut Record);
        let failures: [(&str, Spoil); 11] = [
            ("a device missing in one search", |r| {
                r.searches.push(Search {
                    found: 49,
                    ms: 40.0,
                })
            }),
            ("no search", |r| r.searches.clear()),
            ("a wrong answer", |r| r.wrong = 1),
            ("a refused request", |r| r.refused = 1),
            ("2 of 10,002 answers lost", |r| r.lost = 2),
            ("11 of 10,000 answers slow", |r| {
                r.answers_ms[..11].fill(201.0)
            }),
            ("a wrong priority", |r| r.priority_wrong = 1),
            ("a device without a priority test", |r| {
                r.priority_passed.remove(&1050);
            }),
            ("a lost notice", |r| {
                r.notices.get_mut(&1002).unwrap().late_ms.remove(&60);
            }),
            ("a device without notices", |r| {
                r.notices.remove(&1003);
            }),
            ("late notices", |r| {
                for late in r.notices.get_mut(&1003).unwrap().late_ms.values_mut() {
                    *late = 1_001.0;
                }
            }),
        ];
        for (what, spoil) in failures {
            let mut record = good();
            spoil(&mut record);
            assert!(!passes(record), "{what} must fail the run");
        }
        assert!(
            !judge(&[plan()], &[None], None).passed,
            "a missing client must fail the run"
        );
        let growing = judge(&[plan()], &[Some(good())], Some((50.0, 60.1)));
        assert!(!growing.passed, "growing memory must fail the run");
    }

    #[test]
    fn what_the_limits_allow_passes() {
        let mut record = good();
        record.lost = 1;
        record.answers_ms[..10].fill(3_000.0);
        assert!(passes(record));
    }
}
