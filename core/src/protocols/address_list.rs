use std::fmt;
use std::io::{self, Write};
use std::net::Ipv4Addr;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::model::Id;
use crate::model::values::ValueKind;
use crate::points::Access;

/// What someone needs to connect a program to a device.
#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
pub struct AddressList {
    pub device: Id,
    pub name: String,
    /// For example `modbus-tcp`.
    pub protocol: &'static str,
    pub host: Ipv4Addr,
    pub port: u16,
    /// Whether the program that is its controller answers there itself. It is left out
    /// when the simulator answers for the device.
    #[serde(skip_serializing_if = "is_false")]
    pub own_server: bool,
    pub points: Vec<PointAddress>,
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde asks for it")]
fn is_false(it: &bool) -> bool {
    !it
}

/// Where a point is, and how to understand what is read there. So far this has
/// what Modbus needs.
#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
pub struct PointAddress {
    pub point: Id,
    pub access: Access,
    pub table: Table,
    /// The number that people and most programs use, from 30001 or 40001.
    pub register: u32,
    /// The number that is sent, from 0 in each table.
    pub address: u16,
    /// How the 16 bits are to be read.
    pub data_type: &'static str,
    /// `number` or `switch`. A switch is 0 for off and 1 for on.
    pub kind: &'static str,
    /// The value is what the register holds times this.
    pub scale: f64,
    /// A switch has none.
    pub unit: Option<String>,
    /// The smallest value, in `unit`.
    pub min: f64,
    /// The largest value, in `unit`.
    pub max: f64,
}

/// A table of Modbus registers. Each has addresses of its own.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Table {
    /// Input registers, which can only be read.
    Input,
    /// Holding registers, which can be read and written.
    Holding,
}

impl fmt::Display for Table {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Input => "input",
            Self::Holding => "holding",
        })
    }
}

impl PointAddress {
    /// The kind, the unit and the range that a value has.
    pub(super) fn describe(kind: &ValueKind) -> (&'static str, Option<String>, f64, f64) {
        match kind {
            ValueKind::Number { unit, min, max } => ("number", Some(unit.clone()), *min, *max),
            ValueKind::Switch => ("switch", None, 0.0, 1.0),
        }
    }
}

/// Writes a header and one row for each point of these devices.
///
/// # Errors
/// If `out` cannot be written to.
pub fn write_csv<'a>(
    lists: impl IntoIterator<Item = &'a AddressList>,
    mut out: impl Write,
) -> io::Result<()> {
    writeln!(
        out,
        "device,name,protocol,host,port,point,access,table,register,address,data_type,kind,scale,unit,min,max"
    )?;
    for list in lists {
        let AddressList {
            device,
            name,
            protocol,
            host,
            port,
            points,
            // It makes no difference to whoever connects.
            own_server: _,
        } = list;
        let name = cell(name);
        for it in points {
            let access = match it.access {
                Access::Read => "read",
                Access::ReadWrite => "read-write",
            };
            write!(
                out,
                "{device},{name},{protocol},{host},{port},{},{access},",
                it.point
            )?;
            write!(
                out,
                "{},{},{},{},{},",
                it.table, it.register, it.address, it.data_type, it.kind
            )?;
            let unit = cell(it.unit.as_deref().unwrap_or_default());
            writeln!(out, "{},{unit},{},{}", it.scale, it.min, it.max)?;
        }
    }
    Ok(())
}

/// Writes one device, or a list of them, so that a person can read it too.
///
/// # Errors
/// If `out` cannot be written to.
pub fn write_json(addresses: &(impl Serialize + ?Sized), mut out: impl Write) -> io::Result<()> {
    serde_json::to_writer_pretty(&mut out, addresses)?;
    writeln!(out)
}

/// Text that someone chose, in quotes if a CSV file needs them.
///
/// A building can come from someone else, and a spreadsheet would run a cell that
/// looks like a formula. An apostrophe in front makes it plain text there. In many
/// countries a spreadsheet splits at semicolons, also inside these quotes, so none
/// is left that could start a cell of its own. The JSON has the exact text.
fn cell(text: &str) -> String {
    let harmless = |c: char| match c {
        ';' => ',',
        c if c.is_control() => ' ',
        c => c,
    };
    let mut text: String = text.chars().map(harmless).collect();
    if text.trim_start().starts_with(['=', '+', '-', '@']) {
        text.insert(0, '\'');
    }
    if text.contains([',', '"']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text
    }
}

#[cfg(test)]
mod tests {
    use super::cell;

    #[test]
    fn a_cell_is_quoted_only_when_it_must_be() {
        assert_eq!(cell("Air handling unit"), "Air handling unit");
        assert_eq!(cell("Unit 1, \"north\""), "\"Unit 1, \"\"north\"\"\"");
    }

    #[test]
    fn a_spreadsheet_does_not_run_a_cell() {
        for text in ["=1+1", "+1", "-1", "@SUM(A1)", " =1"] {
            assert_eq!(cell(text), format!("'{text}"));
        }
        assert_eq!(cell("\t=1"), "' =1");
        assert_eq!(cell("=A1,\"x\""), "\"'=A1,\"\"x\"\"\"");
    }

    #[test]
    fn a_name_cannot_start_another_cell_or_row() {
        assert_eq!(cell("Unit;=1+1"), "\"Unit,=1+1\"");
        assert_eq!(cell("Unit\t=1+1"), "Unit =1+1");
        assert_eq!(cell("Unit\r\n=1+1"), "Unit  =1+1");
    }
}
