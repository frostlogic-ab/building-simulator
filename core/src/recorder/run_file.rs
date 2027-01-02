//! A recorded run as one compact file: everything that the 3D view needs, the model
//! with its changes, and the activity list.
//!
//! The file begins with [`MAGIC`] and the version of the format. After that come frames,
//! each with a kind, the step of the clock that it belongs to, its length and a checksum.
//! What a sample brings with it, such as a change of the model, comes before that sample.
//!
//! The samples are JSON, as in the local API, so whatever is new there is recorded too.
//! They come in parts of [`SAMPLES_IN_PART`]. The first sample of a part has every value,
//! and so has the first one after a change of the model. Each other one has only what
//! changed, so a reader can begin at any part. The samples of
//! a part are compressed as one stream, which makes them small. That stream is flushed
//! after each one, so whatever comes later is not needed to read it. A file that was cut
//! off therefore opens up to its last full sample.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use chrono::NaiveDateTime;
use flate2::{Compress, Compression, Crc, Decompress, FlushCompress, FlushDecompress, Status};
use serde::{Deserialize, Serialize};

use super::Interval;
use crate::api::client::Picture;
use crate::api::protocol::{
    ActivityEntry, ElectricFlow, Flow, Json, Model, ModelChanges, PointValues, Program,
    RecordedActivity, RecordedChange, RefrigerantCircuit, Sample, WeatherNow,
};
use crate::clock::{Moment, STEP};
use crate::model::Building;
use crate::model::values::Value;
use crate::points::PointId;
use crate::protocols::{AddressBook, AddressList};
use crate::simulation::Simulation;

/// What the name of a recording ends with, after the dot.
pub const EXTENSION: &str = "bsimrun";

const MAGIC: [u8; 8] = *b"BSIMRUN\n";
const FORMAT_VERSION: u16 = 1;

/// A longer part is smaller for each sample, but takes longer to jump into.
const SAMPLES_IN_PART: usize = 60;

/// Kind, step, length and checksum.
const HEADER: usize = 1 + 8 + 4 + 4;

/// What a frame has in it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Kind {
    /// [`Start`], not compressed. It comes first.
    Start = 1,
    Model = 2,
    ModelChanges = 3,
    /// A list of [`ActivityEntry`].
    Activity = 4,
    /// The addresses that the BMS writes from.
    Bms = 5,
    /// The first [`Sample`] of a part.
    FirstSample = 6,
    /// Another sample of the same part.
    Sample = 7,
    /// The recording was ended. Its step is that of the last sample.
    End = 8,
}

impl Kind {
    fn from_byte(byte: u8) -> Option<Self> {
        let all = [
            Self::Start,
            Self::Model,
            Self::ModelChanges,
            Self::Activity,
            Self::Bms,
            Self::FirstSample,
            Self::Sample,
            Self::End,
        ];
        all.into_iter().find(|it| *it as u8 == byte)
    }
}

/// What a list of recordings says about one.
#[derive(Clone, Debug, Deserialize, Serialize)]
struct Start {
    building: String,
    /// The simulated date and time of the first sample.
    from: NaiveDateTime,
    /// Simulated seconds.
    interval: f64,
}

fn seconds(step: u64) -> f64 {
    step as f64 * STEP.as_secs_f64()
}

// Writing.

/// Writes a run to a file, one sample at a time.
pub struct RunWriter<W> {
    out: W,
    interval: Interval,
    /// What the file says so far. `None` before the first sample.
    told: Option<Told>,
    /// How many samples the part has that is being written.
    in_part: usize,
    stream: Compress,
    /// The addresses of the BMS that are not in the file yet.
    new_bms: Vec<String>,
    bytes: u64,
}

struct Told {
    building: Arc<Building>,
    network: Arc<[AddressList]>,
    model: Model,
    points: BTreeMap<PointId, PointValues>,
    flows: BTreeMap<String, Flow>,
    electricity: BTreeMap<String, ElectricFlow>,
    /// How much of the activity list.
    activity: usize,
    first: u64,
    last: u64,
}

/// What the file has already, so that a new picture leaves it out.
#[derive(Clone, Default)]
pub(crate) struct Known {
    pub building: Option<Arc<Building>>,
    pub activity: usize,
}

impl<W: Write> RunWriter<W> {
    /// Writes nothing before the first sample.
    pub fn new(out: W, interval: Interval) -> Self {
        Self {
            out,
            interval,
            told: None,
            in_part: 0,
            stream: Compress::new(Compression::default(), false),
            new_bms: Vec::new(),
            bytes: 0,
        }
    }

    /// Takes a sample of the simulation as it is at `now`, whether one is due or not.
    /// `network` says where each device is served.
    ///
    /// # Errors
    /// If it cannot be written. The file is then as if it was cut off.
    pub fn record(
        &mut self,
        now: Moment,
        simulation: &Simulation,
        network: &AddressBook,
    ) -> io::Result<()> {
        let Known { building, activity } = self.known();
        let picture = Picture::take(now, simulation, building.as_ref(), activity);
        self.write(picture, network)
    }

    /// The step at which the next sample is due, after one at `step`. All samples but the
    /// first and the last are at whole intervals since the start of the run.
    pub fn next_after(&self, step: u64) -> u64 {
        let interval = self.interval.steps();
        (step / interval + 1) * interval
    }

    /// The simulated seconds from the first sample to the last.
    pub fn length(&self) -> f64 {
        let told = self.told.as_ref();
        told.map_or(0.0, |it| seconds(it.last - it.first))
    }

    /// The size of the file so far.
    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    /// The BMS writes from these addresses too. It comes in the file with the next sample.
    pub fn name_bms(&mut self, addresses: impl IntoIterator<Item = String>) {
        self.new_bms.extend(addresses);
    }

    pub(crate) fn known(&self) -> Known {
        self.told
            .as_ref()
            .map_or_else(Known::default, |told| Known {
                building: Some(Arc::clone(&told.building)),
                activity: told.activity,
            })
    }

    /// Whether `picture` has something that is not in the file, or not at that time.
    pub(crate) fn is_new(&self, picture: &Picture) -> bool {
        self.told.as_ref().is_none_or(|told| {
            picture.now.step() > told.last
                || picture.points.is_some()
                || !picture.activity.is_empty()
                || !self.new_bms.is_empty()
        })
    }

    /// `picture` must be taken for what [`Self::known`] says.
    pub(crate) fn write(&mut self, picture: Picture, network: &AddressBook) -> io::Result<()> {
        let lists = network.now();
        let silent = picture.silent_devices(network, &lists);
        let network = &lists;
        let step = picture.now.step();
        // All at once, so that hardly ever a part of it is in the file.
        let mut frames = Vec::new();
        let mut has_new_model = false;
        if let Some(told) = &mut self.told {
            let model = match picture.points {
                Some(points) => Some(Model {
                    start: picture.now.start(),
                    ..Model::new(&picture.building, points, lists_of(network))
                }),
                // A device gets its address a moment after it came to the building.
                None if !Arc::ptr_eq(&told.network, network) => Some(Model {
                    network: lists_of(network),
                    ..told.model.clone()
                }),
                None => None,
            };
            if let Some(model) = model {
                let changes = model.changes_since(&told.model);
                has_new_model = changes != ModelChanges::default();
                if has_new_model {
                    add_json(&mut frames, Kind::ModelChanges, step, &changes)?;
                }
                told.building = picture.building;
                told.network = Arc::clone(network);
                told.model = model;
            }
        } else {
            let points = picture.points.unwrap_or_default();
            let model = Model {
                // The run may go on from a saved moment, of another start than the building has
                // now.
                start: picture.now.start(),
                ..Model::new(&picture.building, points, lists_of(network))
            };
            frames.extend(MAGIC);
            frames.extend(FORMAT_VERSION.to_le_bytes());
            let start = Start {
                building: model.name.clone(),
                from: picture.now.date_time(),
                interval: seconds(self.interval.steps()),
            };
            add_frame(&mut frames, Kind::Start, step, &serde_json::to_vec(&start)?)?;
            add_json(&mut frames, Kind::Model, step, &model)?;
            self.told = Some(Told {
                building: picture.building,
                network: Arc::clone(network),
                model,
                points: BTreeMap::new(),
                flows: BTreeMap::new(),
                electricity: BTreeMap::new(),
                activity: 0,
                first: step,
                last: step,
            });
        }
        let told = self
            .told
            .as_mut()
            .expect("it was just made if it was not there");
        told.last = step;
        if !picture.activity.is_empty() {
            told.activity += picture.activity.len();
            let entries = picture.activity.into_iter().map(ActivityEntry::from);
            let entries: Vec<_> = entries.collect();
            add_json(&mut frames, Kind::Activity, step, &entries)?;
        }
        if !self.new_bms.is_empty() {
            add_json(&mut frames, Kind::Bms, step, &self.new_bms)?;
            self.new_bms.clear();
        }

        let is_first = self.in_part == 0;
        if is_first {
            self.stream.reset();
        }
        if is_first || has_new_model {
            // Whoever reads it forgets what is gone from the model. Equipment that comes back
            // can have the same values as before, and they have to be told again.
            told.points.clear();
            told.flows.clear();
            told.electricity.clear();
        }
        let points = told.model.points.iter().map(|it| it.id.clone());
        let values = picture
            .values
            .into_iter()
            .map(|it| rounded_values(it.into()));
        let points = changed(points.zip(values), &mut told.points);
        let flows = picture.flows.into_iter();
        let flows = flows.map(|(id, flow)| (id.to_string(), rounded_flow(flow)));
        let flows = changed(flows, &mut told.flows);
        let electricity = picture.electricity.into_iter();
        let electricity = electricity.map(|(id, flow)| (id.to_string(), flow));
        let electricity = changed(electricity, &mut told.electricity);
        let circuits: Vec<_> = picture.refrigerant_circuits;
        let circuits: Vec<_> = circuits.into_iter().map(rounded_circuit).collect();
        let programs = picture.programs.into_iter().map(|(id, status)| Program {
            // Nobody who watches a recording can start it, and the path would tell where
            // the files of the user are.
            launch: None,
            folder: None,
            new_output: Vec::new(),
            new_messages: Vec::new(),
            ..Program::new(id, status, &mut Default::default())
        });
        let sample = Sample {
            time: picture.now.date_time(),
            seconds: picture.now.seconds(),
            weather: rounded_weather(picture.weather),
            programs: programs.collect(),
            equipment_problems: picture.equipment_problems,
            silent,
            points,
            flows: (!flows.is_empty()).then_some(flows),
            electricity: (!electricity.is_empty()).then_some(electricity),
            tripped: picture.tripped,
            without_power: picture.without_power,
            refrigerant_circuits: (!circuits.is_empty()).then_some(circuits),
            frost: (!picture.frost.is_empty()).then_some(picture.frost),
            cases: (!picture.cases.is_empty()).then_some(picture.cases),
            room_temperatures: Some(picture.room_temperatures),
            people_in_rooms: Some(picture.people_in_rooms),
        };
        let packed = compress(&mut self.stream, &serde_json::to_vec(&sample)?)?;
        let kind = if is_first {
            Kind::FirstSample
        } else {
            Kind::Sample
        };
        add_frame(&mut frames, kind, step, &packed)?;
        self.in_part = (self.in_part + 1) % SAMPLES_IN_PART;
        self.add(&frames)
    }

    /// Says in the file that it is complete. Without this it can be opened just as well,
    /// but a list of recordings does not know how long it is.
    ///
    /// # Errors
    /// If it cannot be written.
    pub fn finish(&mut self) -> io::Result<()> {
        if let Some(told) = &self.told {
            let mut frame = Vec::new();
            add_frame(&mut frame, Kind::End, told.last, &[])?;
            self.add(&frame)?;
        }
        self.out.flush()
    }

    fn add(&mut self, frames: &[u8]) -> io::Result<()> {
        self.out.write_all(frames)?;
        self.bytes += frames.len() as u64;
        Ok(())
    }
}

/// Those of `now` that differ from `before`, which then has them too.
fn changed<K: Clone + Ord, V: Copy + PartialEq>(
    now: impl Iterator<Item = (K, V)>,
    before: &mut BTreeMap<K, V>,
) -> BTreeMap<K, V> {
    let new = now.filter(|(key, value)| before.get(key) != Some(value));
    let new: BTreeMap<_, _> = new.collect();
    before.extend(new.iter().map(|(key, value)| (key.clone(), *value)));
    new
}

fn add_json(
    frames: &mut Vec<u8>,
    kind: Kind,
    step: u64,
    content: &impl Serialize,
) -> io::Result<()> {
    let mut stream = Compress::new(Compression::default(), false);
    let packed = compress(&mut stream, &serde_json::to_vec(content)?)?;
    add_frame(frames, kind, step, &packed)
}

fn add_frame(frames: &mut Vec<u8>, kind: Kind, step: u64, content: &[u8]) -> io::Result<()> {
    let length = u32::try_from(content.len()).map_err(io::Error::other)?;
    let mut head = vec![kind as u8];
    head.extend(step.to_le_bytes());
    head.extend(length.to_le_bytes());
    frames.extend(&head);
    frames.extend(checksum(&head, content).to_le_bytes());
    frames.extend(content);
    Ok(())
}

/// Without the address of this computer on the local network, because a recording can go to
/// others.
fn lists_of(network: &[AddressList]) -> Vec<AddressList> {
    let lists = network.iter().cloned();
    let lists = lists.map(|it| AddressList {
        network_host: None,
        ..it
    });
    lists.collect()
}

fn checksum(head: &[u8], content: &[u8]) -> u32 {
    let mut crc = Crc::new();
    crc.update(head);
    crc.update(content);
    crc.sum()
}

/// Adds `text` to the stream, and gives all that is needed to read it again.
fn compress(stream: &mut Compress, text: &[u8]) -> io::Result<Vec<u8>> {
    let mut packed = Vec::with_capacity(text.len() / 3 + 64);
    let mut left = text;
    loop {
        let before = stream.total_in();
        stream.compress_vec(left, &mut packed, FlushCompress::Sync)?;
        left = &left[(stream.total_in() - before) as usize..];
        // It has more to give as long as it has filled all the room.
        if left.is_empty() && packed.len() < packed.capacity() {
            return Ok(packed);
        }
        packed.reserve(packed.capacity());
    }
}

fn decompress(stream: &mut Decompress, packed: &[u8]) -> io::Result<String> {
    let mut text = Vec::with_capacity(packed.len() * 6 + 64);
    let mut left = packed;
    loop {
        let before = stream.total_in();
        let status = stream.decompress_vec(left, &mut text, FlushDecompress::Sync)?;
        left = &left[(stream.total_in() - before) as usize..];
        let is_full = text.len() == text.capacity();
        if left.is_empty() && !is_full {
            return String::from_utf8(text).map_err(io::Error::other);
        }
        if !is_full && status != Status::Ok {
            return Err(io::Error::from(io::ErrorKind::InvalidData));
        }
        text.reserve(text.capacity());
    }
}

/// With seven digits. The rest is more than the 3D view can show, and would be most of the
/// file.
fn rounded(value: f64) -> f64 {
    const DIGITS: i32 = 7;
    // Less than this is nothing, in every unit that there is.
    if value.abs() < 1e-9 {
        return 0.0;
    }
    let behind_comma = DIGITS - 1 - value.abs().log10().floor() as i32;
    let scale = 10_f64.powi(behind_comma.abs());
    if behind_comma >= 0 {
        (value * scale).round() / scale
    } else {
        (value / scale).round() * scale
    }
}

fn rounded_values(values: PointValues) -> PointValues {
    let round = |value| match value {
        Value::Number(it) => Value::Number(rounded(it)),
        Value::Switch(_) => value,
    };
    PointValues {
        commanded: values.commanded.map(round),
        true_value: values.true_value.map(round),
        measured: values.measured.map(round),
        decider: values.decider,
    }
}

fn rounded_flow(Flow { flow, start, end }: Flow) -> Flow {
    Flow {
        flow: rounded(flow),
        start: rounded(start),
        end: rounded(end),
    }
}

fn rounded_weather(weather: WeatherNow) -> WeatherNow {
    WeatherNow {
        by_hand: weather.by_hand.map(rounded),
        temperature: rounded(weather.temperature),
        humidity: rounded(weather.humidity),
        wind_speed: rounded(weather.wind_speed),
        global_sun: rounded(weather.global_sun),
        direct_sun: rounded(weather.direct_sun),
        diffuse_sun: rounded(weather.diffuse_sun),
        rain: rounded(weather.rain),
        snowfall: rounded(weather.snowfall),
        clouds: rounded(weather.clouds),
        snow_depth: rounded(weather.snow_depth),
        ..weather
    }
}

fn rounded_circuit(mut circuit: RefrigerantCircuit) -> RefrigerantCircuit {
    for place in &mut circuit.places {
        place.pressure = rounded(place.pressure);
        place.enthalpy = rounded(place.enthalpy);
        place.temperature = rounded(place.temperature);
        place.gas_share = rounded(place.gas_share);
    }
    for flow in &mut circuit.flows {
        flow.flow = rounded(flow.flow);
    }
    circuit
}

// Reading.

/// Why a file cannot be opened as a recording.
#[derive(Debug)]
pub enum CannotOpen {
    Io(io::Error),
    NotARecording,
    /// It has a later version of the format than this program knows.
    TooNew,
    /// It was cut off before the end of the first sample.
    Empty,
}

impl fmt::Display for CannotOpen {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "the recording cannot be read: {error}"),
            Self::NotARecording => f.write_str("the file is not a recording"),
            Self::TooNew => f.write_str("the recording is from a newer version of this program"),
            Self::Empty => f.write_str("the recording has no full sample"),
        }
    }
}

impl std::error::Error for CannotOpen {}

impl From<io::Error> for CannotOpen {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

/// What can be said about a recording without reading all of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Summary {
    /// The name of the building.
    pub building: String,
    /// The simulated date and time of the first sample.
    pub from: NaiveDateTime,
    /// The simulated seconds to the last sample. `None` when the recording was not ended.
    pub length: Option<f64>,
}

/// Reads the beginning and the end of a recording.
///
/// # Errors
/// If it is none, or cannot be read.
pub fn summary(path: &Path) -> Result<Summary, CannotOpen> {
    let mut frames = Frames::open(path)?;
    let (first, start) = frames.start()?;
    let mut length = None;
    let end = frames.size.saturating_sub(HEADER as u64);
    if end > frames.at {
        frames.go_to(end)?;
        if let Some(last) = frames.next()?.filter(|it| it.kind == Kind::End) {
            length = Some(seconds(last.step.saturating_sub(first)));
        }
    }
    Ok(Summary {
        building: start.building,
        from: start.from,
        length,
    })
}

/// A recording that is open. It has everything but the samples in memory.
#[derive(Debug)]
pub struct RunFile {
    path: PathBuf,
    interval: f64,
    model: Json,
    changes: Vec<RecordedChange>,
    activity: Vec<RecordedActivity>,
    bms: Vec<String>,
    parts: Vec<Part>,
    last: u64,
    is_complete: bool,
}

/// Where a part is in the file, in bytes.
#[derive(Clone, Copy, Debug)]
struct Part {
    first: u64,
    from: u64,
    to: u64,
}

/// What came since the last full sample. It only counts with the next one.
#[derive(Default)]
struct Waiting {
    changes: Vec<RecordedChange>,
    activity: Vec<RecordedActivity>,
    bms: Vec<String>,
}

impl RunFile {
    /// Opens a recording. One that was cut off ends with its last full sample.
    ///
    /// # Errors
    /// If it is no recording, or has not even one sample.
    pub fn open(path: &Path) -> Result<Self, CannotOpen> {
        let mut frames = Frames::open(path)?;
        let (_, start) = frames.start()?;
        let model = frames.next()?.filter(|it| it.kind == Kind::Model);
        let mut file = Self {
            path: path.to_owned(),
            interval: start.interval,
            model: model.ok_or(CannotOpen::Empty)?.json()?,
            changes: Vec::new(),
            activity: Vec::new(),
            bms: Vec::new(),
            parts: Vec::new(),
            last: 0,
            is_complete: false,
        };
        let mut waiting = Waiting::default();
        let mut from = frames.at;
        while let Some(frame) = frames.next()? {
            let seconds = seconds(frame.step);
            match frame.kind {
                Kind::ModelChanges => waiting.changes.push(RecordedChange {
                    seconds,
                    model: frame.json()?,
                }),
                Kind::Activity => waiting.activity.push(RecordedActivity {
                    seconds,
                    entries: frame.json()?,
                }),
                Kind::Bms => {
                    let addresses = frame.json()?;
                    let addresses: Vec<String> =
                        serde_json::from_str(addresses.text()).map_err(io::Error::from)?;
                    waiting.bms.extend(addresses);
                }
                Kind::FirstSample | Kind::Sample => {
                    if frame.kind == Kind::FirstSample {
                        file.parts.push(Part {
                            first: frame.step,
                            from,
                            to: from,
                        });
                    }
                    let part = file.parts.last_mut().ok_or(CannotOpen::NotARecording)?;
                    part.to = frames.at;
                    file.last = frame.step;
                    file.changes.append(&mut waiting.changes);
                    file.activity.append(&mut waiting.activity);
                    file.bms.append(&mut waiting.bms);
                    from = frames.at;
                }
                Kind::End => {
                    file.is_complete = true;
                    break;
                }
                Kind::Start | Kind::Model => return Err(CannotOpen::NotARecording),
            }
        }
        if file.parts.is_empty() {
            return Err(CannotOpen::Empty);
        }
        let addresses: BTreeSet<_> = file.bms.drain(..).collect();
        file.bms = addresses.into_iter().collect();
        Ok(file)
    }

    /// The simulated seconds from one sample to the next.
    pub fn interval(&self) -> f64 {
        self.interval
    }

    /// The simulated seconds since the start of the run at the first sample.
    pub fn first(&self) -> f64 {
        self.parts.first().map_or(0.0, |it| seconds(it.first))
    }

    /// The same at the last full sample.
    pub fn last(&self) -> f64 {
        seconds(self.last)
    }

    /// Whether the recording was ended, and not cut off.
    pub fn is_complete(&self) -> bool {
        self.is_complete
    }

    /// The model at the first sample.
    pub fn model(&self) -> &Json {
        &self.model
    }

    /// How the model changed after that, the oldest first.
    pub fn changes(&self) -> &[RecordedChange] {
        &self.changes
    }

    /// The activity list, the oldest first.
    pub fn activity(&self) -> &[RecordedActivity] {
        &self.activity
    }

    /// The addresses that the BMS wrote from.
    pub fn bms(&self) -> &[String] {
        &self.bms
    }

    /// The seconds at which each part begins.
    pub fn parts(&self) -> impl Iterator<Item = f64> {
        self.parts.iter().map(|it| seconds(it.first))
    }

    /// The part that has the building at this time: the last one that does not begin
    /// after it.
    pub fn part_at(&self, seconds: f64) -> usize {
        let begun = self.parts().take_while(|&it| it <= seconds).count();
        begun.saturating_sub(1)
    }

    /// The samples of a part, the oldest first. The first one has every value, and each
    /// other one what changed since the one before it. `None` when there is no such part.
    ///
    /// # Errors
    /// If the file cannot be read any more.
    pub fn read(&self, part: usize) -> io::Result<Option<Vec<Json>>> {
        let Some(&Part { from, to, .. }) = self.parts.get(part) else {
            return Ok(None);
        };
        let mut frames = Frames::open(&self.path).map_err(io::Error::other)?;
        frames.go_to(from)?;
        frames.size = to;
        let mut stream = Decompress::new(false);
        let mut samples = Vec::new();
        while let Some(frame) = frames.next()? {
            if matches!(frame.kind, Kind::FirstSample | Kind::Sample) {
                let text = decompress(&mut stream, &frame.content)?;
                samples.push(Json::new(text)?);
            }
        }
        Ok(Some(samples))
    }
}

/// Goes through a file frame by frame.
struct Frames {
    file: BufReader<File>,
    at: u64,
    /// Nothing is read from here on.
    size: u64,
}

struct Frame {
    kind: Kind,
    step: u64,
    content: Vec<u8>,
}

impl Frame {
    fn json(&self) -> io::Result<Json> {
        let text = decompress(&mut Decompress::new(false), &self.content)?;
        Ok(Json::new(text)?)
    }
}

impl Frames {
    /// Begins at the first frame.
    fn open(path: &Path) -> Result<Self, CannotOpen> {
        const BEFORE_FRAMES: usize = MAGIC.len() + size_of::<u16>();

        let file = File::open(path)?;
        let size = file.metadata()?.len();
        let mut file = BufReader::with_capacity(1 << 16, file);
        let mut head = [0; BEFORE_FRAMES];
        if size < head.len() as u64 {
            return Err(CannotOpen::NotARecording);
        }
        file.read_exact(&mut head)?;
        let (magic, version) = head.split_at(MAGIC.len());
        if magic != MAGIC {
            return Err(CannotOpen::NotARecording);
        }
        if version != FORMAT_VERSION.to_le_bytes() {
            return Err(CannotOpen::TooNew);
        }
        Ok(Self {
            file,
            at: BEFORE_FRAMES as u64,
            size,
        })
    }

    /// Reads what every recording begins with, and the step of its first sample.
    fn start(&mut self) -> Result<(u64, Start), CannotOpen> {
        let frame = self.next()?.filter(|it| it.kind == Kind::Start);
        let frame = frame.ok_or(CannotOpen::Empty)?;
        let start = serde_json::from_slice(&frame.content).map_err(io::Error::from)?;
        Ok((frame.step, start))
    }

    fn go_to(&mut self, at: u64) -> io::Result<()> {
        self.file.seek(SeekFrom::Start(at))?;
        self.at = at;
        Ok(())
    }

    /// `None` at the end, and also where the file was cut off or is damaged.
    fn next(&mut self) -> io::Result<Option<Frame>> {
        let left = self.size.saturating_sub(self.at);
        if left < HEADER as u64 {
            return Ok(None);
        }
        let mut head = [0; HEADER];
        self.file.read_exact(&mut head)?;
        let (head, sum) = head.split_at(HEADER - 4);
        let number = |from: usize, to: usize| {
            let bytes = head[from..to].iter().rev();
            bytes.fold(0, |number, &byte| number << 8 | u64::from(byte))
        };
        let (step, length) = (number(1, 9), number(9, 13));
        let Some(kind) = Kind::from_byte(head[0]) else {
            return Ok(None);
        };
        if left - (HEADER as u64) < length {
            return Ok(None);
        }
        let mut content = vec![0; length as usize];
        self.file.read_exact(&mut content)?;
        if checksum(head, &content).to_le_bytes() != sum {
            return Ok(None);
        }
        self.at += HEADER as u64 + length;
        Ok(Some(Frame {
            kind,
            step,
            content,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_keep_seven_digits() {
        for (value, expected) in [
            (0.0, 0.0),
            (1e-12, 0.0),
            (21.3, 21.3),
            (-13.3, -13.3),
            (80.0, 80.0),
            (0.1, 0.1),
            (21.123_456_789, 21.123_46),
            (-0.001_234_567_89, -0.001_234_568),
            (99.999_999_9, 100.0),
            (123_456_789.0, 123_456_800.0),
        ] {
            assert_eq!(rounded(value), expected, "{value}");
        }
    }

    #[test]
    fn every_text_of_a_stream_can_be_read_before_the_next_one() {
        let mut packing = Compress::new(Compression::default(), false);
        let mut reading = Decompress::new(false);
        // The last one is hard to compress, and longer than the room that is made at first.
        let hard: String = (0..40_000_u64)
            .map(|it| char::from(b' ' + (it.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 58) as u8))
            .collect();
        for text in ["one", "", "one two", &"three ".repeat(9_000), &hard] {
            let packed = compress(&mut packing, text.as_bytes()).expect("it should fit");
            assert_eq!(decompress(&mut reading, &packed).expect("a text"), text);
        }
    }
}
