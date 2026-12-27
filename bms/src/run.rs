//! Runs the building: reads the devices, looks for alarms, stores trends and
//! decides, over and over, and does what the app asks for in between.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::pin::pin;
use std::sync::Arc;
use std::time::SystemTime;

use tokio::select;

use crate::alarms::{Alarms, Memory};
use crate::api::{Answer, Command, Look, Order, Requests};
use crate::bacnet_client::discovery;
use crate::config::{Change, ControlFile, ControlSettings, PointId, Problem, Project};
use crate::control::Control;
use crate::control::rooms::{self, Mode};
use crate::opcua_client::Security;
use crate::opcua_client::browse::{self, Browsed};
use crate::past::Past;
use crate::points::{Decisions, Points, Value};
use crate::poller::Poller;
use crate::schedule::Period;
use crate::time::Clock;
use crate::trends::Trends;

/// All that the BMS knows and does.
pub struct Bms {
    project: Project,
    file: ControlFile,
    /// `None` when there is no `control.json`.
    settings: Option<ControlSettings>,
    period: Option<Period>,
    /// `None` when the BMS leaves the setpoints of the rooms as they are.
    rooms: Option<Mode>,
    poller: Poller,
    control: Control,
    alarms: Alarms,
    trends: Option<Trends>,
    past: Memories,
    /// The time of the last reading.
    read: Option<SystemTime>,
    told: BTreeMap<String, String>,
}

/// What the BMS had in mind at each time.
#[derive(Default)]
struct Memories {
    alarms: Past<Memory>,
    decisions: Past<Decisions>,
    control: Past<Control>,
}

impl Bms {
    /// For the `project` in `folder`. The first reading is due at `now`. It trusts the OPC UA
    /// devices that the user has said yes to.
    ///
    /// # Errors
    /// The first problem with its files.
    pub fn new(folder: &Path, project: Project, now: SystemTime) -> Result<Self, Problem> {
        let security = Arc::new(Security::of_user(Vec::new()));
        Self::with_security(folder, project, security, now)
    }

    /// The same, but `security` says which OPC UA devices it trusts.
    ///
    /// # Errors
    /// The first problem with its files.
    pub fn with_security(
        folder: &Path,
        project: Project,
        security: Arc<Security>,
        now: SystemTime,
    ) -> Result<Self, Problem> {
        let mut file = ControlFile::new(folder);
        let settings = if file.exists() {
            file.changed(&project).transpose()?
        } else {
            None
        };
        let trends = project.trends.as_ref();
        let trends = trends.map(|settings| Trends::open(folder, settings));
        let trends = trends.transpose().map_err(|text| Problem {
            file: folder.to_owned(),
            text,
        })?;
        Ok(Self {
            poller: Poller::with_security(&project, security, now),
            alarms: Alarms::new(&project),
            project,
            file,
            settings,
            period: None,
            rooms: None,
            control: Control::default(),
            trends,
            past: Memories::default(),
            read: None,
            told: BTreeMap::new(),
        })
    }

    pub fn project(&self) -> &Project {
        &self.project
    }

    /// Without `control.json` it only reads.
    pub fn is_in_control(&self) -> bool {
        self.settings.is_some()
    }

    /// When the next reading is due.
    pub fn next(&self) -> SystemTime {
        self.poller.next()
    }

    /// Reads the devices and writes what was decided, and then decides again. A
    /// clock on the wall shows `on_the_wall` at the time `now`.
    pub async fn poll(&mut self, now: SystemTime, on_the_wall: SystemTime) {
        if self.read.is_some_and(|it| now < it) {
            // Before the poll, which writes what is decided.
            self.go_back_to(now);
        }
        self.poller.poll(now).await;
        self.read = Some(now);
        self.alarms.update(self.poller.points(), now);
        // Before new decisions, because those are not written until the next poll.
        self.tell_news();
        if let Some(trends) = &self.trends {
            let state = match trends.store(self.poller.points(), now) {
                Ok(()) => "stored".to_owned(),
                Err(problem) => format!("cannot be stored: {problem}"),
            };
            // Nobody needs to hear that it works, unless it did not before.
            if state != "stored" || self.told.contains_key("trends") {
                self.tell("trends", state);
            }
        }

        if self.settings.is_some() || self.file.exists() {
            self.read_settings();
        }
        if let Some(settings) = &self.settings {
            let period = settings.schedule.at(on_the_wall);
            self.period = Some(period);
            let points = self.poller.points_mut();
            self.rooms = settings.rooms.as_ref().map(|it| {
                let mode = it.mode_at(&settings.schedule, on_the_wall);
                rooms::run(it, mode, points);
                mode
            });
            self.control.run(settings, now, period, points);
            self.tell("schedule", period.to_string());
            if let Some(mode) = self.rooms {
                self.tell("rooms", mode.to_string());
            }
        }
        self.remember();
    }

    /// Remembers what it has in mind since the last reading.
    fn remember(&mut self) {
        let Some(now) = self.read else { return };
        let past = &mut self.past;
        past.alarms.keep(now, self.alarms.memory());
        past.decisions.keep(now, self.poller.points().decisions());
        past.control.keep(now, self.control.clone());
    }

    /// A simulated building can go back to an earlier moment. What was found and decided after
    /// that is of a future that will now be another one.
    fn go_back_to(&mut self, now: SystemTime) {
        let past = &mut self.past;
        self.alarms.go_back_to(past.alarms.go_back_to(now));
        let decisions = past.decisions.go_back_to(now);
        self.poller.points_mut().go_back_to(decisions);
        self.control = past.control.go_back_to(now).unwrap_or_default();
    }

    /// Uses `control.json` if it has changed. With a problem in it, which is
    /// printed, the last settings still count.
    fn read_settings(&mut self) {
        let is_first = self.settings.is_none();
        match self.file.changed(&self.project) {
            None => {}
            Some(Ok(new)) => {
                if !is_first {
                    println!("control.json has changed, and counts from now on");
                }
                self.settings = Some(new);
            }
            Some(Err(problem)) => {
                eprintln!("{problem}");
                if !is_first {
                    eprintln!("the last settings still count");
                }
            }
        }
    }

    /// Does what a client of the local API asks for. Returns if that may have
    /// changed what clients see.
    pub fn answer(&mut self, order: Order) -> bool {
        // The client may be gone, and that is fine.
        match order {
            Order::Look(answer) => {
                drop(answer.send(crate::api::State::of(&self.look())));
                false
            }
            // Devices have some time to answer, and the building goes on in the meantime.
            Order::Do(command, answer) if *command == Command::FindDevices => {
                let router = self.project.bacnet.router;
                let network = self.poller.network(router.into());
                tokio::spawn(async move {
                    let found = discovery::find(&network).await;
                    drop(answer.send(found.map(Answer::Found)));
                });
                false
            }
            Order::Do(command, answer) => {
                if let Command::BrowseServer { address } = *command {
                    let caller = Arc::clone(self.poller.caller());
                    tokio::spawn(async move {
                        let found = browse::browse(&caller, &address).await;
                        drop(answer.send(found.map(|it| match it {
                            Browsed::Found(list) => Answer::Found(vec![*list]),
                            Browsed::Untrusted(certificate) => Answer::Untrusted(certificate),
                        })));
                    });
                    return false;
                }
                drop(answer.send(self.carry_out(*command)));
                true
            }
        }
    }

    fn look(&self) -> Look<'_> {
        Look {
            read: self.read,
            poller: &self.poller,
            alarms: self.alarms.list(),
            control: self.settings.as_ref().zip(self.period),
            rooms: self.rooms,
            place_on_curve: self.control.place_on_curve(),
        }
    }

    /// The error says why it was refused. Then the BMS goes on as before.
    fn carry_out(&mut self, command: Command) -> Result<Answer, String> {
        match command {
            Command::SetSetpoint { point, value } => {
                self.check_free(&point)?;
                let PointId { device, point: id } = &point;
                let points = self.poller.points_mut();
                let ordered = points.order(device, id, Value::Number(value));
                ordered.map_err(|why| format!("{point}: {why}"))?;
                self.remember();
            }
            Command::LetGo { point } => {
                self.check_free(&point)?;
                let PointId { device, point: id } = &point;
                let let_go = self.poller.points_mut().let_go(device, id);
                let_go.map_err(|why| format!("{point}: {why}"))?;
                self.remember();
            }
            Command::SetSchedule { schedule } => {
                self.change(&Change::Schedule(Box::new(schedule)))?
            }
            Command::ShiftHeatingCurve { shift_k } => self.change(&Change::CurveShift(shift_k))?,
            Command::ShiftRooms { shift_k } => self.change(&Change::RoomsShift(shift_k))?,
            Command::SetNightSetback { setback_k } => {
                self.change(&Change::NightSetback(setback_k))?;
            }
            Command::Acknowledge { alarm } => {
                let points = self.poller.points_mut();
                self.alarms.acknowledge(&alarm, points)?;
                self.remember();
            }
            Command::GetTrend {
                point,
                from_ms,
                to_ms,
            } => {
                let trends = self.trends.as_ref();
                let trends = trends.ok_or("there is no trends.json, so nothing is stored")?;
                let from = from_ms.unwrap_or(i64::MIN);
                let to = to_ms.unwrap_or(i64::MAX);
                return trends.read(&point, from, to).map(Answer::Trend);
            }
            Command::TrustCertificate { fingerprint } => {
                self.poller.caller().security().trust(&fingerprint)?;
            }
            Command::FindDevices | Command::BrowseServer { .. } => {
                unreachable!("it is answered later")
            }
        }
        Ok(Answer::Done)
    }

    /// Checks that the BMS does not decide on `point` itself.
    fn check_free(&self, point: &PointId) -> Result<(), String> {
        let own = self.settings.as_ref();
        if own.is_some_and(|it| it.adjusts(point)) {
            return Err(format!("{point}: the BMS adjusts this one itself"));
        }
        Ok(())
    }

    /// Changes `control.json`. It counts from the next reading.
    fn change(&mut self, change: &Change) -> Result<(), String> {
        if self.settings.is_none() {
            return Err("there is no control.json, so there is nothing to change".to_owned());
        }
        let changed = self.file.change(change, &self.project);
        changed.map_err(|why| format!("control.json: {why}"))?;
        self.read_settings();
        Ok(())
    }

    /// Prints what has changed since the last time, one line for each device, point
    /// or alarm.
    fn tell_news(&mut self) {
        let alarms = self.alarms.list();
        let current: BTreeSet<_> = alarms.iter().map(|it| format!("alarm {}", it.id)).collect();
        let was_told = self.told.keys().filter(|it| it.starts_with("alarm "));
        let over: Vec<_> = was_told
            .filter(|it| !current.contains(*it))
            .cloned()
            .collect();
        let mut news = news(self.poller.points());
        news.extend(over.into_iter().map(|it| (it, "over".to_owned())));
        let alarms = alarms.iter();
        news.extend(alarms.map(|it| (format!("alarm {}", it.id), it.to_string())));
        for (what, state) in news {
            self.tell(&what, state);
        }
    }

    /// Prints a line about `what`, if it is not what was told the last time.
    fn tell(&mut self, what: &str, state: String) {
        if self.told.get(what) != Some(&state) {
            println!("{what}: {state}");
            self.told.insert(what.to_owned(), state);
        }
    }
}

/// The state of each device, and of each point that the BMS has decided on.
fn news(points: &Points) -> Vec<(String, String)> {
    let mut news = Vec::new();
    for device in points.devices() {
        let id = &device.config().id;
        news.push((id.clone(), device.to_string()));
        for point in device.points().iter().filter(|it| it.asked_for().is_some()) {
            let state = match point.difference() {
                Some(_) => point.to_string(),
                None => "as asked for".to_owned(),
            };
            news.push((format!("{id}/{}", point.config().id), state));
        }
    }
    news
}

/// Runs the building with the time of `clock`. It never ends.
pub async fn run(bms: &mut Bms, clock: &mut Clock, requests: &mut Requests) {
    let mut time_from = String::new();
    loop {
        let now = {
            // The same wait goes on after a request, because the building may have
            // been told already that the BMS waits.
            let mut wait = pin!(clock.wait_until(bms.next()));
            loop {
                select! {
                    now = &mut wait => break now,
                    Some(order) = requests.next() => {
                        if bms.answer(order) {
                            requests.tell_change();
                        }
                    }
                }
            }
        };
        let from = clock.to_string();
        if from != time_from {
            println!("time: {from}");
            time_from = from;
        }
        bms.poll(now, clock.on_the_wall(now)).await;
        requests.tell_change();
    }
}
