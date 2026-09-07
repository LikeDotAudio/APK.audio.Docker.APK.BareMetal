// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! What is worth asking a NetBox for, and what its answers mean.
//!
//! WHAT THIS OWNS. The closed set of collections this bench cares about
//! ([`COLLECTIONS`]), the shape of each reading, and the reduction of a NetBox
//! object — which carries forty fields, half of them URLs back into the API —
//! down to the handful a display can draw. It owns no socket and no
//! credential: everything arrives through an [`api::Client`] the caller built.
//!
//! WHY THE SET IS CLOSED. NetBox 4.7 publishes over two hundred list routes.
//! Reading all of them on a timer would put the whole application's schema on
//! the bus every thirty seconds to answer a question nobody asked, and it would
//! make an added plugin silently change the size of a retained payload. The set
//! below is the DCIM and IPAM spine — where a thing is, what it is, and what
//! address it has — and adding to it is a deliberate edit here.
//!
//! EMPTY IS AN ANSWER, AND IT IS NOT ABSENCE. A fresh NetBox answers `count: 0`
//! to every route in [`COLLECTIONS`], and that is a complete, successful read
//! of an inventory nobody has filled in yet — measured against 4.7.0 on
//! 2026-09-07, when this crate was written against exactly that state. This is
//! the one place it differs from `apkaudio-trendnet`'s optional `vlans` leaf,
//! where a missing table means the firmware has no such MIB: here there is no
//! such thing as a collection that is not there, so a zero must never be
//! reported as a partial read. `inventory()` returns a row for every collection
//! including the zeroes, and that is why.
//!
//! THE ROWS ARE TRIMMED, NOT SUMMARISED. Every field kept below is copied from
//! the API answer unmodified; nothing here computes a status, renames a value
//! or fills a blank. A consumer of the bus and a consumer of `netbox-cli`'s
//! stdout must read the same words for the same object, and the cheapest way to
//! guarantee that is for this module to do no arithmetic.

use crate::api::{Client, Error};
use serde_json::{json, Map, Value};

/// The collections this bench asks about, as `(leafName, apiPath)`.
///
/// A CLOSED SET OF EIGHT — the DCIM spine, plus the IPAM routes that answer
/// "what address is it on". Sites, racks and manufacturers are the *where*;
/// device-types and devices are the *what*; interfaces, cables and
/// ip-addresses are the *how it is connected*. See the header for why this is
/// not simply every route NetBox has.
pub const COLLECTIONS: [(&str, &str); 8] = [
    ("sites", "dcim/sites/"),
    ("racks", "dcim/racks/"),
    ("manufacturers", "dcim/manufacturers/"),
    ("deviceTypes", "dcim/device-types/"),
    ("devices", "dcim/devices/"),
    ("interfaces", "dcim/interfaces/"),
    ("cables", "dcim/cables/"),
    ("ipAddresses", "ipam/ip-addresses/"),
];

/// How many rows one page carries when a caller does not say.
///
/// Fifty rather than everything: the retained `devices` payload is read by
/// every display that subscribes, and a bench that grows to four hundred
/// devices should not quietly turn one MQTT message into a megabyte. The
/// `count` published beside the rows is the whole collection, so a display can
/// always tell it is looking at a page.
pub const DEFAULT_PAGE: usize = 50;

/// `/api/status/`, trimmed to what is worth watching.
///
/// `rqWorkersRunning` IS THE ONE TO WATCH, and it is lifted to the top level
/// rather than left inside the raw document for that reason: `Netbox-Worker`
/// can be a running, healthy container with a dead `rqworker` inside it, and
/// the symptom otherwise appears hours later as a job that never finished.
/// Zero is not an error here — reporting it is this function's whole job — so
/// it is published as a number and judged by whoever reads it.
pub fn status(client: &Client) -> Result<Value, Error> {
    let document = client.status()?;
    Ok(json!({
        "netboxVersion": document.get("netbox-version").cloned().unwrap_or(Value::Null),
        "fullVersion": document.get("netbox-full-version").cloned().unwrap_or(Value::Null),
        "djangoVersion": document.get("django-version").cloned().unwrap_or(Value::Null),
        "pythonVersion": document.get("python-version").cloned().unwrap_or(Value::Null),
        "hostname": document.get("hostname").cloned().unwrap_or(Value::Null),
        "rqWorkersRunning": document.get("rq-workers-running").cloned().unwrap_or(Value::Null),
        "plugins": plugin_names(&document),
    }))
}

/// How many of each collection there are — the cheapest complete answer to
/// "what is on the bench".
///
/// ONE REQUEST PER COLLECTION, each with `limit=1`, so this is eight small
/// round trips and no row bodies at all. A collection that FAILS is recorded
/// with its reason instead of being dropped: an inventory listing seven of
/// eight numbers with the eighth silently missing is worse than one that says
/// which route refused and why.
pub fn inventory(client: &Client) -> Result<Value, Error> {
    let mut counts = Map::new();
    let mut failures = Map::new();
    let mut total: u64 = 0;

    for (leaf, path) in COLLECTIONS {
        match client.count(path) {
            Ok(count) => {
                total += count;
                counts.insert(leaf.to_string(), json!(count));
            }
            Err(err) => {
                // A refusal on ONE route is not a refusal on the inventory: a
                // token can be scoped to DCIM and not IPAM, and the seven
                // routes that answered are still worth publishing.
                failures.insert(leaf.to_string(), json!(err.why()));
            }
        }
    }

    // Every route refused or failed. That is not an inventory with holes in it,
    // it is no inventory at all, and reporting it as `{}` would put the fault
    // on the display. The first reason is carried out rather than invented.
    if counts.is_empty() {
        let why = failures
            .values()
            .next()
            .and_then(Value::as_str)
            .unwrap_or("no collection could be read")
            .to_string();
        return Err(Error::Failed(why));
    }

    Ok(json!({
        "objects": total,
        "counts": Value::Object(counts),
        "unreadable": Value::Object(failures),
    }))
}

/// The device rows themselves, trimmed.
///
/// `count` is the whole collection and `devices` is one page of it — see
/// [`DEFAULT_PAGE`] for why those are allowed to differ, and note that they
/// are published side by side so nothing downstream has to guess.
pub fn devices(client: &Client, page: usize) -> Result<Value, Error> {
    let (count, rows) = client.list("dcim/devices/", page)?;
    Ok(json!({
        "count": count,
        "returned": rows.len(),
        "devices": rows.iter().map(device_row).collect::<Vec<_>>(),
    }))
}

/// The sites, trimmed. The coarsest *where* NetBox has, and the one a bench
/// with a single room still fills in.
pub fn sites(client: &Client, page: usize) -> Result<Value, Error> {
    let (count, rows) = client.list("dcim/sites/", page)?;
    Ok(json!({
        "count": count,
        "returned": rows.len(),
        "sites": rows.iter().map(|row| json!({
            "id": row.get("id").cloned().unwrap_or(Value::Null),
            "name": row.get("name").cloned().unwrap_or(Value::Null),
            "slug": row.get("slug").cloned().unwrap_or(Value::Null),
            "status": nested_label(row, "status"),
            "deviceCount": row.get("device_count").cloned().unwrap_or(Value::Null),
            "rackCount": row.get("rack_count").cloned().unwrap_or(Value::Null),
        })).collect::<Vec<_>>(),
    }))
}

/// The racks, trimmed — including `uHeight`, because a rack elevation is the
/// one drawing this whole inventory exists to make possible.
pub fn racks(client: &Client, page: usize) -> Result<Value, Error> {
    let (count, rows) = client.list("dcim/racks/", page)?;
    Ok(json!({
        "count": count,
        "returned": rows.len(),
        "racks": rows.iter().map(|row| json!({
            "id": row.get("id").cloned().unwrap_or(Value::Null),
            "name": row.get("name").cloned().unwrap_or(Value::Null),
            "site": nested_name(row, "site"),
            "status": nested_label(row, "status"),
            "uHeight": row.get("u_height").cloned().unwrap_or(Value::Null),
            "deviceCount": row.get("device_count").cloned().unwrap_or(Value::Null),
        })).collect::<Vec<_>>(),
    }))
}

/// The IP addresses, trimmed. `assignedTo` is flattened to a name because the
/// raw field is a nested object carrying three URLs back into the API, and a
/// display that has to follow one of them to draw a label is a display making
/// requests this crate was written to make unnecessary.
pub fn ip_addresses(client: &Client, page: usize) -> Result<Value, Error> {
    let (count, rows) = client.list("ipam/ip-addresses/", page)?;
    Ok(json!({
        "count": count,
        "returned": rows.len(),
        "addresses": rows.iter().map(|row| json!({
            "id": row.get("id").cloned().unwrap_or(Value::Null),
            "address": row.get("address").cloned().unwrap_or(Value::Null),
            "family": row.get("family").and_then(|f| f.get("value")).cloned().unwrap_or(Value::Null),
            "status": nested_label(row, "status"),
            "dnsName": row.get("dns_name").cloned().unwrap_or(Value::Null),
            "assignedTo": nested_name(row, "assigned_object"),
        })).collect::<Vec<_>>(),
    }))
}

/// One device row, cut to what a rack drawing and a device list both need.
///
/// The nested references — site, rack, role, device type, primary IP — are
/// flattened to their display strings HERE and not by the consumer, so the bus
/// payload and the CLI's stdout carry the same words. A `null` means NetBox had
/// no value, never that this function could not find one.
fn device_row(row: &Value) -> Value {
    json!({
        "id": row.get("id").cloned().unwrap_or(Value::Null),
        "name": row.get("name").cloned().unwrap_or(Value::Null),
        "status": nested_label(row, "status"),
        "site": nested_name(row, "site"),
        "rack": nested_name(row, "rack"),
        // `position` is the U the device's bottom sits at, and it is a float
        // in NetBox 4 because half-U mounts exist. Copied as it arrives.
        "position": row.get("position").cloned().unwrap_or(Value::Null),
        "role": nested_name(row, "role"),
        "deviceType": nested_display(row, "device_type"),
        "manufacturer": row
            .get("device_type")
            .map(|dt| nested_name(dt, "manufacturer"))
            .unwrap_or(Value::Null),
        "serial": row.get("serial").cloned().unwrap_or(Value::Null),
        "primaryIp": row
            .get("primary_ip")
            .and_then(|ip| ip.get("address"))
            .cloned()
            .unwrap_or(Value::Null),
    })
}

/// `{"name": …}` out of a nested reference, or null.
///
/// NULL RATHER THAN AN EMPTY STRING, and rather than the string "null": a
/// device that is racked nowhere and a device whose rack is called "" are
/// different facts, and a display drawing the second one has been lied to.
fn nested_name(row: &Value, key: &str) -> Value {
    row.get(key)
        .and_then(|value| value.get("name"))
        .cloned()
        .unwrap_or(Value::Null)
}

/// `{"display": …}` out of a nested reference, or null. Device types have no
/// `name` — their human-readable string is `display`, and `model` is the half
/// of it that omits the manufacturer.
fn nested_display(row: &Value, key: &str) -> Value {
    row.get(key)
        .and_then(|value| value.get("display").or_else(|| value.get("model")))
        .cloned()
        .unwrap_or(Value::Null)
}

/// `{"label": …}` out of a choice field, or null.
///
/// A NetBox choice is `{"value": "active", "label": "Active"}`. The LABEL is
/// taken because it is what NetBox itself renders, so a screen drawn from this
/// bus payload matches the screen drawn from NetBox's own UI. The `value` is
/// the machine-stable half and is deliberately not carried: nothing downstream
/// branches on it, and publishing both invites two answers to one question.
fn nested_label(row: &Value, key: &str) -> Value {
    row.get(key)
        .and_then(|value| value.get("label"))
        .cloned()
        .unwrap_or(Value::Null)
}

/// The installed plugin names, sorted. `{}` on a stock stack, which is the
/// measured state of this bench's NetBox and is worth publishing as such: a
/// plugin appearing is a change to what the API answers.
fn plugin_names(document: &Value) -> Value {
    let mut names: Vec<&str> = document
        .get("plugins")
        .and_then(Value::as_object)
        .map(|map| map.keys().map(String::as_str).collect())
        .unwrap_or_default();
    names.sort_unstable();
    json!(names)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The set is closed, it is eight, and no two leaves share a name — a
    /// duplicate would make a published payload silently overwrite a sibling.
    #[test]
    fn the_collection_set_is_closed_and_distinct() {
        let mut leaves: Vec<&str> = COLLECTIONS.iter().map(|(leaf, _)| *leaf).collect();
        let total = leaves.len();
        leaves.sort_unstable();
        leaves.dedup();
        assert_eq!(leaves.len(), total, "two collections share a leaf name");

        let mut paths: Vec<&str> = COLLECTIONS.iter().map(|(_, path)| *path).collect();
        paths.sort_unstable();
        paths.dedup();
        assert_eq!(paths.len(), total, "two collections share an API path");
    }

    /// Every path is written the way `api::Client::url_for` expects: from the
    /// API root, no leading slash, no `api/` prefix of its own.
    #[test]
    fn every_path_is_written_from_the_api_root() {
        for (leaf, path) in COLLECTIONS {
            assert!(!path.starts_with('/'), "{leaf}: {path} has a leading slash");
            assert!(!path.starts_with("api/"), "{leaf}: {path} repeats the api root");
            assert!(path.ends_with('/'), "{leaf}: {path} is missing its trailing slash");
        }
    }

    /// A device with every reference populated flattens to display strings and
    /// keeps nothing nested. This is the row a rack drawing is made of.
    #[test]
    fn a_full_device_row_flattens_to_strings() {
        let raw = json!({
            "id": 7,
            "name": "APK-SW-01",
            "status": { "value": "active", "label": "Active" },
            "site": { "id": 1, "name": "Bench", "url": "http://x/api/dcim/sites/1/" },
            "rack": { "id": 2, "name": "Rack A" },
            "position": 12.5,
            "role": { "id": 3, "name": "Switch" },
            "device_type": {
                "id": 4,
                "model": "M4350-12X12F",
                "display": "Netgear M4350-12X12F",
                "manufacturer": { "id": 5, "name": "Netgear" }
            },
            "serial": "ABC123",
            "primary_ip": { "id": 6, "address": "10.201.100.190/24" }
        });
        let row = device_row(&raw);
        assert_eq!(row["name"], "APK-SW-01");
        assert_eq!(row["status"], "Active");
        assert_eq!(row["site"], "Bench");
        assert_eq!(row["rack"], "Rack A");
        assert_eq!(row["position"], 12.5);
        assert_eq!(row["role"], "Switch");
        assert_eq!(row["deviceType"], "Netgear M4350-12X12F");
        assert_eq!(row["manufacturer"], "Netgear");
        assert_eq!(row["primaryIp"], "10.201.100.190/24");
        // Nothing nested survived: a consumer never has to follow a NetBox URL.
        for (_, value) in row.as_object().unwrap() {
            assert!(!value.is_object(), "a nested reference reached the payload");
        }
    }

    /// A device that is racked nowhere says null, not "" and not "null". The
    /// two are different facts and a drawing made from the second is wrong.
    #[test]
    fn an_unracked_device_says_null_rather_than_empty() {
        let raw = json!({ "id": 1, "name": "loose", "rack": null, "site": null });
        let row = device_row(&raw);
        assert!(row["rack"].is_null());
        assert!(row["site"].is_null());
        assert!(row["position"].is_null());
        assert_ne!(row["rack"], "");
    }

    /// A device type with no `display` falls back to `model` rather than to
    /// null — NetBox has answered both shapes across 4.x.
    #[test]
    fn a_device_type_without_display_falls_back_to_model() {
        let raw = json!({ "device_type": { "model": "TEG-240WS" } });
        assert_eq!(nested_display(&raw, "device_type"), "TEG-240WS");
    }

    /// A choice field yields its label, which is what NetBox's own UI renders.
    #[test]
    fn a_choice_field_yields_the_label_netbox_renders() {
        let raw = json!({ "status": { "value": "offline", "label": "Offline" } });
        assert_eq!(nested_label(&raw, "status"), "Offline");
        assert!(nested_label(&raw, "absent").is_null());
    }

    /// A stock stack has no plugins, and that is `[]` rather than null — the
    /// measured state of this bench's NetBox 4.7.0.
    #[test]
    fn a_stock_stack_publishes_an_empty_plugin_list() {
        assert_eq!(plugin_names(&json!({ "plugins": {} })), json!([] as [&str; 0]));
        assert_eq!(plugin_names(&json!({})), json!([] as [&str; 0]));
        assert_eq!(
            plugin_names(&json!({ "plugins": { "zed": "1", "abc": "2" } })),
            json!(["abc", "zed"])
        );
    }
}
