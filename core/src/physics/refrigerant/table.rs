//! What a refrigerant is like at a pressure and an enthalpy, from a table.
//!
//! The tables are made with `scripts/make-refrigerant-tables.py`, which also says
//! how they are laid out. A row has one pressure. Its columns are at fixed shares of
//! the way from a near end, where liquid and gas meet, to a far end. Between rows and
//! columns the values follow straight lines, and the slopes that are given here are
//! those of the same lines.

use serde::Deserialize;
use serde_json::Value as Json;

use crate::model::moment::{Stored, stored};

/// The version of the table format that this program reads.
const FORMAT_VERSION: u32 = 1;

/// 0 °C, in K.
pub const KELVIN: f64 = 273.15;

/// The file.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    format_version: u32,
    name: String,
    designation: String,
    #[expect(dead_code, reason = "for people")]
    source: String,
    #[expect(dead_code, reason = "for people")]
    units: String,
    range: RangeInFile,
    critical: Critical,
    gas_constant: f64,
    pressures: Vec<f64>,
    liquid: RegionInFile,
    gas: RegionInFile,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RangeInFile {
    lowest_pressure: f64,
    highest_pressure: f64,
    lowest_temperature: f64,
    highest_temperature: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RegionInFile {
    shares: Vec<f64>,
    near_enthalpy: Vec<f64>,
    far_enthalpy: Vec<f64>,
    temperature: Vec<Vec<f64>>,
    volume: Vec<Vec<f64>>,
    entropy: Vec<Vec<f64>>,
}

/// Where liquid and gas become one.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Critical {
    /// Pa.
    pub pressure: f64,
    /// °C.
    pub temperature: f64,
}

/// A refrigerant with its properties.
#[derive(Clone, Debug)]
pub struct Refrigerant {
    name: String,
    designation: String,
    critical: Critical,
    /// In °C, at the far end of the liquid and of the gas.
    temperatures: (f64, f64),
    /// J/(kg·K).
    gas_constant: f64,
    /// Pa, the lowest first.
    pressures: Vec<f64>,
    /// Their natural logarithms.
    logarithms: Vec<f64>,
    liquid: Region,
    gas: Region,
}

/// Liquid or gas, in the rows of the refrigerant.
#[derive(Clone, Debug)]
struct Region {
    shares: Vec<f64>,
    near: Vec<f64>,
    far: Vec<f64>,
    /// Row by row. For gas, the volume is multiplied by the pressure, and the entropy
    /// has the logarithm of the pressure taken out. Both are then almost straight.
    cells: Vec<Cell>,
}

#[derive(Clone, Copy, Debug)]
struct Cell {
    temperature: f64,
    volume: f64,
    entropy: f64,
}

/// What a refrigerant is.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Phase {
    Liquid,
    /// Boiling or condensing.
    Mixture,
    Gas,
    /// Above the critical pressure, where liquid and gas are one.
    Supercritical,
}

/// Refrigerant at one pressure and one enthalpy.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct State {
    /// Pa.
    pub pressure: f64,
    /// J/kg, counted from the same state as in the table.
    pub enthalpy: f64,
    /// °C.
    pub temperature: f64,
    /// m³/kg.
    pub volume: f64,
    /// J/(kg·K).
    pub entropy: f64,
    pub phase: Phase,
    /// The share of the mass that is gas, from 0 to 1. Above the critical pressure it
    /// is 0 or 1, for the side of the critical density.
    pub gas_share: f64,
    pub(super) slopes: Slopes,
}

/// How a state changes with its pressure and its enthalpy.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Slopes {
    pub volume_with_pressure: f64,
    pub volume_with_enthalpy: f64,
    pub temperature_with_pressure: f64,
    pub temperature_with_enthalpy: f64,
}

// All of it is saved, although it follows from the pressure and the enthalpy: so nothing can
// change in the last digit when it is worked out again.
stored!(State: pressure, enthalpy, temperature, volume, entropy, phase, gas_share, slopes);
stored!(
    Slopes: volume_with_pressure,
    volume_with_enthalpy,
    temperature_with_pressure,
    temperature_with_enthalpy
);

impl Stored for Phase {
    fn store(&self) -> Json {
        match self {
            Self::Liquid => "liquid",
            Self::Mixture => "mixture",
            Self::Gas => "gas",
            Self::Supercritical => "supercritical",
        }
        .into()
    }

    fn read(json: &Json) -> Option<Self> {
        Some(match json.as_str()? {
            "liquid" => Self::Liquid,
            "mixture" => Self::Mixture,
            "gas" => Self::Gas,
            "supercritical" => Self::Supercritical,
            _ => return None,
        })
    }
}

/// Liquid and gas that are in balance with each other.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Saturation {
    /// °C.
    pub temperature: f64,
    /// J/kg.
    pub liquid_enthalpy: f64,
    pub gas_enthalpy: f64,
    /// m³/kg.
    pub liquid_volume: f64,
    pub gas_volume: f64,
}

/// A place between two rows.
#[derive(Clone, Copy)]
struct Row {
    index: usize,
    /// Of the pressure, and at least that of the lowest one.
    logarithm: f64,
    /// How far it is on the way to the next one.
    share: f64,
    /// How `share` changes with the pressure.
    slope: f64,
}

/// A value, and how it changes with the pressure and the enthalpy.
#[derive(Clone, Copy)]
struct Line {
    value: f64,
    with_pressure: f64,
    with_enthalpy: f64,
}

impl Refrigerant {
    /// Reads a table.
    ///
    /// # Errors
    /// What is wrong with it.
    pub fn read(text: &str) -> Result<Self, String> {
        let file: File = serde_json::from_str(text).map_err(|error| error.to_string())?;
        if file.format_version != FORMAT_VERSION {
            return Err(format!(
                "the table has format version {}, but this program reads version {FORMAT_VERSION}",
                file.format_version
            ));
        }
        let rises = |it: &[f64]| it.len() >= 2 && it.windows(2).all(|it| it[0] < it[1]);
        let pressures = file.pressures;
        if !rises(&pressures) || pressures[0] <= 0.0 {
            return Err("the pressures must rise".to_owned());
        }
        if [pressures[0], pressures[pressures.len() - 1]]
            != [file.range.lowest_pressure, file.range.highest_pressure]
        {
            return Err("the pressures must be those of the range".to_owned());
        }
        let logarithms: Vec<_> = pressures.iter().map(|it| it.ln()).collect();
        let region = |region: RegionInFile, straight: &dyn Fn(usize, Cell) -> Cell| {
            let (rows, columns) = (pressures.len(), region.shares.len());
            let is_whole =
                |it: &Vec<Vec<f64>>| it.len() == rows && it.iter().all(|row| row.len() == columns);
            let lists = [&region.temperature, &region.volume, &region.entropy];
            if !rises(&region.shares)
                || (region.shares[0], region.shares[columns - 1]) != (0.0, 1.0)
                || region.near_enthalpy.len() != rows
                || region.far_enthalpy.len() != rows
                || !lists.into_iter().all(is_whole)
            {
                return Err("the table is not whole".to_owned());
            }
            let mut cells = Vec::with_capacity(rows * columns);
            for row in 0..rows {
                for column in 0..columns {
                    let cell = Cell {
                        temperature: region.temperature[row][column],
                        volume: region.volume[row][column],
                        entropy: region.entropy[row][column],
                    };
                    cells.push(straight(row, cell));
                }
            }
            Ok(Region {
                shares: region.shares,
                near: region.near_enthalpy,
                far: region.far_enthalpy,
                cells,
            })
        };
        Ok(Self {
            liquid: region(file.liquid, &|_, cell| cell)?,
            gas: region(file.gas, &|row, cell| Cell {
                volume: cell.volume * pressures[row],
                entropy: cell.entropy + file.gas_constant * logarithms[row],
                ..cell
            })?,
            name: file.name,
            designation: file.designation,
            critical: file.critical,
            temperatures: (
                file.range.lowest_temperature,
                file.range.highest_temperature,
            ),
            gas_constant: file.gas_constant,
            pressures,
            logarithms,
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// Its number in the standard ISO 817.
    pub fn designation(&self) -> &str {
        &self.designation
    }

    pub fn critical(&self) -> Critical {
        self.critical
    }

    /// The lowest and the highest pressure in the table, in Pa.
    pub fn pressures(&self) -> (f64, f64) {
        (self.pressures[0], self.pressures[self.pressures.len() - 1])
    }

    /// The lowest and the highest temperature in the table, in °C.
    pub fn temperatures(&self) -> (f64, f64) {
        self.temperatures
    }

    /// The lowest and the highest enthalpy in the table at `pressure`, in J/kg.
    pub fn enthalpies(&self, pressure: f64) -> (f64, f64) {
        let row = self.row(pressure);
        (row.between(&self.liquid.far), row.between(&self.gas.far))
    }

    /// Whether the table has this state.
    pub fn contains(&self, pressure: f64, enthalpy: f64) -> bool {
        let (lowest, highest) = self.pressures();
        let (least, most) = self.enthalpies(pressure);
        (lowest..=highest).contains(&pressure) && (least..=most).contains(&enthalpy)
    }

    /// The state at `pressure` in Pa and `enthalpy` in J/kg. Outside the table it is
    /// the nearest one in it.
    pub fn state(&self, pressure: f64, enthalpy: f64) -> State {
        let (lowest, highest) = self.pressures();
        let pressure = pressure.clamp(lowest, highest);
        self.state_in(self.row(pressure), pressure, enthalpy)
    }

    /// The same, but `None` when the table does not [contain](Self::contains) it.
    pub(super) fn state_inside(&self, pressure: f64, enthalpy: f64) -> Option<State> {
        let (lowest, highest) = self.pressures();
        if !(lowest..=highest).contains(&pressure) {
            return None;
        }
        let row = self.row(pressure);
        let (least, most) = (row.between(&self.liquid.far), row.between(&self.gas.far));
        let is_inside = (least..=most).contains(&enthalpy);
        is_inside.then(|| self.state_in(row, pressure, enthalpy))
    }

    /// `row` is that of the pressure, which the table has.
    fn state_in(&self, row: Row, pressure: f64, enthalpy: f64) -> State {
        let (liquid, gas) = (row.line(&self.liquid.near), row.line(&self.gas.near));
        let is_above = pressure >= self.critical.pressure;
        if liquid.value < enthalpy && enthalpy < gas.value && !is_above {
            return self.mixture(row, pressure, enthalpy, liquid, gas);
        }

        let is_gas = enthalpy >= gas.value;
        let region = if is_gas { &self.gas } else { &self.liquid };
        let [temperature, volume, entropy, bounded] = region.at(row, enthalpy);
        let (volume, entropy) = if is_gas {
            let constant = self.gas_constant;
            (
                Line {
                    value: volume.value / pressure,
                    with_pressure: (volume.with_pressure - volume.value / pressure) / pressure,
                    with_enthalpy: volume.with_enthalpy / pressure,
                },
                entropy.value - constant * row.logarithm,
            )
        } else {
            (volume, entropy.value)
        };
        State {
            pressure,
            enthalpy: bounded.value,
            temperature: temperature.value,
            volume: volume.value,
            entropy,
            phase: match (is_above, is_gas) {
                (true, _) => Phase::Supercritical,
                (false, true) => Phase::Gas,
                (false, false) => Phase::Liquid,
            },
            gas_share: if is_gas { 1.0 } else { 0.0 },
            slopes: Slopes {
                volume_with_pressure: volume.with_pressure,
                volume_with_enthalpy: volume.with_enthalpy,
                temperature_with_pressure: temperature.with_pressure,
                temperature_with_enthalpy: temperature.with_enthalpy,
            },
        }
    }

    /// Between the near ends everything is a mixture of the two.
    fn mixture(&self, row: Row, pressure: f64, enthalpy: f64, liquid: Line, gas: Line) -> State {
        let latent = gas.value - liquid.value;
        let gas_share = (enthalpy - liquid.value) / latent;
        let share_with_pressure = -(liquid.with_pressure
            + gas_share * (gas.with_pressure - liquid.with_pressure))
            / latent;

        let temperature = row.line_of(&self.liquid, |it| it.temperature);
        let small = row.line_of(&self.liquid, |it| it.volume);
        let large = row.line_of(&self.gas, |it| it.volume);
        let large = Line {
            value: large.value / pressure,
            with_pressure: (large.with_pressure - large.value / pressure) / pressure,
            with_enthalpy: 0.0,
        };
        let difference = large.value - small.value;
        let least = row.line_of(&self.liquid, |it| it.entropy).value;
        let most = row.line_of(&self.gas, |it| it.entropy).value;
        let most = most - self.gas_constant * row.logarithm;
        State {
            pressure,
            enthalpy,
            temperature: temperature.value,
            volume: small.value + gas_share * difference,
            entropy: least + gas_share * (most - least),
            phase: Phase::Mixture,
            gas_share,
            slopes: Slopes {
                volume_with_pressure: small.with_pressure
                    + gas_share * (large.with_pressure - small.with_pressure)
                    + share_with_pressure * difference,
                volume_with_enthalpy: difference / latent,
                temperature_with_pressure: temperature.with_pressure,
                temperature_with_enthalpy: 0.0,
            },
        }
    }

    /// Liquid and gas in balance at `pressure`. Above the critical pressure both are
    /// the state that has the critical density.
    pub fn saturation(&self, pressure: f64) -> Saturation {
        let row = self.row(pressure);
        let gas_volume = row.line_of(&self.gas, |it| it.volume).value;
        Saturation {
            temperature: row.line_of(&self.liquid, |it| it.temperature).value,
            liquid_enthalpy: row.between(&self.liquid.near),
            gas_enthalpy: row.between(&self.gas.near),
            liquid_volume: row.line_of(&self.liquid, |it| it.volume).value,
            gas_volume: gas_volume / pressure,
        }
    }

    /// The pressure at which it boils at `temperature` in °C. `None` when the table
    /// has no such pressure.
    pub fn boiling_pressure(&self, temperature: f64) -> Option<f64> {
        let (mut low, mut high) = (self.pressures[0], self.critical.pressure);
        let boils = |pressure| self.saturation(pressure).temperature;
        if !(boils(low)..=boils(high)).contains(&temperature) {
            return None;
        }
        for _ in 0..60 {
            let middle = f64::midpoint(low, high);
            if boils(middle) < temperature {
                low = middle;
            } else {
                high = middle;
            }
        }
        Some(high)
    }

    /// The enthalpy of the liquid or the gas that has `temperature` in °C at
    /// `pressure`. Where it boils, it is that of the gas.
    pub fn enthalpy_at(&self, pressure: f64, temperature: f64) -> f64 {
        let near = self.saturation(pressure);
        let (least, most) = self.enthalpies(pressure);
        let (mut low, mut high) = if temperature < near.temperature {
            (least, near.liquid_enthalpy)
        } else {
            (near.gas_enthalpy, most)
        };
        for _ in 0..60 {
            let middle = f64::midpoint(low, high);
            if self.state(pressure, middle).temperature < temperature {
                low = middle;
            } else {
                high = middle;
            }
        }
        high
    }

    /// The state at `pressure` that has the same entropy as `from`, as after an ideal
    /// compression.
    pub fn compressed(&self, from: &State, pressure: f64) -> State {
        let row = self.row(pressure);
        let logarithm = self.gas_constant * pressure.ln();
        let gas_entropy = from.entropy + logarithm;
        let least_gas = row.line_of(&self.gas, |it| it.entropy).value;
        let enthalpy = if gas_entropy >= least_gas {
            self.gas.enthalpy_with(row, gas_entropy)
        } else {
            let liquid = row.line_of(&self.liquid, |it| it.entropy).value;
            if from.entropy <= liquid {
                self.liquid.enthalpy_with(row, from.entropy)
            } else {
                let (near, far) = (row.between(&self.liquid.near), row.between(&self.gas.near));
                near + (from.entropy - liquid) / (least_gas - logarithm - liquid) * (far - near)
            }
        };
        self.state(pressure, enthalpy)
    }

    fn row(&self, pressure: f64) -> Row {
        let above = self.pressures.partition_point(|it| *it <= pressure);
        let index = above.clamp(1, self.pressures.len() - 1) - 1;
        let (low, high) = (self.logarithms[index], self.logarithms[index + 1]);
        let logarithm = pressure.max(self.pressures[0]).ln();
        let share = (logarithm - low) / (high - low);
        Row {
            index,
            logarithm,
            share: share.min(1.0),
            slope: 1.0 / ((high - low) * pressure),
        }
    }
}

impl Row {
    fn between(self, rows: &[f64]) -> f64 {
        self.line(rows).value
    }

    fn line(self, rows: &[f64]) -> Line {
        self.along(rows[self.index], rows[self.index + 1])
    }

    fn along(self, low: f64, high: f64) -> Line {
        Line {
            value: low + self.share * (high - low),
            with_pressure: (high - low) * self.slope,
            with_enthalpy: 0.0,
        }
    }

    /// A value at the near end of `region`.
    fn line_of(self, region: &Region, value: impl Fn(&Cell) -> f64) -> Line {
        let columns = region.shares.len();
        let cell = |row: usize| value(&region.cells[row * columns]);
        self.along(cell(self.index), cell(self.index + 1))
    }
}

impl Region {
    /// Temperature, volume, entropy and the enthalpy itself, bounded by the ends.
    fn at(&self, row: Row, enthalpy: f64) -> [Line; 4] {
        let (near, far) = (row.line(&self.near), row.line(&self.far));
        let width = far.value - near.value;
        let share = ((enthalpy - near.value) / width).clamp(0.0, 1.0);
        let share_with_pressure =
            -(near.with_pressure + share * (far.with_pressure - near.with_pressure)) / width;

        let columns = self.shares.len();
        let column = self.shares.partition_point(|it| *it <= share);
        let column = column.clamp(1, columns - 1) - 1;
        let step = self.shares[column + 1] - self.shares[column];
        let along = (share - self.shares[column]) / step;

        let low = &self.cells[row.index * columns + column..][..2];
        let high = &self.cells[(row.index + 1) * columns + column..][..2];
        let line = |value: fn(&Cell) -> f64| {
            let first = row.along(value(&low[0]), value(&high[0]));
            let second = row.along(value(&low[1]), value(&high[1]));
            let with_share = (second.value - first.value) / step;
            Line {
                value: first.value + along * (second.value - first.value),
                with_pressure: first.with_pressure
                    + along * (second.with_pressure - first.with_pressure)
                    + with_share * share_with_pressure,
                with_enthalpy: with_share / width,
            }
        };
        [
            line(|it| it.temperature),
            line(|it| it.volume),
            line(|it| it.entropy),
            Line {
                value: near.value + share * width,
                with_pressure: 0.0,
                with_enthalpy: 1.0,
            },
        ]
    }

    /// The enthalpy at which the entropy is `entropy`, as it is kept in the cells.
    fn enthalpy_with(&self, row: Row, entropy: f64) -> f64 {
        let columns = self.shares.len();
        let at = |column: usize| {
            let cell = |row: usize| self.cells[row * columns + column].entropy;
            row.along(cell(row.index), cell(row.index + 1)).value
        };
        // Along a row it rises with the enthalpy: towards the far end for gas, and
        // away from it for liquid.
        let rises = at(columns - 1) > at(0);
        let (mut low, mut high) = (0, columns - 1);
        while high - low > 1 {
            let middle = usize::midpoint(low, high);
            if (at(middle) <= entropy) == rises {
                low = middle;
            } else {
                high = middle;
            }
        }
        let along = (entropy - at(low)) / (at(high) - at(low));
        let share =
            self.shares[low] + along.clamp(0.0, 1.0) * (self.shares[high] - self.shares[low]);
        let (near, far) = (row.between(&self.near), row.between(&self.far));
        near + share * (far - near)
    }
}
