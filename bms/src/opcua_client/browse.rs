//! Finds what the BMS can read and write on a server.

use std::collections::BTreeSet;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use opcua::client::Session;
use opcua::types::{
    AttributeId, BrowseDescription, BrowseDirection, BrowseResultMask, DataTypeId, DataValue,
    EUInformation, EnumValueType, NodeClass, NodeId, ObjectId, Range, ReadValueId,
    ReferenceDescription, ReferenceTypeId, TimestampsToReturn, Variant, VariantScalarTypeId,
};
use tokio::net::lookup_host;
use tokio::time;

use super::connection::{Caller, Connection, Failed};
use super::security::Certificate;
use super::values;
use crate::config::{Access, AddressList, DataType, Kind, PointAddress, Protocol, VariableType};
use crate::ids::id;

/// The usual port for OPC UA.
const PORT: u16 = 4840;

/// The limits of a number whose device does not say any.
const LARGEST: f64 = 1e6;

/// The most that one server may have, and how deep. The BMS is for equipment, not for the
/// computer of a whole factory.
const NODES: usize = 5_000;
const DEPTH: usize = 10;

/// How many nodes one request is about.
const AT_ONCE: usize = 50;

/// What came of browsing a server.
#[derive(Clone, Debug, PartialEq)]
pub enum Browsed {
    Found(Box<AddressList>),
    /// It has a certificate that nobody has said yes to. After that, it can be browsed.
    Untrusted(Certificate),
}

/// One variable, and what leads to it.
struct Variable {
    node: NodeId,
    path: Vec<String>,
}

/// Asks the server at `address` for its points, for example at `opc.tcp://127.0.0.1:4840` or
/// `127.0.0.1:4840`.
///
/// # Errors
/// Why they are not known.
pub async fn browse(caller: &Caller, address: &str) -> Result<Browsed, String> {
    let address = resolve(address, caller.timeout()).await?;
    match caller.browse(address).await {
        Ok(list) => Ok(Browsed::Found(Box::new(list))),
        Err(Failed::Untrusted(certificate)) => Ok(Browsed::Untrusted(*certificate)),
        Err(why) => Err(why.to_string()),
    }
}

/// Where a person means.
async fn resolve(text: &str, timeout: Duration) -> Result<SocketAddr, String> {
    let text = text.trim();
    let host = text.strip_prefix("opc.tcp://").unwrap_or(text);
    let host = host.split_once('/').map_or(host, |(host, _)| host);
    if host.is_empty() {
        return Err("there is no address, such as 127.0.0.1:4840".to_owned());
    }
    let has_port = match host.rsplit_once(':') {
        // An address with more of them has its port after brackets.
        Some((name, _)) => !name.contains(':') || name.ends_with(']'),
        None => false,
    };
    let host = if has_port {
        host.to_owned()
    } else {
        format!("{host}:{PORT}")
    };
    let found = time::timeout(timeout, lookup_host(&host)).await;
    let found = found.map_err(|_| format!("nobody knows where {host} is"))?;
    let found: Vec<_> = found
        .map_err(|error| format!("there is no address {host}: {error}"))?
        .collect();
    let plain = found.iter().find(|it| it.is_ipv4());
    let found = plain.or(found.first()).copied();
    found.ok_or_else(|| format!("there is no address {host}"))
}

impl Caller {
    async fn browse(&self, address: SocketAddr) -> Result<AddressList, Failed> {
        let (_, endpoint) = self.choose(address).await;
        let endpoint = endpoint?;
        let server = endpoint.server.application_name.text.to_string();
        let (_, connection) = self.connect(address, endpoint).await;
        let connection = connection?;
        let browsing = Browsing {
            caller: self,
            session: &connection.session,
        };
        let list = browsing.list(address, &server).await;
        Connection::close(connection, self.timeout()).await;
        list
    }
}

struct Browsing<'a> {
    caller: &'a Caller,
    session: &'a Arc<Session>,
}

impl Browsing<'_> {
    async fn list(&self, address: SocketAddr, server: &str) -> Result<AddressList, Failed> {
        let objects = [NodeId::from(ObjectId::ObjectsFolder)];
        let below = self.below(&objects, ReferenceTypeId::HierarchicalReferences);
        let below = below.await?.into_iter().flatten();
        // The standard has nodes of its own there, about the server itself.
        let top: Vec<_> = below
            .filter(|it| it.node_id.node_id.namespace != 0)
            .collect();
        // One that is only for a device has that as its one object.
        let device = match top.as_slice() {
            [one] if one.node_class == NodeClass::Object => Some(one),
            _ => None,
        };
        let (name, shown) = match device {
            Some(device) => (
                device.browse_name.name.to_string(),
                device.display_name.text.to_string(),
            ),
            None => (server.to_owned(), server.to_owned()),
        };
        let device_id = id(&name, &format!("server-{}", address.port()));

        let variables = match device {
            Some(device) => {
                let node = device.node_id.node_id.clone();
                self.variables(vec![(node, Vec::new())]).await?
            }
            None => self.sorted(top, &[], &mut BTreeSet::new()).await?,
        };
        let mut points: Vec<PointAddress> = Vec::new();
        for variables in variables.chunks(AT_ONCE) {
            for mut point in self.points(variables).await? {
                let name = point.point.clone();
                let mut number = 2;
                while points.iter().any(|it| it.point == point.point) {
                    point.point = format!("{name}-{number}");
                    number += 1;
                }
                points.push(point);
            }
        }
        Ok(AddressList {
            name: if shown.trim().is_empty() {
                device_id.clone()
            } else {
                shown
            },
            device: device_id,
            protocol: Protocol::OpcUa,
            host: address.ip(),
            port: address.port(),
            device_number: None,
            unit_number: None,
            points,
        })
    }

    /// Splits what is directly below one place, and goes on below that.
    async fn sorted(
        &self,
        found: Vec<ReferenceDescription>,
        path: &[String],
        seen: &mut BTreeSet<String>,
    ) -> Result<Vec<Variable>, Failed> {
        let (mut variables, mut next) = (Vec::new(), Vec::new());
        sort(found, path, seen, &mut variables, &mut next);
        variables.extend(self.variables(next).await?);
        Ok(variables)
    }

    /// All variables below these nodes, each with the names on the way to it.
    async fn variables(
        &self,
        mut level: Vec<(NodeId, Vec<String>)>,
    ) -> Result<Vec<Variable>, Failed> {
        let mut variables = Vec::new();
        let mut seen: BTreeSet<String> = level.iter().map(|(it, _)| it.to_string()).collect();
        for _ in 0..DEPTH {
            if level.is_empty() {
                return Ok(variables);
            }
            let mut next = Vec::new();
            for nodes in level.chunks(AT_ONCE) {
                let ids: Vec<_> = nodes.iter().map(|(node, _)| node.clone()).collect();
                let below = self.below(&ids, ReferenceTypeId::HierarchicalReferences);
                for ((_, path), found) in nodes.iter().zip(below.await?) {
                    sort(found, path, &mut seen, &mut variables, &mut next);
                }
                if seen.len() > NODES {
                    let why = format!("it has more than {NODES} nodes, which is too many");
                    return Err(Failed::Refused(why));
                }
            }
            level = next;
        }
        let why = format!("it has nodes more than {DEPTH} deep, which is too many");
        Err(Failed::Refused(why))
    }

    /// The points of these variables. Those that the BMS has no use for are left out.
    async fn points(&self, variables: &[Variable]) -> Result<Vec<PointAddress>, Failed> {
        const ASKED: [AttributeId; 3] = [
            AttributeId::Value,
            AttributeId::DataType,
            AttributeId::UserAccessLevel,
        ];
        let nodes: Vec<_> = variables.iter().map(|it| it.node.clone()).collect();
        let asked = nodes.iter().flat_map(|node| {
            ASKED.map(|attribute| ReadValueId {
                node_id: node.clone(),
                attribute_id: attribute as u32,
                ..ReadValueId::default()
            })
        });
        let read = self.read(asked.collect()).await?;
        let properties = self.below(&nodes, ReferenceTypeId::HasProperty).await?;

        let mut limits = Vec::new();
        let mut asked = Vec::new();
        for properties in properties {
            let of = |name: &str| {
                let mut all = properties.iter();
                let it = all.find(|it| it.browse_name.name.as_ref() == name)?;
                Some(ReadValueId::new_value(it.node_id.node_id.clone()))
            };
            let mut place = |name: &str| {
                asked.push(of(name)?);
                Some(asked.len() - 1)
            };
            limits.push([
                place("EURange"),
                place("EngineeringUnits"),
                place("EnumValues"),
                place("EnumStrings"),
            ]);
        }
        let properties = self.read(asked).await?;

        let described = variables.iter().zip(read.chunks(ASKED.len())).zip(limits);
        let points = described.filter_map(|((variable, read), limits)| {
            let [value, data_type, access] = read else {
                return None;
            };
            let limits = limits.map(|it| properties.get(it?)?.value.as_ref());
            point(variable, value, data_type, access, limits)
        });
        Ok(points.collect())
    }

    async fn read(&self, nodes: Vec<ReadValueId>) -> Result<Vec<DataValue>, Failed> {
        let mut values = Vec::new();
        for nodes in nodes.chunks(AT_ONCE) {
            let answer = self.session.read(nodes, TimestampsToReturn::Neither, 0.0);
            let answer = answer.await;
            let answer = answer.map_err(|it| self.caller.failed(it.status()))?;
            if answer.len() != nodes.len() {
                let why = "the answer does not fit the request";
                return Err(Failed::Refused(why.to_owned()));
            }
            values.extend(answer);
        }
        Ok(values)
    }

    /// What is directly below each of these nodes.
    async fn below(
        &self,
        nodes: &[NodeId],
        by: ReferenceTypeId,
    ) -> Result<Vec<Vec<ReferenceDescription>>, Failed> {
        let asked = nodes.iter().map(|node| BrowseDescription {
            node_id: node.clone(),
            browse_direction: BrowseDirection::Forward,
            reference_type_id: by.into(),
            include_subtypes: true,
            node_class_mask: NodeClass::Object as u32 | NodeClass::Variable as u32,
            result_mask: BrowseResultMask::All as u32,
        });
        let asked: Vec<_> = asked.collect();
        let failed = |it: opcua::types::Error| self.caller.failed(it.status());
        let found = self.session.browse(&asked, 0, None).await.map_err(failed)?;
        if found.len() != nodes.len() {
            let why = "the answer does not fit the request";
            return Err(Failed::Refused(why.to_owned()));
        }
        let mut all = Vec::new();
        for mut found in found {
            let mut below = found.references.take().unwrap_or_default();
            // It gives a long list in parts.
            while !found.continuation_point.is_null() && below.len() <= NODES {
                let more = [found.continuation_point.clone()];
                let more = self.session.browse_next(false, &more).await;
                let Some(next) = more.map_err(failed)?.into_iter().next() else {
                    break;
                };
                found = next;
                below.extend(found.references.take().unwrap_or_default());
            }
            all.push(below);
        }
        Ok(all)
    }
}

/// Splits what was found below `path` in variables, and nodes to look below next.
fn sort(
    found: Vec<ReferenceDescription>,
    path: &[String],
    seen: &mut BTreeSet<String>,
    variables: &mut Vec<Variable>,
    next: &mut Vec<(NodeId, Vec<String>)>,
) {
    let property = NodeId::from(ReferenceTypeId::HasProperty);
    for it in found {
        let node = it.node_id.node_id;
        // Properties are about a node, and no values of their own. What several nodes lead to is
        // there once.
        if it.reference_type_id == property || !seen.insert(node.to_string()) {
            continue;
        }
        let mut path = path.to_vec();
        path.push(it.browse_name.name.to_string());
        if it.node_class == NodeClass::Variable {
            variables.push(Variable {
                node: node.clone(),
                path: path.clone(),
            });
        }
        next.push((node, path));
    }
}

/// `None` when the BMS has no use for it.
fn point(
    variable: &Variable,
    value: &DataValue,
    data_type: &DataValue,
    access: &DataValue,
    [range, unit, enum_values, enum_strings]: [Option<&Variant>; 4],
) -> Option<PointAddress> {
    // Bits of an access level: 1 says that it can be read, and 2 that it can be written.
    let access = match access.value.as_ref()? {
        Variant::Byte(it) if it & 0b11 == 0b11 => Access::ReadWrite,
        Variant::Byte(it) if it & 0b01 != 0 => Access::Read,
        _ => return None,
    };
    let data_type = match (&value.value, &data_type.value) {
        (Some(value), _) => values::type_of(value)?,
        // It has no value yet.
        (None, Some(Variant::NodeId(it))) => type_with(it)?,
        _ => return None,
    };
    let (min, max) = match data_type {
        VariableType::Boolean => (0.0, 1.0),
        _ => range
            .and_then(range_in)
            .or_else(|| enum_values.and_then(choices_in))
            .or_else(|| enum_strings.and_then(names_in))
            .unwrap_or_else(|| {
                let (min, max) = data_type.limits();
                (min.max(-LARGEST), max.min(LARGEST))
            }),
    };
    let unit = unit.and_then(object::<EUInformation>);
    let unit = unit.map(|it| it.display_name.text.to_string());
    let node_id = variable.node.to_string();
    Some(PointAddress {
        point: id(&variable.path.join("-"), "point"),
        access,
        table: None,
        address: None,
        data_type: Some(DataType::Variable(data_type)),
        scale: None,
        object_type: None,
        instance: None,
        node_id: Some(node_id),
        kind: data_type.kind(),
        unit: unit.filter(|it| !it.is_empty() && data_type.kind() == Kind::Number),
        min,
        max: max.max(min),
    })
}

/// The type with this node in the standard.
fn type_with(node: &NodeId) -> Option<VariableType> {
    use VariableType as T;

    let types = [
        (T::Boolean, DataTypeId::Boolean),
        (T::SByte, DataTypeId::SByte),
        (T::Byte, DataTypeId::Byte),
        (T::Int16, DataTypeId::Int16),
        (T::UInt16, DataTypeId::UInt16),
        (T::Int32, DataTypeId::Int32),
        (T::UInt32, DataTypeId::UInt32),
        (T::Int64, DataTypeId::Int64),
        (T::UInt64, DataTypeId::UInt64),
        (T::Float, DataTypeId::Float),
        (T::Double, DataTypeId::Double),
    ];
    let id = node.as_data_type_id().ok()?;
    let mut types = types.into_iter();
    let found = types.find(|(_, it)| *it == id);
    found.map(|(it, _)| it)
}

fn object<T: Clone + Send + Sync + 'static>(value: &Variant) -> Option<T> {
    match value {
        Variant::ExtensionObject(it) => it.inner_as::<T>().cloned(),
        _ => None,
    }
}

fn range_in(value: &Variant) -> Option<(f64, f64)> {
    let Range { low, high } = object(value)?;
    (low.is_finite() && high.is_finite() && low < high).then_some((low, high))
}

/// The first and the last number that has a name.
fn choices_in(value: &Variant) -> Option<(f64, f64)> {
    let Variant::Array(choices) = value else {
        return None;
    };
    let numbers = choices.values.iter().filter_map(object::<EnumValueType>);
    let numbers: Vec<_> = numbers.map(|it| it.value).collect();
    Some((*numbers.iter().min()? as f64, *numbers.iter().max()? as f64))
}

/// Names for the numbers from 0.
fn names_in(value: &Variant) -> Option<(f64, f64)> {
    match value {
        Variant::Array(names) if names.value_type == VariantScalarTypeId::LocalizedText => {
            Some((0.0, names.values.len().checked_sub(1)? as f64))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn an_address_can_be_written_in_several_ways() {
        for (text, wanted) in [
            ("127.0.0.1:4847", "127.0.0.1:4847"),
            (" opc.tcp://127.0.0.1:4847/ ", "127.0.0.1:4847"),
            ("opc.tcp://127.0.0.1:4847/some/path", "127.0.0.1:4847"),
            ("127.0.0.1", "127.0.0.1:4840"),
            ("[::1]:4841", "[::1]:4841"),
            ("[::1]", "[::1]:4840"),
        ] {
            let found = resolve(text, Duration::from_secs(5)).await;
            assert_eq!(found.map(|it| it.to_string()), Ok(wanted.to_owned()));
        }
        for wrong in ["", "opc.tcp://", "127.0.0.1:port"] {
            let found = resolve(wrong, Duration::from_secs(5)).await;
            assert!(found.is_err(), "{wrong}");
        }
    }
}
