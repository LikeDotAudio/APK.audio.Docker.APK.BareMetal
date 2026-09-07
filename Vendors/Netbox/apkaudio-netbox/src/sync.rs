// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! A discovered instrument, written into NetBox as a device.
//!
//! WHAT THIS OWNS. The mapping from one `DeviceRecord` — the retained document
//! at `APK.audio/Discovery/{protocol}/{deviceId}` that every hunter on this
//! bench publishes — onto the four NetBox objects a device cannot exist
//! without, and the get-or-create that makes writing it twice the same as
//! writing it once. It owns no socket and no broker: records arrive as
//! `serde_json::Value` from whoever read them.
//!
//! THIS IS THE ONLY MODULE IN THE CRATE THAT WRITES. `api.rs` reads; this sends
//! POSTs and PATCHes, through [`Writer`], which is a separate type holding a
//! separate token for exactly that reason. A caller holding a [`crate::api::Client`]
//! cannot accidentally write, because the method does not exist on it.
//!
//! ## The four objects, and why a device needs all of them
//!
//! NetBox refuses a device without a `site`, a `role` and a `device_type`, and
//! a device type without a `manufacturer`. That is not bureaucracy — it is the
//! schema saying an inventory entry nobody can locate or classify is not an
//! inventory entry. So one discovered instrument becomes up to four writes the
//! first time and zero writes every time after:
//!
//! | NetBox object | Comes from | When two records share one |
//! |---|---|---|
//! | site | `--site`, one for the whole bench | always |
//! | manufacturer | `make` | every Google Cast device |
//! | device type | `model`, under that manufacturer | every 34401A |
//! | device role | `deviceClass` | every Media Player |
//!
//! ## `name` is the identity, and it is `deviceId`
//!
//! NetBox enforces device-name uniqueness within a site, so writing the
//! `deviceId` there makes this whole module idempotent BY THE DATABASE rather
//! than by a lookup that could race. `identity.rs` already spent a bug on two
//! agents deriving different ids for one instrument; nothing here derives a
//! second one.
//!
//! **A `deviceId` too long for the column is REFUSED, never truncated.** The
//! field is 64 characters and the two longest ids on this bench are 48, so this
//! costs nothing today — but two `dnssd:` ids share a 6-character prefix and
//! differ in a UUID, and truncation would merge two instruments into one row.
//! That is the duplicate-34401A failure again with the sign flipped, and a
//! refusal that names the record is the only safe answer. `asset_tag` is 50 and
//! gets the id only when it fits: NetBox allows many nulls there and exactly
//! one of any value, so a null is safe and a truncation would not be.
//!
//! ## An accepted PATCH is not an applied one
//!
//! Every write here is CONFIRMED against what NetBox answers, and the outcome
//! is decided by that answer rather than by the status code. A 2xx says the
//! request was well-formed; it does not say the value moved. Django REST
//! Framework drops a read-only or unrecognised key out of `validated_data`
//! **silently** — no error, no field named, 200 OK — so `site` can be patched
//! on a device that is still standing in the site it started in, and a caller
//! reading only the status would count that as `updated` and go quiet.
//!
//! So [`Writer::confirm`] re-reads the fields the PATCH asked to move and
//! insists the OLD value is gone. It costs no extra request in the normal
//! case: NetBox serialises the SAVED instance into its own reply, so the echo
//! is the database. Only a 204 with no body sends a second GET. A field that
//! did not move is [`Outcome::Refused`] with a line naming what it was, what
//! was asked for, and what it holds now — three different problems, and the
//! difference between "the write was ignored" and "something else set it".
//!
//! ## What it will not do
//!
//! It does not DELETE, and it does not clear a field a human filled in. A
//! device that stops being discovered is not a device that left the rack — the
//! network went quiet, or a hunter died — and an inventory of record that
//! forgets equipment because a probe missed a beat is worse than one that is
//! slightly stale. Retiring a device is a human's decision and there is no path
//! to it here.

use crate::api::{Client, Error};
use serde_json::{json, Map, Value};

/// NetBox's own column widths, measured against 4.7.0 with an `OPTIONS`
/// request on 2026-09-07 rather than read off a datasheet.
///
/// They are named because two of them decide behaviour rather than merely
/// bounding it — see the header on why `NAME_MAX` refuses and `ASSET_TAG_MAX`
/// omits.
pub const NAME_MAX: usize = 64;
/// `asset_tag` is unique-or-null in NetBox; an id past this is left null.
pub const ASSET_TAG_MAX: usize = 50;
/// `serial`, `slug` and `model` bounds, same measurement.
pub const SERIAL_MAX: usize = 50;
const SLUG_MAX: usize = 100;
const MODEL_MAX: usize = 100;
const DESCRIPTION_MAX: usize = 200;

/// What a hunter says when it does not know the make. Thirteen of the
/// thirty-five records on this bench carry it, all from `dnssd`.
const UNKNOWN_MAKE: &str = "-";

/// The manufacturer a make-less instrument is filed under.
///
/// A REAL ROW RATHER THAN A NULL, because `device_type` requires a
/// manufacturer and there is no such thing as a type without one. Naming the
/// gap is better than refusing to record the instrument at all.
pub const UNKNOWN_MANUFACTURER: &str = "Unknown";

/// The role a class-less instrument is filed under.
pub const UNKNOWN_ROLE: &str = "Discovered";

/// What happened to one record. Counted by the caller and printed as a summary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The device did not exist and now does.
    Created,
    /// It existed and something about it changed.
    Updated,
    /// It existed and NetBox already agreed with the bus.
    Unchanged,
    /// The record could not become a device, and it said why.
    Refused,
}

impl Outcome {
    pub fn word(&self) -> &'static str {
        match self {
            Outcome::Created => "created",
            Outcome::Updated => "updated",
            Outcome::Unchanged => "unchanged",
            Outcome::Refused => "refused",
        }
    }
}

/// One record's fate, as a line a person and a JSON consumer can both read.
#[derive(Debug, Clone)]
pub struct Wrote {
    pub device_id: String,
    pub outcome: Outcome,
    /// The NetBox id, once there is one.
    pub id: Option<u64>,
    /// Why, when the outcome is [`Outcome::Refused`].
    pub why: Option<String>,
}

impl Wrote {
    pub fn to_json(&self) -> Value {
        json!({
            "deviceId": self.device_id,
            "outcome": self.outcome.word(),
            "id": self.id,
            "why": self.why,
        })
    }
}

/// A write session: the read client plus a token that may write.
///
/// TWO TOKENS, NOT ONE, and it is the point of the type. The read key on this
/// bench answers 403 to a POST — measured, not assumed — so a `Writer` built
/// with it fails loudly on its first write instead of appearing to work. The
/// pair is minted under the `apkaudio` superuser and mirrored into the
/// repository's GitHub secrets as `NETBOX_API_TOKEN_READ` and
/// `NETBOX_API_TOKEN_WRITE`.
pub struct Writer {
    read: Client,
    write: Client,
    site: String,
    dry_run: bool,
}

/// A prerequisite object: either NetBox holds it, or a real run would create it.
///
/// THIS TYPE EXISTS BECAUSE A DRY RUN HAS NO IDS TO WORK WITH. The first
/// attempt here returned `0` for anything a rehearsal would have created, and
/// `0` then went out as a `manufacturer_id` FILTER on the next lookup — which
/// NetBox rejects with `400: Select a valid choice. 0 is not one of the
/// available choices.` So a rehearsal failed on all thirty-four records while a
/// real run would have succeeded, which is the exact opposite of what a dry run
/// is for.
///
/// [`Reference::Absent`] propagates instead: a device type under a manufacturer that
/// does not exist yet cannot be looked up, so it is not looked up. Nothing
/// downstream ever sees a fabricated id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reference {
    /// NetBox holds it, at this id.
    Have(u64),
    /// It is not there. On a real run this cannot happen — the create either
    /// succeeded or returned an error — so it means "a dry run would create it".
    Absent,
}

impl Reference {
    /// The id, or `0` for something that does not exist yet.
    ///
    /// ONLY EVER USED TO BUILD A BODY THAT WILL NOT BE SENT. Every caller that
    /// could put this on the wire checks [`Reference::is_absent`] first.
    fn id(self) -> u64 {
        match self {
            Reference::Have(id) => id,
            Reference::Absent => 0,
        }
    }

    fn is_absent(self) -> bool {
        matches!(self, Reference::Absent)
    }
}

impl Writer {
    /// `site` is the one place everything discovered on this bench is filed.
    ///
    /// ONE SITE AND NOT ONE PER PROTOCOL: a site in NetBox is a physical
    /// place, and `dnssd` is not a place. The protocol is recorded on the
    /// device's own description, where it belongs.
    pub fn new(base: &str, read_token: &str, write_token: &str, site: &str, dry_run: bool) -> Writer {
        Writer {
            read: Client::new(base, read_token),
            write: Client::new(base, write_token),
            site: site.to_string(),
            dry_run,
        }
    }

    /// Is this a rehearsal? A dry run resolves and reports but sends no POST.
    pub fn is_dry_run(&self) -> bool {
        self.dry_run
    }

    /// Write one discovered record into NetBox.
    ///
    /// The order matters and is the schema's, not a preference: manufacturer
    /// before device type, because a type names one; site and role before the
    /// device, because a device names all three.
    pub fn write_record(&self, record: &Value) -> Wrote {
        let device_id = record
            .get("deviceId")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();

        if device_id.is_empty() {
            return refused("", "the record carries no deviceId");
        }
        // See the header: a truncated id merges two instruments into one row.
        if device_id.chars().count() > NAME_MAX {
            return refused(
                &device_id,
                &format!(
                    "deviceId is {} characters and NetBox's name column is {NAME_MAX}; \
                     refusing rather than truncating into a collision",
                    device_id.chars().count()
                ),
            );
        }

        match self.ensure_device(record, &device_id) {
            Ok(wrote) => wrote,
            Err(err) => refused(&device_id, err.why()),
        }
    }

    /// The four prerequisites, then the device itself.
    fn ensure_device(&self, record: &Value, device_id: &str) -> Result<Wrote, Error> {
        let make = text(record, "make");
        let model = text(record, "model");
        let class = text(record, "deviceClass");

        let manufacturer_name = if make.is_empty() || make == UNKNOWN_MAKE {
            UNKNOWN_MANUFACTURER.to_string()
        } else {
            clip(&make, MODEL_MAX)
        };
        // A model-less record still needs a type, and the manufacturer name is
        // the most specific true thing left to call it.
        let model_name = if model.is_empty() {
            format!("{manufacturer_name} device")
        } else {
            clip(&model, MODEL_MAX)
        };
        let role_name = if class.is_empty() {
            UNKNOWN_ROLE.to_string()
        } else {
            clip(&class, MODEL_MAX)
        };

        // The slug is the key in all three cases — see `ensure_named`.
        let site = self.ensure_named("dcim/sites/", &slug(&self.site), &json!({
            "name": self.site,
            "slug": slug(&self.site),
        }))?;
        let manufacturer = self.ensure_named("dcim/manufacturers/", &slug(&manufacturer_name), &json!({
            "name": manufacturer_name,
            "slug": slug(&manufacturer_name),
        }))?;
        let role = self.ensure_named("dcim/device-roles/", &slug(&role_name), &json!({
            "name": role_name,
            "slug": slug(&role_name),
        }))?;
        // A device type is identified by (manufacturer, model), so the lookup
        // is scoped — two makers may both sell something called "Mini".
        let device_type = self.ensure_type(manufacturer, &model_name)?;

        let desired = self.device_body(record, device_id, site, role, device_type);
        // A device cannot reference an object that does not exist, so if any
        // prerequisite is still absent this is a rehearsal reporting a create.
        let pending = site.is_absent() || role.is_absent() || device_type.is_absent();
        self.upsert_device(device_id, desired, pending)
    }

    /// The device body this record wants NetBox to hold.
    ///
    /// EVERY FIELD IS COPIED, NONE IS COMPUTED. `description` is the readable
    /// label a person scanning a device list reads, since `name` is the
    /// machine-stable id; `comments` carries what the hunter said and where it
    /// heard it, so a row in NetBox can be traced back to a sighting.
    fn device_body(
        &self,
        record: &Value,
        device_id: &str,
        site: Reference,
        role: Reference,
        device_type: Reference,
    ) -> Map<String, Value> {
        let mut body = Map::new();
        body.insert("name".into(), json!(device_id));
        body.insert("site".into(), json!(site.id()));
        body.insert("role".into(), json!(role.id()));
        body.insert("device_type".into(), json!(device_type.id()));

        // `asset_tag` is unique-or-null: the id when it fits, null when not.
        // Never truncated, for the reason the module header gives.
        if device_id.chars().count() <= ASSET_TAG_MAX {
            body.insert("asset_tag".into(), json!(device_id));
        }

        let serial = text(record, "serial");
        if !serial.is_empty() {
            body.insert("serial".into(), json!(clip(&serial, SERIAL_MAX)));
        }

        let protocol = text(record, "protocol");
        let make = text(record, "make");
        let model = text(record, "model");
        let label = [make.as_str(), model.as_str()]
            .iter()
            .filter(|part| !part.is_empty() && **part != UNKNOWN_MAKE)
            .cloned()
            .collect::<Vec<_>>()
            .join(" ");
        let description = if label.is_empty() {
            format!("discovered over {protocol}")
        } else {
            format!("{label} — discovered over {protocol}")
        };
        body.insert("description".into(), json!(clip(&description, DESCRIPTION_MAX)));

        // The provenance, in NetBox's own free-text field. It is the answer to
        // "why is this row here", asked six months from now by somebody who
        // was not at the bench.
        let mut comments = vec![format!("deviceId: {device_id}")];
        for (label, key) in [("address", "address"), ("firmware", "firmware"), ("notes", "notes")] {
            let value = text(record, key);
            if !value.is_empty() {
                comments.push(format!("{label}: {value}"));
            }
        }
        comments.push("written by apkaudio-netbox from APK.audio/Discovery".to_string());
        body.insert("comments".into(), json!(comments.join("\n")));

        body
    }

    /// Get-or-create, answering where the object now stands.
    ///
    /// LOOKED UP BY **SLUG**, NOT BY NAME, and that is a measured correction
    /// rather than a preference. NetBox enforces uniqueness on the slug; the
    /// name is free text. This bench publishes both `AGILENT TECHNOLOGIES` and
    /// `Agilent Technologies` as makes, which are two names with one slug — so
    /// a lookup by name found nothing, the create was attempted, and NetBox
    /// answered `400: manufacturer with this slug already exists`. One
    /// instrument out of thirty-six was lost to it.
    ///
    /// Matching the way NetBox matches also gets the semantics right: two
    /// spellings of one manufacturer ARE one manufacturer, and filing them
    /// separately would be the duplicate this crate exists to avoid.
    fn ensure_named(&self, path: &str, slug: &str, body: &Value) -> Result<Reference, Error> {
        if let Some(id) = self.find(path, &[("slug", slug)])? {
            return Ok(Reference::Have(id));
        }
        self.create(path, body)
    }

    /// Get-or-create a device type, scoped to its manufacturer.
    ///
    /// A MANUFACTURER THAT DOES NOT EXIST SHORT-CIRCUITS, and that is the whole
    /// reason [`Reference`] exists — see its doc comment. Scoping a lookup to an id
    /// NetBox has never issued is a 400, not an empty result.
    fn ensure_type(&self, manufacturer: Reference, model: &str) -> Result<Reference, Error> {
        let Reference::Have(manufacturer) = manufacturer else {
            return Ok(Reference::Absent);
        };
        // The slug is unique across ALL manufacturers, so it carries the
        // manufacturer id: two makers with a model called "Mini" would
        // otherwise collide on `mini`. Looked up by that same slug, for the
        // reason `ensure_named` gives — two spellings of one model are one
        // model to NetBox, and a lookup by model text would miss the row and
        // then fail to create it.
        let type_slug = clip(&format!("{}-{}", slug(model), manufacturer), SLUG_MAX);
        if let Some(id) = self.find("dcim/device-types/", &[("slug", type_slug.as_str())])? {
            return Ok(Reference::Have(id));
        }
        self.create(
            "dcim/device-types/",
            &json!({
                "manufacturer": manufacturer,
                "model": model,
                "slug": type_slug,
            }),
        )
    }

    /// Create the device, or patch the one already wearing this name.
    fn upsert_device(
        &self,
        device_id: &str,
        desired: Map<String, Value>,
        pending: bool,
    ) -> Result<Wrote, Error> {
        // A prerequisite is still missing, so no device can be referencing it
        // and there is nothing to compare against. Only a dry run reaches here.
        if pending {
            return Ok(Wrote {
                device_id: device_id.to_string(),
                outcome: Outcome::Created,
                id: None,
                why: Some("would create its site, role or device type first".into()),
            });
        }

        // Looked up by NAME, which is the id — see the header on why that is
        // the identity. One request, not a list-then-filter.
        let existing = self
            .read
            .get("dcim/devices/", &[("name", device_id), ("limit", "1")])?;
        let row = existing["results"].as_array().and_then(|rows| rows.first());

        let Some(row) = row else {
            if self.dry_run {
                return Ok(Wrote {
                    device_id: device_id.to_string(),
                    outcome: Outcome::Created,
                    id: None,
                    why: None,
                });
            }
            let created = self.create("dcim/devices/", &Value::Object(desired))?;
            return Ok(Wrote {
                device_id: device_id.to_string(),
                outcome: Outcome::Created,
                id: match created {
                    Reference::Have(id) => Some(id),
                    Reference::Absent => None,
                },
                why: None,
            });
        };

        let id = row["id"].as_u64();
        let changes = drift(row, &desired);
        if changes.is_empty() {
            return Ok(Wrote {
                device_id: device_id.to_string(),
                outcome: Outcome::Unchanged,
                id,
                why: None,
            });
        }
        if self.dry_run {
            return Ok(Wrote {
                device_id: device_id.to_string(),
                outcome: Outcome::Updated,
                id,
                why: Some(format!("would set {}", changes.keys().cloned().collect::<Vec<_>>().join(", "))),
            });
        }
        let Some(id) = id else {
            return Err(Error::Failed("an existing device answered no id".into()));
        };
        let echoed = self.patch(&format!("dcim/devices/{id}/"), &Value::Object(changes.clone()))?;
        // The header's reason: a 200 is not a change. This is the only place
        // that can tell them apart, because it is the only place still holding
        // the row as it stood before the write.
        self.confirm(id, row, &changes, echoed)?;
        Ok(Wrote {
            device_id: device_id.to_string(),
            outcome: Outcome::Updated,
            id: Some(id),
            why: None,
        })
    }

    /// The first id matching a filter, or `None`.
    fn find(&self, path: &str, filter: &[(&str, &str)]) -> Result<Option<u64>, Error> {
        let mut query: Vec<(&str, &str)> = filter.to_vec();
        query.push(("limit", "1"));
        let document = self.read.get(path, &query)?;
        Ok(document["results"]
            .as_array()
            .and_then(|rows| rows.first())
            .and_then(|row| row["id"].as_u64()))
    }

    /// POST, answering where the object now stands.
    fn create(&self, path: &str, body: &Value) -> Result<Reference, Error> {
        if self.dry_run {
            // A rehearsal sends nothing, so there is no id to answer with —
            // and inventing one is the defect [`Reference`] was introduced to fix.
            return Ok(Reference::Absent);
        }
        let document = self.write.send("POST", path, body)?;
        document["id"]
            .as_u64()
            .map(Reference::Have)
            .ok_or_else(|| Error::Failed(format!("{path} accepted the write and answered no id")))
    }

    /// PATCH, for the fields that drifted, answering what NetBox now holds.
    ///
    /// THE ANSWER IS THE POINT and it used to be thrown away — `.map(|_| ())`
    /// reduced a saved instance to "no error", which is how an ignored write
    /// and an applied one became the same outcome. [`Writer::confirm`] is what
    /// reads it.
    fn patch(&self, path: &str, body: &Value) -> Result<Value, Error> {
        self.write.send("PATCH", path, body)
    }

    /// Prove the PATCH moved what it asked to move, or fail naming the field.
    ///
    /// `echoed` is NetBox's own answer to the write. DRF serialises the
    /// instance AFTER saving it, so an object here is the database rather than
    /// a repeat of the request, and no second request is worth making. A
    /// `Null` is the 204 case `api::Client::send` documents — nothing was
    /// echoed, so the row is re-read before anything is claimed about it.
    ///
    /// A CONFIRMED FIELD IS ONE WHOSE OLD VALUE IS GONE, which is the check a
    /// status code cannot be. `drift` is reused rather than a second
    /// comparison written: the rule for "does this row already agree" and the
    /// rule for "did this row come to agree" must be the same rule, or a
    /// nested reference compared two ways would confirm a write that a later
    /// tick then re-sends for ever.
    fn confirm(
        &self,
        id: u64,
        was: &Value,
        asked: &Map<String, Value>,
        echoed: Value,
    ) -> Result<(), Error> {
        let now = match echoed {
            Value::Object(_) => echoed,
            _ => self.read.get(&format!("dcim/devices/{id}/"), &[])?,
        };
        let missed = unlanded(was, asked, &now);
        if missed.is_empty() {
            return Ok(());
        }
        Err(Error::Failed(format!(
            "NetBox answered the PATCH on dcim/devices/{id}/ without applying it — {}",
            missed.join("; ")
        )))
    }
}

/// The fields a PATCH asked for and NetBox is still not holding, said in full.
///
/// THREE VALUES AND NOT TWO. "It did not change" and "it changed to something
/// else" are different faults with different next steps — the first is a
/// serializer dropping a key it will not take, the second is another writer or
/// a NetBox-side rule overruling this one — and a line that named only the
/// wanted value would leave a reader unable to tell which they had.
fn unlanded(was: &Value, asked: &Map<String, Value>, now: &Value) -> Vec<String> {
    drift(now, asked)
        .keys()
        .map(|key| {
            let before = shown(was.get(key));
            let after = shown(now.get(key));
            let wanted = shown(asked.get(key));
            if before == after {
                format!("{key}: asked for {wanted} and it still holds {before}")
            } else {
                format!("{key}: was {before}, asked for {wanted}, and it now holds {after}")
            }
        })
        .collect()
}

/// One field value as a person reads it back off a device page.
///
/// A nested reference prints its id AND its display name, because the id is
/// what was sent and the name is what the operator recognises — a line saying
/// only `3` cannot be checked against the site somebody meant.
fn shown(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => "nothing".to_string(),
        Some(Value::Object(object)) => {
            let id = object
                .get("id")
                .map(ToString::to_string)
                .unwrap_or_else(|| "?".to_string());
            match object
                .get("display")
                .or_else(|| object.get("name"))
                .and_then(Value::as_str)
            {
                Some(name) => format!("{id} ({name})"),
                None => id,
            }
        }
        Some(Value::String(text)) => format!("{text:?}"),
        Some(other) => other.to_string(),
    }
}

/// The subset of `desired` that NetBox does not already agree with.
///
/// COMPARED FIELD BY FIELD AND NOT WHOLESALE, because a NetBox device row
/// carries forty fields this crate never sets and a blind PATCH of the whole
/// body would be a write on every tick. A nested reference is compared by its
/// `id`, which is what the row holds and what the body sends.
fn drift(row: &Value, desired: &Map<String, Value>) -> Map<String, Value> {
    let mut changes = Map::new();
    for (key, want) in desired {
        let have = row.get(key);
        let same = match have {
            // `site`, `role` and `device_type` come back as nested objects and
            // go out as bare ids.
            Some(Value::Object(object)) => object.get("id") == Some(want),
            Some(value) => value == want,
            None => false,
        };
        if !same {
            changes.insert(key.clone(), want.clone());
        }
    }
    changes
}

/// A NetBox slug: lowercase, `[-a-zA-Z0-9_]`, never empty.
///
/// NEVER EMPTY IS THE LOAD-BEARING HALF. A make of `-` or a model that is all
/// punctuation would slug to nothing, and NetBox refuses a blank slug with a
/// 400 that names a field the caller never set. `x` is a legal slug and a
/// visible one.
pub fn slug(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut last_dash = false;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            last_dash = false;
        } else if !last_dash && !out.is_empty() {
            out.push('-');
            last_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        return "x".to_string();
    }
    clip(&out, SLUG_MAX)
}

/// A string field, or `""`. Never `"null"` — a missing field and the text
/// "null" are different facts.
fn text(record: &Value, key: &str) -> String {
    record.get(key).and_then(Value::as_str).unwrap_or("").trim().to_string()
}

/// Cut to a column width, by CHARACTERS and not bytes: NetBox counts
/// characters, and slicing a multi-byte name at a byte index panics.
fn clip(raw: &str, max: usize) -> String {
    if raw.chars().count() <= max {
        return raw.to_string();
    }
    raw.chars().take(max).collect()
}

fn refused(device_id: &str, why: &str) -> Wrote {
    Wrote {
        device_id: device_id.to_string(),
        outcome: Outcome::Refused,
        id: None,
        why: Some(why.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record() -> Value {
        json!({
            "address": "TCPIP0::10.0.0.5::inst0::INSTR",
            "deviceClass": "DMM",
            "deviceId": "visa:HEWLETT-PACKARD.34401A.US36012345",
            "make": "HEWLETT-PACKARD",
            "model": "34401A",
            "protocol": "visa",
            "serial": "US36012345",
            "notes": "6.5 digit multimeter",
            "status": "identified"
        })
    }

    /// A slug is legal for NetBox whatever it was made from — the character
    /// class, the case, and above all never empty.
    #[test]
    fn a_slug_is_always_legal() {
        for raw in ["HEWLETT-PACKARD", "34401A", "-", "  ", "!!!", "Sony Interactive Entertainment Inc.", "0bb426e5-069e.local"] {
            let s = slug(raw);
            assert!(!s.is_empty(), "{raw:?} slugged to nothing");
            assert!(s.len() <= SLUG_MAX);
            assert!(
                s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_'),
                "{raw:?} -> {s:?} is not a NetBox slug"
            );
            assert!(!s.starts_with('-') && !s.ends_with('-'), "{raw:?} -> {s:?} has a loose dash");
        }
        assert_eq!(slug("HEWLETT-PACKARD"), "hewlett-packard");
        assert_eq!(slug("Media Player"), "media-player");
        // The make thirteen records on this bench carry.
        assert_eq!(slug("-"), "x");
    }

    /// A device id longer than the column is REFUSED, not truncated. Two ids
    /// sharing a prefix would otherwise become one device — see the header.
    #[test]
    fn an_overlong_device_id_is_refused_rather_than_truncated() {
        let writer = Writer::new("http://127.0.0.1:1", "", "", "Bench", true);
        let long = format!("dnssd:{}", "a".repeat(NAME_MAX));
        let wrote = writer.write_record(&json!({ "deviceId": long }));
        assert_eq!(wrote.outcome, Outcome::Refused);
        assert!(wrote.why.unwrap().contains("refusing rather than truncating"));
    }

    /// A record with no id cannot be a device, and says so rather than writing
    /// a nameless row that nothing can ever match again.
    #[test]
    fn a_record_without_an_id_is_refused() {
        let writer = Writer::new("http://127.0.0.1:1", "", "", "Bench", true);
        let wrote = writer.write_record(&json!({ "make": "Sony" }));
        assert_eq!(wrote.outcome, Outcome::Refused);
        assert_eq!(wrote.device_id, "");
    }

    /// The body a real VISA sighting produces: id in `name`, id in
    /// `asset_tag` because it fits, serial copied, provenance in comments.
    #[test]
    fn a_visa_record_becomes_a_device_body() {
        let writer = Writer::new("http://127.0.0.1:1", "", "", "Bench", true);
        let body = writer.device_body(&record(), "visa:HEWLETT-PACKARD.34401A.US36012345",
            Reference::Have(1), Reference::Have(2), Reference::Have(3));
        assert_eq!(body["name"], "visa:HEWLETT-PACKARD.34401A.US36012345");
        assert_eq!(body["asset_tag"], "visa:HEWLETT-PACKARD.34401A.US36012345");
        assert_eq!(body["site"], json!(1));
        assert_eq!(body["role"], json!(2));
        assert_eq!(body["device_type"], json!(3));
        assert_eq!(body["serial"], "US36012345");
        assert_eq!(body["description"], "HEWLETT-PACKARD 34401A — discovered over visa");
        let comments = body["comments"].as_str().unwrap();
        assert!(comments.contains("deviceId: visa:HEWLETT-PACKARD.34401A.US36012345"));
        assert!(comments.contains("TCPIP0::10.0.0.5::inst0::INSTR"));
        assert!(comments.contains("apkaudio-netbox"));
    }

    /// An id past the asset-tag column leaves the field OUT rather than
    /// truncating it: NetBox allows many nulls and exactly one of any value,
    /// so a null is safe and a shortened tag could collide.
    #[test]
    fn an_id_past_the_asset_tag_column_omits_the_field() {
        let writer = Writer::new("http://127.0.0.1:1", "", "", "Bench", true);
        // 52 characters: too long for asset_tag, short enough for name.
        let id = format!("dnssd:{}", "b".repeat(46));
        assert!(id.chars().count() > ASSET_TAG_MAX && id.chars().count() <= NAME_MAX);
        let body = writer.device_body(&json!({ "deviceId": id, "protocol": "dnssd" }), &id,
            Reference::Have(1), Reference::Have(2), Reference::Have(3));
        assert_eq!(body["name"], json!(id));
        assert!(!body.contains_key("asset_tag"), "a too-long id reached asset_tag");
    }

    /// The thirteen make-less records still become devices: the gap is named
    /// rather than left null, because a device type requires a manufacturer.
    #[test]
    fn a_makeless_record_is_filed_under_a_named_gap() {
        let writer = Writer::new("http://127.0.0.1:1", "", "", "Bench", true);
        let raw = json!({
            "deviceId": "dnssd:AMS2-N-42-02-E8.local",
            "make": "-",
            "model": "AMS2-N-42-02-E8.local",
            "deviceClass": "Audio Interface",
            "protocol": "dnssd"
        });
        let body = writer.device_body(&raw, "dnssd:AMS2-N-42-02-E8.local",
            Reference::Have(1), Reference::Have(2), Reference::Have(3));
        // The `-` must not reach the readable label.
        assert_eq!(body["description"], "AMS2-N-42-02-E8.local — discovered over dnssd");
        assert!(!body["description"].as_str().unwrap().starts_with('-'));
    }

    /// Drift compares a nested reference by its id, which is what the row
    /// holds and what the body sends. Getting this wrong makes every tick a
    /// write.
    #[test]
    fn a_nested_reference_is_compared_by_id() {
        let row = json!({
            "name": "visa:x",
            "site": { "id": 1, "name": "Bench" },
            "role": { "id": 2, "name": "DMM" },
            "serial": "US36012345"
        });
        let mut desired = Map::new();
        desired.insert("name".into(), json!("visa:x"));
        desired.insert("site".into(), json!(1));
        desired.insert("role".into(), json!(2));
        desired.insert("serial".into(), json!("US36012345"));
        assert!(drift(&row, &desired).is_empty(), "an unchanged device drifted");

        desired.insert("role".into(), json!(9));
        let changes = drift(&row, &desired);
        assert_eq!(changes.len(), 1);
        assert_eq!(changes["role"], json!(9));
    }

    /// A field NetBox does not hold yet is drift, not agreement. A missing
    /// `asset_tag` must be written rather than read as "already right".
    #[test]
    fn a_field_netbox_lacks_is_drift() {
        let row = json!({ "name": "visa:x" });
        let mut desired = Map::new();
        desired.insert("asset_tag".into(), json!("visa:x"));
        assert_eq!(drift(&row, &desired).len(), 1);
    }

    /// Two spellings of one manufacturer are one slug, and therefore one
    /// manufacturer.
    ///
    /// THE REGRESSION THIS PINS. This bench publishes both `AGILENT
    /// TECHNOLOGIES` and `Agilent Technologies`. Looking a manufacturer up by
    /// NAME found neither for the second spelling, the create was attempted,
    /// and NetBox refused it on the unique slug — losing one instrument out of
    /// thirty-six. `ensure_named` now looks up the way NetBox enforces.
    #[test]
    fn two_spellings_of_one_manufacturer_share_a_slug() {
        assert_eq!(slug("AGILENT TECHNOLOGIES"), slug("Agilent Technologies"));
        assert_eq!(slug("HEWLETT-PACKARD"), slug("Hewlett-Packard"));
        assert_eq!(slug("AGILENT TECHNOLOGIES"), "agilent-technologies");
    }

    /// Clipping counts characters, not bytes. A byte slice through a multi-byte
    /// name panics, and instrument names carry them.
    #[test]
    fn clipping_counts_characters_not_bytes() {
        let wide = "Ω".repeat(80);
        assert_eq!(clip(&wide, 10).chars().count(), 10);
        assert_eq!(clip("short", 10), "short");
    }

    /// A dry run reports what it would do and issues no id it cannot know.
    ///
    /// THE REGRESSION THIS PINS. The first version answered `Ok(0)` here, and
    /// that zero went out as a `manufacturer_id` filter on the very next
    /// lookup — which NetBox rejects with a 400. A rehearsal failed on all
    /// thirty-four records on this bench while a real run would have worked.
    #[test]
    fn a_dry_run_invents_no_id() {
        let writer = Writer::new("http://127.0.0.1:1", "", "", "Bench", true);
        assert!(writer.is_dry_run());
        assert_eq!(writer.create("dcim/sites/", &json!({})), Ok(Reference::Absent));
    }

    /// A device type is NOT looked up under a manufacturer that does not
    /// exist. The address is unreachable on purpose: if this ever sends a
    /// request, the test fails with a transport error rather than passing.
    #[test]
    fn an_absent_manufacturer_short_circuits_the_type_lookup() {
        let writer = Writer::new("http://127.0.0.1:1", "", "", "Bench", true);
        assert_eq!(writer.ensure_type(Reference::Absent, "34401A"), Ok(Reference::Absent));
    }

    /// A rehearsal whose prerequisites are all absent still reports the
    /// device as a create, and still invents no id.
    #[test]
    fn a_rehearsal_with_nothing_in_netbox_reports_a_create() {
        let writer = Writer::new("http://127.0.0.1:1", "", "", "Bench", true);
        let wrote = writer
            .upsert_device("visa:x", Map::new(), true)
            .expect("a pending rehearsal reaches no socket");
        assert_eq!(wrote.outcome, Outcome::Created);
        assert_eq!(wrote.id, None);
    }

    /// A PATCH NetBox accepted and did not apply is caught, and named.
    ///
    /// THE DEFECT THIS PINS. `patch` used to be `.map(|_| ())` — the outcome
    /// was `updated` on the strength of a 200, and DRF answers 200 after
    /// silently dropping a key it will not write. So a device moved to another
    /// site could be reported as moved while standing where it was, every
    /// tick, for ever.
    #[test]
    fn a_patch_that_moved_nothing_is_not_an_update() {
        let was = json!({ "name": "visa:x", "site": { "id": 1, "display": "Bench A" } });
        let mut asked = Map::new();
        asked.insert("site".into(), json!(3));

        // NetBox echoes the device it saved, and it is still in site 1.
        let missed = unlanded(&was, &asked, &was);
        assert_eq!(missed.len(), 1);
        assert!(missed[0].contains("site"), "{missed:?}");
        assert!(missed[0].contains("still holds 1 (Bench A)"), "{missed:?}");
        assert!(missed[0].contains("asked for 3"), "{missed:?}");
    }

    /// A PATCH that landed says nothing at all — the old value is gone.
    #[test]
    fn a_patch_that_landed_is_confirmed_silently() {
        let was = json!({ "name": "visa:x", "site": { "id": 1, "display": "Bench A" } });
        let now = json!({ "name": "visa:x", "site": { "id": 3, "display": "Rack Room" } });
        let mut asked = Map::new();
        asked.insert("site".into(), json!(3));
        assert!(unlanded(&was, &asked, &now).is_empty());
    }

    /// A field that moved somewhere OTHER than where it was sent reads as its
    /// own fault, not as "unchanged" — a second writer, or a NetBox-side rule.
    #[test]
    fn a_field_overruled_by_netbox_says_all_three_values() {
        let was = json!({ "site": { "id": 1, "display": "Bench A" } });
        let now = json!({ "site": { "id": 7, "display": "Storage" } });
        let mut asked = Map::new();
        asked.insert("site".into(), json!(3));
        let missed = unlanded(&was, &asked, &now);
        assert_eq!(missed.len(), 1);
        assert!(missed[0].contains("was 1 (Bench A)"), "{missed:?}");
        assert!(missed[0].contains("asked for 3"), "{missed:?}");
        assert!(missed[0].contains("now holds 7 (Storage)"), "{missed:?}");
    }

    /// A scalar field is confirmed the same way a reference is, and a field
    /// NetBox does not hold at all is `nothing` rather than an empty string.
    #[test]
    fn a_dropped_scalar_field_is_caught_too() {
        let was = json!({ "serial": "US36012345" });
        let now = json!({ "serial": "US36012345" });
        let mut asked = Map::new();
        asked.insert("serial".into(), json!("US99999999"));
        asked.insert("asset_tag".into(), json!("visa:x"));
        let missed = unlanded(&was, &asked, &now);
        assert_eq!(missed.len(), 2);
        let said = missed.join(" | ");
        assert!(said.contains("still holds \"US36012345\""), "{said}");
        assert!(said.contains("asset_tag"), "{said}");
        assert!(said.contains("nothing"), "{said}");
    }

    /// `text` never turns a missing field into the word "null".
    #[test]
    fn a_missing_field_is_empty_not_the_word_null() {
        let raw = json!({ "serial": Value::Null, "make": "  Sony  " });
        assert_eq!(text(&raw, "serial"), "");
        assert_eq!(text(&raw, "absent"), "");
        assert_eq!(text(&raw, "make"), "Sony");
    }
}
