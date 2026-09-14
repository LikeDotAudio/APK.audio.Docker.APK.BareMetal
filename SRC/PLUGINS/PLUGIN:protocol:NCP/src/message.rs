// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
use serde::{Deserialize, Serialize};
use serde_json::Value;

// The IS-12 v1.0.1 protocol envelope, and nothing above or below it.
//
// EVERY SHAPE AND EVERY RANGE HERE WAS READ OFF THE HARVESTED SCHEMAS, not off
// a memory of the specification. They are in this repository at
// `APK:Softapps/Documentation Management/WebScraper/scrapes/
// specs-amwa-tv-is-12-MD/is-12/releases/v1.0.1/APIs/schemas/resolved/`, and the
// file each constraint came from is named beside it. That is step 2 of the
// source document's build order, and it was already done -- see PLAN-317.01.
//
// The one thing that is NOT checkable here is `MethodStatus`: the IS-12 schemas
// only say "an integer 0..65535 that must include the numeric values for
// NcMethodStatus", and MS-05-02 -- which defines those values -- is not in this
// tree. Every value below is marked with that.

/// `messageType`, the discriminator every IS-12 message carries.
/// base-message.json: an integer, `enum` 0..5, and the only required field.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MessageType {
    Command,
    CommandResponse,
    Notification,
    Subscription,
    SubscriptionResponse,
    Error,
}

impl MessageType {
    pub fn wire(self) -> u8 {
        match self {
            MessageType::Command => 0,
            MessageType::CommandResponse => 1,
            MessageType::Notification => 2,
            MessageType::Subscription => 3,
            MessageType::SubscriptionResponse => 4,
            MessageType::Error => 5,
        }
    }

    pub fn from_wire(code: u8) -> Option<MessageType> {
        match code {
            0 => Some(MessageType::Command),
            1 => Some(MessageType::CommandResponse),
            2 => Some(MessageType::Notification),
            3 => Some(MessageType::Subscription),
            4 => Some(MessageType::SubscriptionResponse),
            5 => Some(MessageType::Error),
            _ => None,
        }
    }
}

/// `NcMethodStatus`. THESE NUMBERS ARE NOT VERIFIABLE AGAINST THIS TREE.
///
/// The IS-12 schemas bound `status` to 0..65535 and delegate its meaning to
/// MS-05-02, which is not harvested here. Every value below is the
/// specification's, carried in from outside; PLAN-317.01 records that gap and
/// harvesting MS-05-02 is what closes it. Nothing in this crate depends on a
/// value being *right* -- only on its being used consistently -- so a wrong
/// number here is a wrong number on the wire and no test in this crate can see
/// it. That is the honest limit of what a model with no counterparty can prove.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MethodStatus {
    Ok,
    BadCommandFormat,
    BadOid,
    Readonly,
    InvalidRequest,
    ParameterError,
    MethodNotImplemented,
    PropertyNotImplemented,
}

impl MethodStatus {
    pub fn wire(self) -> u16 {
        match self {
            MethodStatus::Ok => 200,
            MethodStatus::BadCommandFormat => 400,
            MethodStatus::BadOid => 404,
            MethodStatus::Readonly => 405,
            MethodStatus::InvalidRequest => 406,
            MethodStatus::ParameterError => 417,
            MethodStatus::MethodNotImplemented => 501,
            MethodStatus::PropertyNotImplemented => 502,
        }
    }
}

/// `NcPropertyChangeType`, the `changeType` of a PropertyChanged event.
/// Only `ValueChanged` is ever emitted here: this model holds no sequences.
pub const CHANGE_TYPE_VALUE_CHANGED: u16 = 0;

/// The `{level, index}` pair. ONE struct for three fields that are the same
/// shape in the schemas and are drawn as three separate definitions there:
/// `methodId` (command-message), `propertyId` (property-changed-event-data)
/// and `eventId` (notification-message). Both components are `minimum: 1`.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub struct ElementId {
    pub level: u16,
    pub index: u16,
}

impl ElementId {
    pub fn new(level: u16, index: u16) -> ElementId {
        ElementId { level, index }
    }
}

/// One entry of a Command message's `commands` array.
/// Required: `handle`, `oid`, `methodId`. `arguments` is optional.
#[derive(Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Command {
    pub handle: u32,
    pub oid: u32,
    pub method_id: ElementId,
    #[serde(default)]
    pub arguments: Option<Value>,
}

impl Command {
    /// The numeric bounds the schema states, checked rather than assumed:
    /// `handle` 1..=65535, `oid` >= 1, `methodId.level` >= 1, `.index` >= 1.
    ///
    /// serde already refuses a missing or wrongly-typed field, so this covers
    /// exactly the half serde cannot see. Returns the sentence to put in an
    /// `errorMessage`, or None when the command is inside the schema.
    pub fn outside_schema(&self) -> Option<String> {
        if self.handle < 1 || self.handle > 65535 {
            return Some(format!("handle {} is outside 1..65535", self.handle));
        }
        if self.oid < 1 {
            return Some("oid must be 1 or greater".to_string());
        }
        if self.method_id.level < 1 || self.method_id.index < 1 {
            return Some("methodId level and index must both be 1 or greater".to_string());
        }
        None
    }
}

/// messageType 0. `commands` and `messageType` are both required.
#[derive(Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CommandMessage {
    pub message_type: u8,
    pub commands: Vec<Command>,
}

/// `NcMethodResult` on the wire: `status` required, the other two optional.
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct MethodResult {
    pub status: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<Value>,
}

impl MethodResult {
    /// A returned value. `Some(Value::Null)` is a real null on the wire and is
    /// not the same thing as omitting the field, which is why this takes the
    /// `Option` rather than a bare `Value`.
    pub fn ok(value: Option<Value>) -> MethodResult {
        MethodResult { status: MethodStatus::Ok.wire(), error_message: None, value }
    }

    pub fn failed(status: MethodStatus, reason: String) -> MethodResult {
        MethodResult { status: status.wire(), error_message: Some(reason), value: None }
    }
}

/// One entry of a CommandResponse's `responses` array: `handle` + `result`.
/// The handle MUST match the command it answers -- Protocol_messaging.md.
#[derive(Serialize, Clone, Debug)]
pub struct CommandResponse {
    pub handle: u32,
    pub result: MethodResult,
}

/// messageType 1.
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CommandResponseMessage {
    pub message_type: u8,
    pub responses: Vec<CommandResponse>,
}

impl CommandResponseMessage {
    pub fn new(responses: Vec<CommandResponse>) -> CommandResponseMessage {
        CommandResponseMessage { message_type: MessageType::CommandResponse.wire(), responses }
    }
}

/// messageType 5. For what a CommandResponse cannot answer -- no messageType,
/// no handle, invalid JSON. All three fields are required by the schema.
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ErrorMessage {
    pub message_type: u8,
    pub status: u16,
    pub error_message: String,
}

impl ErrorMessage {
    pub fn new(status: MethodStatus, reason: String) -> ErrorMessage {
        ErrorMessage {
            message_type: MessageType::Error.wire(),
            status: status.wire(),
            error_message: reason,
        }
    }
}

/// messageType 3: the OIDs a controller wants notifications from.
#[derive(Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionMessage {
    pub message_type: u8,
    pub subscriptions: Vec<u32>,
}

/// messageType 4. Subscribing_to_events.md is explicit that this array is the
/// ACCEPTED subset, not an echo: its worked example drops OID 111 "because it
/// was not a valid OID for subscribing".
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionResponseMessage {
    pub message_type: u8,
    pub subscriptions: Vec<u32>,
}

impl SubscriptionResponseMessage {
    pub fn new(subscriptions: Vec<u32>) -> SubscriptionResponseMessage {
        SubscriptionResponseMessage {
            message_type: MessageType::SubscriptionResponse.wire(),
            subscriptions,
        }
    }
}

/// `property-changed-event-data`. `sequenceItemIndex` is REQUIRED and nullable,
/// so it serializes as an explicit null -- not as an absent field.
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PropertyChanged {
    pub property_id: ElementId,
    pub change_type: u16,
    pub value: Value,
    pub sequence_item_index: Option<u32>,
}

/// One entry of a Notification's `notifications` array.
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Notification {
    pub oid: u32,
    pub event_id: ElementId,
    pub event_data: PropertyChanged,
}

/// messageType 2.
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct NotificationMessage {
    pub message_type: u8,
    pub notifications: Vec<Notification>,
}

impl NotificationMessage {
    pub fn new(notifications: Vec<Notification>) -> NotificationMessage {
        NotificationMessage { message_type: MessageType::Notification.wire(), notifications }
    }
}

/// Just enough of any message to decide which one it is. base-message.json
/// requires `messageType` and permits anything else alongside it.
#[derive(Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct BaseMessage {
    pub message_type: u8,
}
