// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
use apkaudio_ncp::NcpDevice;
use serde_json::{json, Value};

// JSON in, JSON out -- the whole point of putting the model in a crate with no
// sockets. Every message below is the shape the harvested IS-12 v1.0.1
// documentation quotes in its own worked examples, so a failure here is a
// disagreement with the specification rather than with a previous run of this
// file.
//
// Source for each: `APK:Softapps/Documentation Management/WebScraper/scrapes/
// specs-amwa-tv-is-12-MD/is-12/releases/v1.0.1/docs/`.

fn ask(device: &mut NcpDevice, request: Value) -> Value {
    let reply = device.handle(&request.to_string());
    serde_json::from_str(&reply).expect("a device always answers with valid JSON")
}

fn get(oid: u32, level: u16, index: u16) -> Value {
    json!({
        "messageType": 0,
        "commands": [{
            "handle": 1,
            "oid": oid,
            "methodId": { "level": 1, "index": 1 },
            "arguments": { "id": { "level": level, "index": index } }
        }]
    })
}

fn set(oid: u32, level: u16, index: u16, value: Value) -> Value {
    json!({
        "messageType": 0,
        "commands": [{
            "handle": 2,
            "oid": oid,
            "methodId": { "level": 1, "index": 2 },
            "arguments": { "id": { "level": level, "index": index }, "value": value }
        }]
    })
}

// -- Sending_commands.md -------------------------------------------------

#[test]
fn generic_getter_returns_the_class_id_as_a_sequence() {
    let mut device = NcpDevice::new();
    let reply = ask(&mut device, get(1, 1, 1));
    assert_eq!(reply["messageType"], 1);
    assert_eq!(reply["responses"][0]["handle"], 1);
    assert_eq!(reply["responses"][0]["result"]["status"], 200);
    assert_eq!(reply["responses"][0]["result"]["value"], json!([1, 1]));
}

#[test]
fn generic_setter_writes_the_user_label_and_returns_status_only() {
    let mut device = NcpDevice::new();
    let reply = ask(&mut device, set(1, 1, 6, json!("My new label")));
    assert_eq!(reply["responses"][0]["result"]["status"], 200);
    // The specification's own example response carries `status` and nothing
    // else, so a `value` key here would be a shape the controller must ignore.
    assert!(reply["responses"][0]["result"].get("value").is_none());

    let read_back = ask(&mut device, get(1, 1, 6));
    assert_eq!(read_back["responses"][0]["result"]["value"], "My new label");
}

#[test]
fn the_handle_of_the_response_pairs_with_the_command() {
    let mut device = NcpDevice::new();
    let reply = ask(
        &mut device,
        json!({
            "messageType": 0,
            "commands": [
                { "handle": 41, "oid": 1, "methodId": { "level": 1, "index": 1 },
                  "arguments": { "id": { "level": 1, "index": 1 } } },
                { "handle": 42, "oid": 4, "methodId": { "level": 1, "index": 1 },
                  "arguments": { "id": { "level": 1, "index": 5 } } }
            ]
        }),
    );
    assert_eq!(reply["responses"][0]["handle"], 41);
    assert_eq!(reply["responses"][1]["handle"], 42);
    assert_eq!(reply["responses"][1]["result"]["value"], "Gain");
}

// -- Exploring_the_device_model.md ---------------------------------------

#[test]
fn the_root_block_members_carry_every_descriptor_field_the_example_shows() {
    let mut device = NcpDevice::new();
    let reply = ask(&mut device, get(1, 2, 2));
    let members = reply["responses"][0]["result"]["value"]
        .as_array()
        .expect("members is a sequence")
        .clone();
    assert_eq!(members.len(), 4);

    let first = &members[0];
    for field in ["role", "oid", "constantOid", "classId", "userLabel", "owner", "description"] {
        assert!(first.get(field).is_some(), "descriptor is missing {field}");
    }
    assert_eq!(first["role"], "DeviceManager");
    assert_eq!(first["oid"], 2);
    assert_eq!(first["classId"], json!([1, 3, 1]));
    assert_eq!(first["owner"], 1);
    assert_eq!(members[1]["role"], "ClassManager");
    assert_eq!(members[1]["classId"], json!([1, 3, 2]));
}

#[test]
fn the_members_view_follows_the_tree_rather_than_a_stored_copy() {
    let mut device = NcpDevice::new();
    ask(&mut device, set(4, 1, 6, json!("Main output")));
    let reply = ask(&mut device, get(1, 2, 2));
    let members = reply["responses"][0]["result"]["value"].as_array().unwrap().clone();
    let gain = members.iter().find(|entry| entry["oid"] == 4).unwrap();
    assert_eq!(gain["userLabel"], "Main output");
}

#[test]
fn get_member_descriptors_refuses_anything_that_is_not_a_block() {
    let mut device = NcpDevice::new();
    let reply = ask(
        &mut device,
        json!({
            "messageType": 0,
            "commands": [{ "handle": 1, "oid": 4,
                           "methodId": { "level": 2, "index": 1 }, "arguments": {} }]
        }),
    );
    assert_eq!(reply["responses"][0]["result"]["status"], 501);
}

// -- Class_definition_discovery.md ---------------------------------------

#[test]
fn the_class_catalogue_lists_one_entry_per_distinct_class_in_the_tree() {
    let mut device = NcpDevice::new();
    let reply = ask(&mut device, get(3, 3, 1));
    let classes = reply["responses"][0]["result"]["value"].as_array().unwrap().clone();
    assert_eq!(classes.len(), 5);
    let ids: Vec<&Value> = classes.iter().map(|entry| &entry["classId"]).collect();
    assert!(ids.contains(&&json!([1, 1])));
    assert!(ids.contains(&&json!([1, 3, 1])));
    assert!(ids.contains(&&json!([1, 3, 2])));
}

// -- Constraints: the assertion PLAN-317.01's verification names --------

#[test]
fn a_gain_inside_its_constraint_is_accepted() {
    let mut device = NcpDevice::new();
    let reply = ask(&mut device, set(4, 3, 1, json!(-12.5)));
    assert_eq!(reply["responses"][0]["result"]["status"], 200);
    let read_back = ask(&mut device, get(4, 3, 1));
    assert_eq!(read_back["responses"][0]["result"]["value"], -12.5);
}

#[test]
fn a_gain_outside_its_constraint_is_refused_and_not_clamped() {
    let mut device = NcpDevice::new();
    let reply = ask(&mut device, set(4, 3, 1, json!(48.0)));
    assert_eq!(reply["responses"][0]["result"]["status"], 417);
    assert!(reply["responses"][0]["result"]["errorMessage"]
        .as_str()
        .unwrap()
        .contains("-100..20"));

    // Refused means UNCHANGED. A clamp would answer 200 with 20.0 and the
    // controller could not tell that from success.
    let read_back = ask(&mut device, get(4, 3, 1));
    assert_eq!(read_back["responses"][0]["result"]["value"], 0.0);
}

#[test]
fn the_lower_and_upper_bounds_are_themselves_inside_the_constraint() {
    let mut device = NcpDevice::new();
    assert_eq!(ask(&mut device, set(4, 3, 1, json!(-100.0)))["responses"][0]["result"]["status"], 200);
    assert_eq!(ask(&mut device, set(4, 3, 1, json!(20.0)))["responses"][0]["result"]["status"], 200);
    assert_eq!(ask(&mut device, set(4, 3, 1, json!(20.001)))["responses"][0]["result"]["status"], 417);
}

// -- Refusals ------------------------------------------------------------

#[test]
fn a_set_on_a_read_only_property_is_refused() {
    let mut device = NcpDevice::new();
    let reply = ask(&mut device, set(1, 1, 1, json!([9, 9])));
    assert_eq!(reply["responses"][0]["result"]["status"], 405);
}

#[test]
fn an_unknown_oid_is_a_bad_oid_and_not_a_parse_failure() {
    let mut device = NcpDevice::new();
    let reply = ask(&mut device, get(9999, 1, 1));
    assert_eq!(reply["responses"][0]["result"]["status"], 404);
}

#[test]
fn a_property_the_member_does_not_carry_is_not_implemented() {
    let mut device = NcpDevice::new();
    let reply = ask(&mut device, get(4, 2, 2));
    assert_eq!(reply["responses"][0]["result"]["status"], 502);
}

#[test]
fn a_set_of_the_wrong_type_is_refused_rather_than_coerced() {
    let mut device = NcpDevice::new();
    let reply = ask(&mut device, set(5, 3, 1, json!("true")));
    assert_eq!(reply["responses"][0]["result"]["status"], 406);
    let read_back = ask(&mut device, get(5, 3, 1));
    assert_eq!(read_back["responses"][0]["result"]["value"], false);
}

#[test]
fn null_blanks_a_user_label_and_nothing_else() {
    let mut device = NcpDevice::new();
    assert_eq!(ask(&mut device, set(4, 1, 6, Value::Null))["responses"][0]["result"]["status"], 200);
    assert_eq!(ask(&mut device, set(4, 3, 1, Value::Null))["responses"][0]["result"]["status"], 406);
}

#[test]
fn an_unimplemented_method_says_so_instead_of_answering() {
    let mut device = NcpDevice::new();
    let reply = ask(
        &mut device,
        json!({
            "messageType": 0,
            "commands": [{ "handle": 1, "oid": 1,
                           "methodId": { "level": 1, "index": 7 }, "arguments": {} }]
        }),
    );
    assert_eq!(reply["responses"][0]["result"]["status"], 501);
}

// -- The messages a controller cannot pair -------------------------------

#[test]
fn invalid_json_comes_back_as_an_error_message_not_a_panic() {
    let mut device = NcpDevice::new();
    let reply: Value = serde_json::from_str(&device.handle("{ not json")).unwrap();
    assert_eq!(reply["messageType"], 5);
    assert_eq!(reply["status"], 400);
    assert!(reply["errorMessage"].as_str().unwrap().len() > 0);
}

#[test]
fn a_message_type_outside_the_enum_is_an_error_message() {
    let mut device = NcpDevice::new();
    let reply = ask(&mut device, json!({ "messageType": 9 }));
    assert_eq!(reply["messageType"], 5);
    assert_eq!(reply["status"], 400);
}

#[test]
fn a_message_only_a_device_sends_is_refused_when_sent_to_one() {
    let mut device = NcpDevice::new();
    let reply = ask(&mut device, json!({ "messageType": 2, "notifications": [] }));
    assert_eq!(reply["messageType"], 5);
    assert_eq!(reply["status"], 406);
}

#[test]
fn a_handle_outside_the_schema_range_cannot_be_paired_so_it_is_an_error_message() {
    let mut device = NcpDevice::new();
    let reply = ask(
        &mut device,
        json!({
            "messageType": 0,
            "commands": [{ "handle": 0, "oid": 1,
                           "methodId": { "level": 1, "index": 1 },
                           "arguments": { "id": { "level": 1, "index": 1 } } }]
        }),
    );
    assert_eq!(reply["messageType"], 5);
    assert_eq!(reply["status"], 400);
}

// -- Subscribing_to_events.md --------------------------------------------

#[test]
fn the_subscription_response_drops_an_oid_that_cannot_be_subscribed() {
    let mut device = NcpDevice::new();
    let reply = ask(&mut device, json!({ "messageType": 3, "subscriptions": [1, 4, 111] }));
    assert_eq!(reply["messageType"], 4);
    assert_eq!(reply["subscriptions"], json!([1, 4]));
}

#[test]
fn a_set_on_a_subscribed_member_queues_the_property_changed_event() {
    let mut device = NcpDevice::new();
    ask(&mut device, json!({ "messageType": 3, "subscriptions": [4] }));
    assert!(device.take_notifications().is_none());

    ask(&mut device, set(4, 1, 6, json!("Input 1")));
    let raw = device.take_notifications().expect("a subscribed Set notifies");
    let notification: Value = serde_json::from_str(&raw).unwrap();

    assert_eq!(notification["messageType"], 2);
    assert_eq!(notification["notifications"][0]["oid"], 4);
    assert_eq!(notification["notifications"][0]["eventId"], json!({ "level": 1, "index": 1 }));
    let event = &notification["notifications"][0]["eventData"];
    assert_eq!(event["propertyId"], json!({ "level": 1, "index": 6 }));
    assert_eq!(event["changeType"], 0);
    assert_eq!(event["value"], "Input 1");
    // Required and nullable, so it is present as an explicit null.
    assert!(event.get("sequenceItemIndex").is_some());
    assert!(event["sequenceItemIndex"].is_null());

    assert!(device.take_notifications().is_none(), "the queue drains");
}

#[test]
fn an_unsubscribed_member_produces_no_notification() {
    let mut device = NcpDevice::new();
    ask(&mut device, json!({ "messageType": 3, "subscriptions": [4] }));
    ask(&mut device, set(5, 3, 1, json!(true)));
    assert!(device.take_notifications().is_none());
}

#[test]
fn a_refused_set_notifies_nobody() {
    let mut device = NcpDevice::new();
    ask(&mut device, json!({ "messageType": 3, "subscriptions": [4] }));
    ask(&mut device, set(4, 3, 1, json!(999.0)));
    assert!(device.take_notifications().is_none());
}

// -- The schema's own numeric bounds -------------------------------------

#[test]
fn a_property_id_below_one_is_outside_the_schema() {
    let mut device = NcpDevice::new();
    let reply = ask(&mut device, get(1, 0, 1));
    assert_eq!(reply["responses"][0]["result"]["status"], 406);
}

#[test]
fn an_oid_below_one_is_outside_the_schema() {
    let mut device = NcpDevice::new();
    let reply = ask(&mut device, get(0, 1, 1));
    assert_eq!(reply["responses"][0]["result"]["status"], 400);
}
