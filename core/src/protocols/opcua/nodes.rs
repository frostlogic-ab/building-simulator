//! What a client finds on the server of a device: one object with a variable for each point.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use chrono::{NaiveDateTime, TimeDelta};
use futures_util::future::join_all;
use opcua::core::sync::RwLock;
use opcua::nodes::{AccessLevel, ObjectBuilder, VariableBuilder};
use opcua::server::ContinuationPoint;
use opcua::server::address_space::{AddressSpace, add_namespaces};
use opcua::server::diagnostics::NamespaceMetadata;
use opcua::server::node_manager::memory::{
    InMemoryNodeManagerImpl, InMemoryNodeManagerImplBuilder,
};
use opcua::server::node_manager::{HistoryNode, RequestContext, ServerContext, WriteNode};
use opcua::types::{
    AttributeId, DataTypeId, DataValue, DateTime, EnumValueType, ExtensionObject, HistoryData,
    IdType, LocalizedText, NodeId, NumericRange, ObjectId, ObjectTypeId, Range as UaRange,
    ReadRawModifiedDetails, StatusCode, TimestampsToReturn, VariableTypeId, Variant,
};
use tokio::sync::watch;

use super::history::Range;
use super::units::engineering_unit;
use crate::model::Id;
use crate::model::values::{Value, ValueKind};
use crate::points::{Access, PointId, Reading, Record, Refused, Sender};
use crate::protocols::{Device, DevicePoint, Known, Network, NoAnswer, NotWritten};

/// The number of the names of a device on its own server. 0 are those of the standard, and 1
/// those of the server itself.
const NAMESPACE: u16 = 2;

/// Where a point is.
pub fn node_id(point: &Id) -> NodeId {
    NodeId::new(NAMESPACE, point.as_str())
}

/// A property of a point. No id of a point has a slash.
fn property_id(point: &Id, property: &str) -> NodeId {
    NodeId::new(NAMESPACE, format!("{point}/{property}"))
}

/// What address lists call the type of the value of a point.
pub fn data_type(kind: &ValueKind) -> &'static str {
    match Shape::of(kind) {
        Shape::Number { .. } => "Double",
        Shape::Choice(_) => "UInt32",
        Shape::Switch => "Boolean",
    }
}

/// How OPC UA sees the values of a point.
enum Shape<'a> {
    Number {
        unit: &'a str,
        min: f64,
        max: f64,
    },
    /// The first of these states is 1.
    Choice(&'a [String]),
    Switch,
}

impl<'a> Shape<'a> {
    fn of(kind: &'a ValueKind) -> Self {
        match kind {
            ValueKind::Switch => Self::Switch,
            ValueKind::Number { states, .. } if !states.is_empty() => Self::Choice(states),
            ValueKind::Number { unit, min, max, .. } => Self::Number {
                unit,
                min: *min,
                max: *max,
            },
        }
    }
}

fn to_variant(value: Value, kind: &ValueKind) -> Variant {
    match (value, Shape::of(kind)) {
        (Value::Switch(on), _) => on.into(),
        (Value::Number(state), Shape::Choice(_)) => (state as u32).into(),
        (Value::Number(number), _) => number.into(),
    }
}

/// `None` when it is not the type of a point.
fn from_variant(value: &Variant) -> Option<Value> {
    Some(match value {
        Variant::Boolean(on) => Value::Switch(*on),
        Variant::Double(number) => Value::Number(*number),
        Variant::UInt32(state) => Value::Number(f64::from(*state)),
        _ => return None,
    })
}

/// The simulated date and time, as every computer counts it.
fn utc(at: NaiveDateTime, utc_offset_h: f64) -> DateTime {
    let ahead = TimeDelta::milliseconds((utc_offset_h * 3_600_000.0).round() as i64);
    at.checked_sub_signed(ahead).unwrap_or(at).and_utc().into()
}

fn data_value(value: Variant, is_overridden: bool, at: DateTime) -> DataValue {
    let status = if is_overridden {
        // Someone at the device, or its protection, has decided.
        StatusCode::GoodLocalOverride
    } else {
        StatusCode::Good
    };
    DataValue {
        value: Some(value),
        status: Some(status),
        source_timestamp: Some(at),
        server_timestamp: Some(at),
        ..DataValue::default()
    }
}

/// What the nodes of `device` are now. It says it for every variable that can change.
///
/// # Errors
/// If the device must not answer.
pub async fn look(
    device: &Arc<Device>,
    network: &Network,
) -> Result<Vec<(NodeId, DataValue)>, NoAnswer> {
    let (id, device) = (device.id.clone(), Arc::clone(device));
    let read = move |now: Known<'_>| {
        let at = utc(now.at.date_time(), now.utc_offset_h);
        let readings = device.points.iter().map(|it| now.readings.get(&it.id));
        let shown = readings.map(|it| it.and_then(|it| Some((it.shown()?, overridden(&it)))));
        (at, shown.collect::<Vec<_>>(), device)
    };
    let (at, shown, device) = network.look(id, read).await?;
    let mut values = Vec::with_capacity(shown.len());
    for (DevicePoint { id, kind, .. }, shown) in device.points.iter().zip(shown) {
        let Some((value, is_overridden)) = shown else {
            // Its sensor has said nothing yet.
            let nothing = DataValue {
                value: None,
                status: Some(StatusCode::BadWaitingForInitialData),
                source_timestamp: Some(at),
                server_timestamp: Some(at),
                ..DataValue::default()
            };
            values.push((node_id(&id.point), nothing));
            continue;
        };
        if let Shape::Choice(states) = Shape::of(kind) {
            let text = LocalizedText::new("", state_name(value, states));
            values.push((
                property_id(&id.point, "ValueAsText"),
                DataValue::new_at(text, at),
            ));
        }
        let value = data_value(to_variant(value, kind), is_overridden, at);
        values.push((node_id(&id.point), value));
    }
    Ok(values)
}

fn overridden(reading: &Reading<'_>) -> bool {
    reading.is_overridden()
}

fn state_name(value: Value, states: &[String]) -> &str {
    let Value::Number(state) = value else {
        return "";
    };
    let index = (state as usize).checked_sub(1);
    index.and_then(|it| states.get(it)).map_or("", |it| it)
}

/// From where each secure channel of a server comes. The library does not say, so whoever passes
/// on the messages reads the numbers in them.
#[derive(Default)]
pub struct Clients(Mutex<BTreeMap<u32, SocketAddr>>);

impl Clients {
    pub fn set(&self, channel: u32, client: SocketAddr) {
        self.lock().insert(channel, client);
    }

    pub fn forget(&self, channel: u32) {
        self.lock().remove(&channel);
    }

    fn get(&self, channel: u32) -> Option<SocketAddr> {
        self.lock().get(&channel).copied()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, BTreeMap<u32, SocketAddr>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Makes the nodes of a device, and answers for them.
pub struct Nodes {
    pub device: Arc<Device>,
    pub network: Network,
    pub clients: Arc<Clients>,
    /// Becomes true when the device must not say anything more.
    pub over: watch::Sender<bool>,
}

impl InMemoryNodeManagerImplBuilder for Nodes {
    type Impl = Self;

    fn build(self, context: ServerContext, address_space: &mut AddressSpace) -> Self {
        let numbers = add_namespaces(&context, address_space, &[&self.namespace()]);
        // Address lists say so before there is a server.
        assert_eq!(numbers, [NAMESPACE]);
        self.add_to(address_space);
        self
    }
}

impl Nodes {
    /// Not the same for two devices, because each has a point with the same name.
    fn namespace(&self) -> String {
        format!("urn:building-simulator:device:{}", self.device.id)
    }

    fn add_to(&self, space: &mut AddressSpace) {
        let object = NodeId::new(NAMESPACE, 1);
        let name = LocalizedText::new("", &self.device.name);
        ObjectBuilder::new(&object, self.device.id.as_str(), name)
            .has_type_definition(ObjectTypeId::BaseObjectType)
            .organized_by(ObjectId::ObjectsFolder)
            .insert(space);
        for DevicePoint { id, kind, access } in &self.device.points {
            let point = &id.point;
            let node = node_id(point);
            let mut allowed = AccessLevel::CURRENT_READ | AccessLevel::HISTORY_READ;
            if *access == Access::ReadWrite {
                allowed |= AccessLevel::CURRENT_WRITE;
            }
            let (its_type, value_type) = match Shape::of(kind) {
                Shape::Number { .. } => (VariableTypeId::AnalogItemType, DataTypeId::Double),
                Shape::Choice(_) => (
                    VariableTypeId::MultiStateValueDiscreteType,
                    DataTypeId::UInt32,
                ),
                Shape::Switch => (VariableTypeId::TwoStateDiscreteType, DataTypeId::Boolean),
            };
            VariableBuilder::new(&node, point.as_str(), point.as_str())
                .has_type_definition(its_type)
                .data_type(value_type)
                .value_rank(-1)
                .access_level(allowed)
                .user_access_level(allowed)
                .historizing(true)
                .component_of(object.clone())
                .insert(space);
            let mut add = |name: &str, value_type: DataTypeId, value: Variant| {
                let rank = if matches!(value, Variant::Array(_)) {
                    1
                } else {
                    -1
                };
                VariableBuilder::new(&property_id(point, name), name, name)
                    .has_type_definition(VariableTypeId::PropertyType)
                    .data_type(value_type)
                    .value_rank(rank)
                    .value(value)
                    .property_of(node.clone())
                    .insert(space);
            };
            let text = |it: &str| Variant::from(LocalizedText::new("", it));
            match Shape::of(kind) {
                Shape::Number { unit, min, max } => {
                    let range = UaRange {
                        low: min,
                        high: max,
                    };
                    let range = ExtensionObject::from_message(range);
                    add("EURange", DataTypeId::Range, range.into());
                    let unit = ExtensionObject::from_message(engineering_unit(unit));
                    add("EngineeringUnits", DataTypeId::EUInformation, unit.into());
                }
                Shape::Choice(states) => {
                    let states = (1..).zip(states).map(|(value, name)| {
                        ExtensionObject::from_message(EnumValueType {
                            value,
                            display_name: LocalizedText::new("", name),
                            description: LocalizedText::null(),
                        })
                    });
                    let states: Vec<_> = states.collect();
                    add("EnumValues", DataTypeId::EnumValueType, states.into());
                    add("ValueAsText", DataTypeId::LocalizedText, text(""));
                }
                Shape::Switch => {
                    add("FalseState", DataTypeId::LocalizedText, text("Off"));
                    add("TrueState", DataTypeId::LocalizedText, text("On"));
                }
            }
        }
    }

    /// The point of a node, unless it is something else.
    fn point_of(&self, node: &NodeId) -> Option<&DevicePoint> {
        let mut points = self.device.points.iter();
        points.find(|it| node_id(&it.id.point) == *node)
    }

    /// Who sends this. `None` for a program that has found the server behind the address of the
    /// device.
    fn sender(&self, context: &RequestContext) -> Option<Sender> {
        let channel = context.session.read().secure_channel_id();
        let address = self.clients.get(channel)?;
        Some(if context.token.is_anonymous() {
            Sender::Address(address)
        } else {
            Sender::User {
                name: context.token.0.as_str().into(),
                address,
            }
        })
    }

    async fn write_one(&self, who: Sender, point: PointId, value: Value) -> StatusCode {
        match self.network.write(who, vec![(point, value)]).await {
            Ok(()) => StatusCode::Good,
            Err(NotWritten::Refused(Refused::BadValue(_))) => StatusCode::BadOutOfRange,
            Err(NotWritten::Refused(Refused::ReadOnly)) => StatusCode::BadNotWritable,
            Err(NotWritten::Refused(Refused::Silent)) => {
                // Nobody gets to see this answer.
                self.over.send_replace(true);
                StatusCode::BadNoCommunication
            }
            Err(NotWritten::Refused(_)) => StatusCode::BadNodeIdUnknown,
            Err(NotWritten::Ended) => StatusCode::BadShutdown,
        }
    }

    /// The records of these points, the oldest first.
    async fn logs(&self, points: Vec<PointId>) -> Result<(f64, Vec<Vec<Record>>), NoAnswer> {
        let read = move |now: Known<'_>| {
            let logs = points.iter().map(|it| {
                let log = now.logs.get(it);
                log.map_or_else(Vec::new, |it| it.since(0).copied().collect())
            });
            (now.utc_offset_h, logs.collect())
        };
        self.network.look(self.device.id.clone(), read).await
    }
}

#[async_trait]
impl InMemoryNodeManagerImpl for Nodes {
    async fn init(&self, _: &mut AddressSpace, _: ServerContext) {}

    fn name(&self) -> &str {
        "device"
    }

    fn namespaces(&self) -> Vec<NamespaceMetadata> {
        vec![NamespaceMetadata {
            namespace_uri: self.namespace(),
            namespace_index: NAMESPACE,
            is_namespace_subset: Some(false),
            static_node_id_types: Some(vec![IdType::Numeric, IdType::String]),
            ..NamespaceMetadata::default()
        }]
    }

    /// Each value on its own, as the standard wants: one that is refused does not stop the
    /// others.
    async fn write(
        &self,
        context: &RequestContext,
        address_space: &RwLock<AddressSpace>,
        nodes: &mut [&mut WriteNode],
    ) -> Result<(), StatusCode> {
        let who = self
            .sender(context)
            .ok_or(StatusCode::BadUserAccessDenied)?;
        let check = |node: &WriteNode| {
            let asked = node.value();
            let types = context.type_tree.read();
            let mut space = address_space.write();
            space.validate_node_write(context, asked, &*types)?;
            let is_bad = asked.value.status.is_some_and(|it| !it.is_good());
            if asked.attribute_id != AttributeId::Value
                || asked.index_range != NumericRange::None
                || is_bad
            {
                return Err(StatusCode::BadWriteNotSupported);
            }
            let point = self.point_of(&asked.node_id);
            let point = point.ok_or(StatusCode::BadNotWritable)?;
            let value = asked.value.value.as_ref().and_then(from_variant);
            let value = value.ok_or(StatusCode::BadTypeMismatch)?;
            if point.kind.problem_with(value).is_some() {
                return Err(StatusCode::BadOutOfRange);
            }
            Ok((point.id.clone(), value))
        };
        let writes = nodes.iter_mut().map(|node| {
            let checked = check(node);
            let who = who.clone();
            async move {
                let status = match checked {
                    Ok((point, value)) => self.write_one(who, point, value).await,
                    Err(status) => status,
                };
                node.set_status(status);
            }
        });
        join_all(writes).await;
        Ok(())
    }

    async fn history_read_raw_modified(
        &self,
        _: &RequestContext,
        details: &ReadRawModifiedDetails,
        nodes: &mut [&mut &mut HistoryNode],
        timestamps: TimestampsToReturn,
    ) -> Result<(), StatusCode> {
        if matches!(
            timestamps,
            TimestampsToReturn::Neither | TimestampsToReturn::Invalid
        ) {
            return Err(StatusCode::BadTimestampsToReturnInvalid);
        }
        let range = Range::of(details)?;
        // Those that go on where the last answer ended need no log.
        let new = nodes.iter().filter(|it| it.continuation_point().is_none());
        let new = new.filter_map(|it| self.point_of(it.node_id()));
        let points: Vec<_> = new.map(|it| it.id.clone()).collect();
        let read = self.logs(points).await.map_err(|error| match error {
            // None of these requests comes through a gateway.
            NoAnswer::Silent | NoAnswer::NotBehindGateway => StatusCode::BadNoCommunication,
            NoAnswer::Ended => StatusCode::BadShutdown,
        })?;
        let (utc_offset_h, logs) = read;
        let mut logs = logs.into_iter();
        for node in nodes {
            let mut chosen = if let Some(point) = node.continuation_point() {
                let Some(rest) = point.get::<Vec<DataValue>>() else {
                    node.set_status(StatusCode::BadContinuationPointInvalid);
                    continue;
                };
                rest.clone()
            } else {
                let Some(point) = self.point_of(node.node_id()) else {
                    // One of its properties.
                    node.set_status(StatusCode::BadHistoryOperationUnsupported);
                    continue;
                };
                let records = logs.next().unwrap_or_default().into_iter().map(|it| {
                    let value = to_variant(it.value, &point.kind);
                    data_value(value, it.is_overridden, utc(it.at, utc_offset_h))
                });
                range.choose(records.collect())
            };
            let mut page = range.next_page(&mut chosen);
            for it in &mut page {
                if timestamps == TimestampsToReturn::Source {
                    it.server_timestamp = None;
                } else if timestamps == TimestampsToReturn::Server {
                    it.source_timestamp = None;
                }
            }
            node.set_status(if page.is_empty() {
                StatusCode::GoodNoData
            } else {
                StatusCode::Good
            });
            node.set_result(HistoryData {
                data_values: Some(page),
            });
            if !chosen.is_empty() {
                let rest = ContinuationPoint::new(Box::new(chosen));
                node.set_next_continuation_point(Some(rest));
            }
        }
        Ok(())
    }
}
