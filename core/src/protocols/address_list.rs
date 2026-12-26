use std::fmt;
use std::io::{self, Write};
use std::net::Ipv4Addr;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::equipment::description::ProtocolName;
use crate::model::Id;
use crate::model::values::ValueKind;
use crate::points::Access;

/// What someone needs to connect a program to a device.
#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
pub struct AddressList {
    pub device: Id,
    pub name: String,
    pub protocol: ProtocolName,
    /// Where programs on this computer find it.
    pub host: Ipv4Addr,
    /// Where others on the local network find it, at the same port. It is left out when they
    /// cannot.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub network_host: Option<Ipv4Addr>,
    pub port: u16,
    /// The number of a BACnet device. They all have the same host and port, which are
    /// those of the router in front of them. It is left out for other protocols.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_number: Option<u32>,
    /// The unit number of a device behind a Modbus gateway. All devices there have the same
    /// host and port, which are those of the gateway. It is left out for a device with a port
    /// of its own, which answers to any unit number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit_number: Option<u8>,
    /// The gateway that the device is behind. It is left out for others.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gateway: Option<Id>,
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

/// Where a point is, and how to understand what is read there.
#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
pub struct PointAddress {
    pub point: Id,
    pub access: Access,
    #[serde(flatten)]
    pub place: Place,
    /// `number` or `switch`. A switch is 0 for off and 1 for on.
    pub kind: &'static str,
    /// A switch has none.
    pub unit: Option<String>,
    /// The smallest value, in `unit`.
    pub min: f64,
    /// The largest value, in `unit`.
    pub max: f64,
    /// What 1, 2 and so on mean, for a choice between states. It is left out for others.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub states: Vec<String>,
}

/// Where a point is in a device.
#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Place {
    /// Over Modbus.
    Register {
        table: Table,
        /// The number that people and most programs use, from 30001 or 40001.
        register: u32,
        /// The number that is sent, from 0 in each table.
        address: u16,
        /// How the 16 bits are to be read.
        data_type: &'static str,
        /// The value is what the register holds times this.
        scale: f64,
    },
    /// Over BACnet. The value is its present value.
    Object {
        /// For example `analog-input`.
        object_type: &'static str,
        /// The number of the object, from 1 for each type.
        instance: u32,
    },
    /// Over OPC UA.
    Node {
        /// For example `ns=2;s=supply-air`.
        node_id: String,
        /// `Double`, `UInt32` or `Boolean`.
        data_type: &'static str,
    },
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

impl AddressList {
    /// The list for a program on another computer. `None` when that cannot reach the device.
    pub fn for_others(&self) -> Option<Self> {
        Some(Self {
            host: self.network_host?,
            network_host: None,
            ..self.clone()
        })
    }
}

impl PointAddress {
    pub(super) fn new(point: &Id, access: Access, kind: &ValueKind, place: Place) -> Self {
        let states = kind.states().to_vec();
        let (kind, unit, min, max) = match kind {
            ValueKind::Number { unit, min, max, .. } => ("number", Some(unit.clone()), *min, *max),
            ValueKind::Switch => ("switch", None, 0.0, 1.0),
        };
        Self {
            point: point.clone(),
            access,
            place,
            kind,
            unit,
            min,
            max,
            states,
        }
    }
}

/// Writes a header and one row for each point of these devices. What another protocol needs is
/// empty.
///
/// # Errors
/// If `out` cannot be written to.
pub fn write_csv<'a>(
    lists: impl IntoIterator<Item = &'a AddressList>,
    mut out: impl Write,
) -> io::Result<()> {
    writeln!(
        out,
        "device,name,protocol,host,port,point,access,table,register,address,data_type,kind,scale,unit,min,max,\
         device_number,object_type,instance,states,unit_number,gateway,node_id"
    )?;
    for list in lists {
        let AddressList {
            device,
            name,
            protocol,
            host,
            port,
            device_number,
            unit_number,
            gateway,
            points,
            // It makes no difference to whoever connects.
            own_server: _,
            // A list for others has it as its host.
            network_host: _,
        } = list;
        let device_number = device_number.map(|it| it.to_string()).unwrap_or_default();
        let unit_number = unit_number.map(|it| it.to_string()).unwrap_or_default();
        let gateway = gateway.as_ref().map_or("", Id::as_str);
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
            let (register, scale, object, node) = match &it.place {
                Place::Register {
                    table,
                    register,
                    address,
                    data_type,
                    scale,
                } => (
                    format!("{table},{register},{address},{data_type}"),
                    scale.to_string(),
                    ",".to_owned(),
                    "",
                ),
                Place::Object {
                    object_type,
                    instance,
                } => (
                    ",,,".to_owned(),
                    String::new(),
                    format!("{object_type},{instance}"),
                    "",
                ),
                Place::Node { node_id, data_type } => (
                    format!(",,,{data_type}"),
                    String::new(),
                    ",".to_owned(),
                    node_id.as_str(),
                ),
            };
            let (kind, min, max) = (it.kind, it.min, it.max);
            let unit = cell(it.unit.as_deref().unwrap_or_default());
            let states = cell(&it.states.join(", "));
            write!(out, "{register},{kind},{scale},{unit},{min},{max},")?;
            writeln!(
                out,
                "{device_number},{object},{states},{unit_number},{gateway},{node}"
            )?;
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
