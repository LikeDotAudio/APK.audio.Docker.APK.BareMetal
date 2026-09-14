// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
use serde_json::{json, Value};

use crate::message::{
    BaseMessage, Command, CommandMessage, CommandResponse, CommandResponseMessage, ElementId,
    ErrorMessage, MessageType, MethodResult, MethodStatus, Notification, NotificationMessage,
    PropertyChanged, SubscriptionMessage, SubscriptionResponseMessage, CHANGE_TYPE_VALUE_CHANGED,
};
use crate::model::{DeviceModel, PropertySource, PropertySlot};

// The OID router, the Get/Set accessors and the subscription list -- the whole
// of what IS-12 calls the NCP command processor, with no transport under it.
//
// THE ENTIRE PUBLIC SURFACE IS `handle(&str) -> String` PLUS
// `take_notifications() -> Option<String>`. A caller hands over a WebSocket
// frame's text and gets back the text to send; nothing here knows what a socket
// is. That is not a convenience, it is the architecture PLAN-317.01 is about:
// a browser cannot host a server, so the model has to be testable with no
// network, and this shape is what makes its tests JSON in, JSON out.
//
// Notifications are QUEUED, not pushed. A push needs somebody to push to, and
// that is the host's list of open connections, not ours. `take_notifications`
// drains what the last `handle` produced.

/// The generic getter and setter every NcObject carries -- 1m1 and 1m2, both
/// cited in docs/Sending_commands.md.
const METHOD_GET: ElementId = ElementId { level: 1, index: 1 };
const METHOD_SET: ElementId = ElementId { level: 1, index: 2 };
/// GetMemberDescriptors on a block. UNCITED: MS-05-02's, not quoted in the
/// harvested IS-12 documentation, which reaches `members` through 1m1 on 2p2.
const METHOD_GET_MEMBER_DESCRIPTORS: ElementId = ElementId { level: 2, index: 1 };
/// PropertyChanged, 1e1 -- cited in docs/Subscribing_to_events.md.
const EVENT_PROPERTY_CHANGED: ElementId = ElementId { level: 1, index: 1 };

pub struct NcpDevice {
    pub model: DeviceModel,
    subscriptions: Vec<u32>,
    pending: Vec<Notification>,
}

impl Default for NcpDevice {
    fn default() -> NcpDevice {
        NcpDevice::new()
    }
}

impl NcpDevice {
    pub fn new() -> NcpDevice {
        NcpDevice {
            model: DeviceModel::apk_audio(),
            subscriptions: Vec::new(),
            pending: Vec::new(),
        }
    }

    /// One IS-12 message in, one IS-12 message out. Never panics and never
    /// returns an empty string: a device that cannot parse what it was sent
    /// still owes the controller a messageType 5.
    pub fn handle(&mut self, incoming: &str) -> String {
        let base: BaseMessage = match serde_json::from_str(incoming) {
            Ok(parsed) => parsed,
            Err(reason) => {
                return render(&ErrorMessage::new(
                    MethodStatus::BadCommandFormat,
                    format!("message is not a valid IS-12 base message: {reason}"),
                ));
            }
        };

        match MessageType::from_wire(base.message_type) {
            Some(MessageType::Command) => self.on_command_message(incoming),
            Some(MessageType::Subscription) => self.on_subscription_message(incoming),
            Some(other) => render(&ErrorMessage::new(
                MethodStatus::InvalidRequest,
                format!(
                    "messageType {} is sent by a device, not to one",
                    other.wire()
                ),
            )),
            None => render(&ErrorMessage::new(
                MethodStatus::BadCommandFormat,
                format!("messageType {} is outside the 0..5 enum", base.message_type),
            )),
        }
    }

    /// The notifications the last `handle` produced, as one messageType 2, or
    /// None when nothing a subscriber cares about changed.
    pub fn take_notifications(&mut self) -> Option<String> {
        if self.pending.is_empty() {
            return None;
        }
        let drained = std::mem::take(&mut self.pending);
        Some(render(&NotificationMessage::new(drained)))
    }

    fn on_command_message(&mut self, incoming: &str) -> String {
        let parsed: CommandMessage = match serde_json::from_str(incoming) {
            Ok(parsed) => parsed,
            Err(reason) => {
                return render(&ErrorMessage::new(
                    MethodStatus::BadCommandFormat,
                    format!("command message does not match the IS-12 schema: {reason}"),
                ));
            }
        };

        // A handle outside 1..65535 cannot be echoed back in a response, and a
        // response the controller cannot pair is worse than an error it can.
        // Protocol_messaging.md names exactly this case as the Error message's
        // reason to exist: "incoming messages [that] do not have ... handles".
        for command in &parsed.commands {
            if command.handle < 1 || command.handle > 65535 {
                return render(&ErrorMessage::new(
                    MethodStatus::BadCommandFormat,
                    format!("handle {} is outside 1..65535", command.handle),
                ));
            }
        }

        let responses = parsed
            .commands
            .iter()
            .map(|command| CommandResponse {
                handle: command.handle,
                result: self.run(command),
            })
            .collect();
        render(&CommandResponseMessage::new(responses))
    }

    fn on_subscription_message(&mut self, incoming: &str) -> String {
        let parsed: SubscriptionMessage = match serde_json::from_str(incoming) {
            Ok(parsed) => parsed,
            Err(reason) => {
                return render(&ErrorMessage::new(
                    MethodStatus::BadCommandFormat,
                    format!("subscription message does not match the IS-12 schema: {reason}"),
                ));
            }
        };

        // The response array is the ACCEPTED subset, not an echo --
        // Subscribing_to_events.md drops an OID that is not subscribable.
        self.subscriptions = parsed
            .subscriptions
            .into_iter()
            .filter(|oid| self.model.member(*oid).is_some())
            .collect();
        self.subscriptions.sort_unstable();
        self.subscriptions.dedup();
        render(&SubscriptionResponseMessage::new(self.subscriptions.clone()))
    }

    fn run(&mut self, command: &Command) -> MethodResult {
        if let Some(reason) = command.outside_schema() {
            return MethodResult::failed(MethodStatus::BadCommandFormat, reason);
        }
        if self.model.member(command.oid).is_none() {
            return MethodResult::failed(
                MethodStatus::BadOid,
                format!("no object with oid {}", command.oid),
            );
        }
        match command.method_id {
            METHOD_GET => self.on_get(command),
            METHOD_SET => self.on_assign(command),
            METHOD_GET_MEMBER_DESCRIPTORS => self.on_get_member_descriptors(command),
            other => MethodResult::failed(
                MethodStatus::MethodNotImplemented,
                format!("method {}m{} is not implemented", other.level, other.index),
            ),
        }
    }

    fn on_get(&self, command: &Command) -> MethodResult {
        let wanted = match argument_element_id(command, "id") {
            Ok(wanted) => wanted,
            Err(reason) => return MethodResult::failed(MethodStatus::InvalidRequest, reason),
        };
        let member = match self.model.member(command.oid) {
            Some(member) => member,
            None => return MethodResult::failed(MethodStatus::BadOid, "no such object".to_string()),
        };
        match member.property(wanted) {
            Some(slot) => MethodResult::ok(Some(self.read(command.oid, slot))),
            None => MethodResult::failed(
                MethodStatus::PropertyNotImplemented,
                format!(
                    "object {} has no property {}p{}",
                    command.oid, wanted.level, wanted.index
                ),
            ),
        }
    }

    /// A derived property is computed here rather than stored, so the members
    /// list and the class catalogue cannot go stale against the tree.
    fn read(&self, oid: u32, slot: &PropertySlot) -> Value {
        match slot.source {
            PropertySource::Stored => slot.value.clone(),
            PropertySource::BlockMembers => json!(self.model.member_descriptors(oid, false)),
            PropertySource::ControlClasses => json!(self.model.control_classes()),
        }
    }

    fn on_assign(&mut self, command: &Command) -> MethodResult {
        let wanted = match argument_element_id(command, "id") {
            Ok(wanted) => wanted,
            Err(reason) => return MethodResult::failed(MethodStatus::InvalidRequest, reason),
        };
        let incoming = match command.arguments.as_ref().and_then(|args| args.get("value")) {
            Some(incoming) => incoming.clone(),
            None => {
                return MethodResult::failed(
                    MethodStatus::InvalidRequest,
                    "Set requires a `value` argument".to_string(),
                );
            }
        };

        let member = match self.model.member_mut(command.oid) {
            Some(member) => member,
            None => return MethodResult::failed(MethodStatus::BadOid, "no such object".to_string()),
        };
        let slot = match member.property_mut(wanted) {
            Some(slot) => slot,
            None => {
                return MethodResult::failed(
                    MethodStatus::PropertyNotImplemented,
                    format!(
                        "object {} has no property {}p{}",
                        command.oid, wanted.level, wanted.index
                    ),
                );
            }
        };
        if !slot.writable {
            return MethodResult::failed(
                MethodStatus::Readonly,
                format!("{} is read only", slot.name),
            );
        }
        if !accepts(slot, &incoming) {
            return MethodResult::failed(
                MethodStatus::InvalidRequest,
                format!("{} does not take a value of that type", slot.name),
            );
        }
        // Constraints are enforced BEFORE the write and the write is abandoned,
        // not clamped. A clamp answers 200 with a value the controller did not
        // ask for, and the controller has no way to tell that apart from
        // success -- which is the failure PLAN-317.01's verification names.
        if let (Some(bounds), Some(asked)) = (slot.constraint, incoming.as_f64()) {
            if asked < bounds.minimum || asked > bounds.maximum {
                return MethodResult::failed(
                    MethodStatus::ParameterError,
                    format!(
                        "{} is constrained to {}..{} and {} is outside it",
                        slot.name, bounds.minimum, bounds.maximum, asked
                    ),
                );
            }
        }

        slot.value = incoming.clone();
        if self.subscriptions.contains(&command.oid) {
            self.pending.push(Notification {
                oid: command.oid,
                event_id: EVENT_PROPERTY_CHANGED,
                event_data: PropertyChanged {
                    property_id: wanted,
                    change_type: CHANGE_TYPE_VALUE_CHANGED,
                    value: incoming,
                    sequence_item_index: None,
                },
            });
        }
        MethodResult::ok(None)
    }

    fn on_get_member_descriptors(&self, command: &Command) -> MethodResult {
        let is_block = self
            .model
            .member(command.oid)
            .map(|member| member.property(ElementId::new(2, 2)).is_some())
            .unwrap_or(false);
        if !is_block {
            return MethodResult::failed(
                MethodStatus::MethodNotImplemented,
                format!("object {} is not a block", command.oid),
            );
        }
        let recurse = command
            .arguments
            .as_ref()
            .and_then(|args| args.get("recurse"))
            .and_then(|flag| flag.as_bool())
            .unwrap_or(false);
        MethodResult::ok(Some(json!(
            self.model.member_descriptors(command.oid, recurse)
        )))
    }
}

/// Whether a property will take this JSON value.
///
/// The type a property holds is not declared anywhere in this model -- it is
/// whatever it currently holds -- so the check is against that. `null` is
/// accepted only by `userLabel`, which MS-05-02 types as NcString **or null**;
/// letting it through everywhere would let a Set blank a number and take the
/// slot's type with it.
fn accepts(slot: &PropertySlot, incoming: &Value) -> bool {
    if incoming.is_null() {
        return slot.name == "userLabel";
    }
    match &slot.value {
        Value::Null => true,
        Value::Bool(_) => incoming.is_boolean(),
        Value::Number(_) => incoming.is_number(),
        Value::String(_) => incoming.is_string(),
        Value::Array(_) => incoming.is_array(),
        Value::Object(_) => incoming.is_object(),
    }
}

/// Pull an `{level, index}` argument out of a command, with the schema's own
/// `minimum: 1` on both components applied.
fn argument_element_id(command: &Command, name: &str) -> Result<ElementId, String> {
    let found = command
        .arguments
        .as_ref()
        .and_then(|args| args.get(name))
        .ok_or_else(|| format!("missing `{name}` argument"))?;
    let level = found
        .get("level")
        .and_then(|part| part.as_u64())
        .ok_or_else(|| format!("`{name}.level` must be an integer"))?;
    let index = found
        .get("index")
        .and_then(|part| part.as_u64())
        .ok_or_else(|| format!("`{name}.index` must be an integer"))?;
    if level < 1 || index < 1 || level > 65535 || index > 65535 {
        return Err(format!("`{name}` level and index must both be 1 or greater"));
    }
    Ok(ElementId::new(level as u16, index as u16))
}

/// Serialization that cannot fail in practice and must not panic if it does:
/// every type rendered here is a plain struct of owned scalars.
fn render<T: serde::Serialize>(message: &T) -> String {
    serde_json::to_string(message).unwrap_or_else(|_| {
        String::from(r#"{"messageType":5,"status":500,"errorMessage":"response could not be encoded"}"#)
    })
}
