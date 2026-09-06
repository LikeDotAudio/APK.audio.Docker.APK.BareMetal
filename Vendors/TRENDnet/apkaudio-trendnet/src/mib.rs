//! Which objects are worth asking a web-smart switch for, and what its answers
//! mean.
//!
//! WHAT THIS OWNS. Two questions and their shapes: `device()`, the system group
//! as one object, and `ports()`, the interface table as one array. Plus the
//! translation of the small integers SNMP answers with -- `ifOperStatus` 1 --
//! into the words a display can render -- `"up"`.
//!
//! EVERY OID HERE IS MIB-II. RFC 1213's system group and IF-MIB's `ifTable` are
//! the two things every SNMP-capable switch implements, from any vendor, at any
//! firmware. NOTHING VENDOR-PRIVATE IS ASKED FOR, and that is a decision rather
//! than an omission: an OID under `1.3.6.1.4.1.<enterprise>` is a promise about
//! one firmware's private tree, and a poller built on those breaks on the next
//! release with no error message worth reading. What is lost by staying in
//! MIB-II is real -- there is no VLAN membership and no port mirroring here --
//! and it is lost on purpose.
//!
//! THREE LEAVES, AND THE ONES THAT ARE ABSENT ARE ABSENT ON PURPOSE.
//!   · no `poe` — a TEG-240WS has no PoE. The powered models are the TPE-
//!     range, and a leaf that published an empty PoE table on this switch
//!     would be a display column that reads as "all ports off" rather than
//!     "this switch cannot do that".
//!   · no `neighbors` — LLDP-MIB is not part of MIB-II and a web-smart switch
//!     may or may not answer it. `apkaudio-netgear` has that leaf because an
//!     M4350's REST API is documented to serve it; guessing here would put a
//!     permanently-failing read in every poll. TRENDnet's 2023 Web Smart
//!     Series guide documents an LLDP menu — for the TEG-082WS, 204WS, 284WS
//!     and 524WS, and NOT for the TEG-240WS, which it does not cover. A
//!     feature read off the wrong generation's manual is exactly the guess
//!     this rule exists to refuse.
//! Both become leaves the day a walk against the real switch answers them. That
//! walk is `trendnet-cli walk`, which exists so the question can be settled by
//! measurement rather than by a datasheet.
//!
//! IF-MIB'S 32-BIT COUNTERS WRAP, and on a gigabit port they wrap in about
//! thirty-four seconds of line rate. `ifInOctets` is published as the switch
//! reported it and NOTHING HERE COMPUTES A RATE from two samples, because the
//! honest rate needs `ifHCInOctets` (64-bit, `ifXTable`) and a reader that
//! knows whether the switch implements it. What is published is a counter, and
//! it is named like one.

use crate::snmp::{self, Session, Binding};
use serde_json::{json, Map, Value};

/// A walk stops here whatever the agent says. A 24-port switch has 26-ish
/// interfaces; 512 is far above any switch in this plant and far below a walk
/// that has gone wrong.
const MAX_ROWS: usize = 512;

/// The system group, `1.3.6.1.2.1.1.<n>.0`, plus `ifNumber`.
///
/// Scalars, so `.0` is written out: a GET of `sysDescr` without its instance
/// arc is a GET of a node with no value, which every agent answers
/// `noSuchObject` to. That is the single most common mistake against this MIB
/// and it costs an hour every time.
const SCALARS: [(&str, &[u32]); 8] = [
    ("sysDescr", &[1, 3, 6, 1, 2, 1, 1, 1, 0]),
    ("sysObjectID", &[1, 3, 6, 1, 2, 1, 1, 2, 0]),
    ("sysUpTimeTicks", &[1, 3, 6, 1, 2, 1, 1, 3, 0]),
    ("sysContact", &[1, 3, 6, 1, 2, 1, 1, 4, 0]),
    ("sysName", &[1, 3, 6, 1, 2, 1, 1, 5, 0]),
    ("sysLocation", &[1, 3, 6, 1, 2, 1, 1, 6, 0]),
    ("sysServices", &[1, 3, 6, 1, 2, 1, 1, 7, 0]),
    ("ifNumber", &[1, 3, 6, 1, 2, 1, 2, 1, 0]),
];

/// How a column's raw value is rendered on the row.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Shape {
    /// Whatever integer flavour the agent chose, as a number.
    Number,
    /// An OCTET STRING that is meant to be read.
    Text,
    /// An OCTET STRING that is six bytes of hardware address.
    Mac,
    /// `ifAdminStatus` / `ifOperStatus`, published as the word AND the number.
    Status,
    /// `ifType`, published as the number and its IANA name where we know one.
    IfType,
}

/// One column of `ifTable` or `ifXTable`: the key it lands on, the column's OID
/// and how to render it.
pub struct Column {
    pub key: &'static str,
    pub oid: &'static [u32],
    pub shape: Shape,
    /// Whether a switch that does not answer this column is broken.
    ///
    /// `ifXTable` is OPTIONAL in a way `ifTable` is not, and a web-smart switch
    /// commonly implements one and not the other. A missing optional column is
    /// silence; a missing required one lands in the leaf's `errors` list.
    pub required: bool,
}

/// The columns walked for the `ports` leaf, in the order they appear on a row.
///
/// A CLOSED SET, and short on purpose. Every column is one full walk of the
/// table -- eleven columns on a 26-interface switch is 286 round trips -- so a
/// column earns its place by being something a display or an audit reads.
/// `ifMtu`, `ifLastChange` and the discard counters are the ones deliberately
/// left out.
pub const COLUMNS: [Column; 11] = [
    Column { key: "descr", oid: &[1, 3, 6, 1, 2, 1, 2, 2, 1, 2], shape: Shape::Text, required: true },
    Column { key: "type", oid: &[1, 3, 6, 1, 2, 1, 2, 2, 1, 3], shape: Shape::IfType, required: true },
    Column { key: "speedBps", oid: &[1, 3, 6, 1, 2, 1, 2, 2, 1, 5], shape: Shape::Number, required: true },
    Column { key: "mac", oid: &[1, 3, 6, 1, 2, 1, 2, 2, 1, 6], shape: Shape::Mac, required: true },
    Column { key: "admin", oid: &[1, 3, 6, 1, 2, 1, 2, 2, 1, 7], shape: Shape::Status, required: true },
    Column { key: "oper", oid: &[1, 3, 6, 1, 2, 1, 2, 2, 1, 8], shape: Shape::Status, required: true },
    Column { key: "inOctets", oid: &[1, 3, 6, 1, 2, 1, 2, 2, 1, 10], shape: Shape::Number, required: true },
    Column { key: "inErrors", oid: &[1, 3, 6, 1, 2, 1, 2, 2, 1, 14], shape: Shape::Number, required: true },
    Column { key: "outOctets", oid: &[1, 3, 6, 1, 2, 1, 2, 2, 1, 16], shape: Shape::Number, required: true },
    Column { key: "outErrors", oid: &[1, 3, 6, 1, 2, 1, 2, 2, 1, 20], shape: Shape::Number, required: true },
    // ifXTable. The name a human gave the port -- `ifAlias` -- is the one field
    // on this table worth a twelfth walk, because it is what the operator typed
    // into the web UI and the only thing on the row that says what the cable
    // goes to.
    Column { key: "alias", oid: &[1, 3, 6, 1, 2, 1, 31, 1, 1, 1, 18], shape: Shape::Text, required: false },
];

/// `ifAdminStatus` / `ifOperStatus`, RFC 2863.
///
/// `notPresent` is the one worth knowing: it is a switch saying the slot is
/// empty, which is a different fact from a port that is down, and a display
/// that renders both as "down" invents a fault on an SFP cage nobody has
/// populated.
pub fn status_name(code: u64) -> &'static str {
    match code {
        1 => "up",
        2 => "down",
        3 => "testing",
        4 => "unknown",
        5 => "dormant",
        6 => "notPresent",
        7 => "lowerLayerDown",
        _ => "unrecognised",
    }
}

/// `ifType`, IANAifType-MIB, for the handful a switch actually reports.
///
/// NOT THE WHOLE REGISTRY. There are three hundred of these and a switch uses
/// four; an unlisted type keeps its number and gets no name, which is the
/// honest answer rather than a wrong one.
pub fn if_type_name(code: u64) -> Option<&'static str> {
    Some(match code {
        1 => "other",
        6 => "ethernetCsmacd",
        24 => "softwareLoopback",
        53 => "propVirtual",
        117 => "gigabitEthernet",
        131 => "tunnel",
        161 => "ieee8023adLag",
        _ => return None,
    })
}

/// The system group as one object, with every scalar the switch answered.
///
/// A SCALAR THAT IS MISSING IS OMITTED, NOT NULLED. `sysLocation` unset on a
/// switch nobody has labelled is a blank string from the agent; `noSuchObject`
/// is the agent saying it has no such thing at all, and the two must not
/// collapse into the same JSON. `sysUpTimeSeconds` is derived beside the ticks
/// rather than instead of them, because TimeTicks are hundredths and every
/// reader that has ever divided them by a thousand got a number ten times too
/// small.
pub fn device(session: &Session) -> Result<Value, String> {
    let mut out = Map::new();
    let mut missing: Vec<String> = Vec::new();

    for (key, oid) in SCALARS {
        match session.get(oid) {
            Ok(binding) if binding.value.is_exception() => missing.push(key.to_string()),
            Ok(binding) => {
                if key == "sysUpTimeTicks" {
                    if let Some(ticks) = binding.value.as_u64() {
                        out.insert("sysUpTimeSeconds".into(), json!(ticks as f64 / 100.0));
                    }
                }
                out.insert(key.to_string(), binding.value.to_json());
            }
            Err(why) => return Err(format!("{key}: {why}")),
        }
    }

    if !missing.is_empty() {
        out.insert("notImplemented".into(), json!(missing));
    }
    Ok(Value::Object(out))
}

/// The interface table as one array, one object per interface.
///
/// A COLUMN THAT FAILS DOES NOT ABORT THE TABLE. A switch that answers ten
/// columns and refuses the eleventh is a switch with a partial `ifXTable`, not
/// a dead one, and dropping ten good columns because of the eleventh is how a
/// port display goes blank for a reason nobody can see. The failures are
/// carried out in `errors` beside the rows.
pub fn ports(session: &Session) -> Result<Value, String> {
    let mut gathered: Vec<(&Column, Vec<Binding>)> = Vec::new();
    let mut errors: Vec<String> = Vec::new();

    for column in &COLUMNS {
        match session.walk(column.oid, MAX_ROWS) {
            Ok(rows) => gathered.push((column, rows)),
            Err(why) if column.required => {
                errors.push(format!("{}: {why}", column.key));
            }
            // An optional column that did not answer is silence, not an error.
            Err(_) => {}
        }
    }

    // Every required column failing is not a partial table, it is a switch that
    // is not answering SNMP -- reported as a failure so `state` says
    // unreachable rather than publishing an empty port list as a fact.
    if gathered.is_empty() {
        return Err(if errors.is_empty() {
            "The interface table is empty on every column".to_string()
        } else {
            errors.join("; ")
        });
    }

    let rows = merge(&gathered);
    let up = rows
        .iter()
        .filter(|row| row.get("oper").and_then(|v| v.as_str()) == Some("up"))
        .count();

    let mut out = Map::new();
    out.insert("count".into(), json!(rows.len()));
    out.insert("up".into(), json!(up));
    out.insert("ports".into(), Value::Array(rows.into_iter().map(Value::Object).collect()));
    if !errors.is_empty() {
        out.insert("errors".into(), json!(errors));
    }
    Ok(Value::Object(out))
}

/// Columns to rows.
///
/// PURE, AND THAT IS WHY IT IS A FUNCTION. The merge is the part with an
/// opinion in it -- which arc is the index, what a status word is, what happens
/// to a column that answered for port 3 and not port 4 -- and it is the part
/// that must be testable without a switch on the LAN.
///
/// THE INDEX IS THE ARCS AFTER THE COLUMN, and for `ifTable` that is exactly
/// one: `ifIndex`. A binding whose suffix is longer belongs to a table indexed
/// some other way and is DROPPED rather than folded onto a row it does not
/// describe -- silently, because the only way to see one here would be an agent
/// answering a walk of `ifTable` with something that is not `ifTable`.
pub fn merge(columns: &[(&Column, Vec<Binding>)]) -> Vec<Map<String, Value>> {
    use std::collections::BTreeMap;
    let mut rows: BTreeMap<u32, Map<String, Value>> = BTreeMap::new();

    for (column, bindings) in columns {
        for binding in bindings {
            let suffix = &binding.oid[column.oid.len().min(binding.oid.len())..];
            let [index] = suffix else { continue };
            if binding.value.is_exception() {
                continue;
            }

            let row = rows.entry(*index).or_insert_with(|| {
                let mut row = Map::new();
                row.insert("ifIndex".into(), json!(index));
                row
            });

            match column.shape {
                Shape::Number => {
                    row.insert(column.key.into(), match binding.value.as_u64() {
                        Some(number) => json!(number),
                        None => binding.value.to_json(),
                    });
                }
                Shape::Text => {
                    row.insert(column.key.into(), binding.value.to_json());
                }
                Shape::Mac => {
                    // An empty ifPhysAddress is what a switch answers for a
                    // logical interface. Omitted rather than published as "",
                    // so a row with a MAC key has a MAC in it.
                    if let crate::snmp::Value::Bytes(bytes) = &binding.value {
                        if !bytes.is_empty() {
                            row.insert(column.key.into(), json!(snmp::hex_colons(bytes)));
                        }
                    }
                }
                Shape::Status => {
                    if let Some(code) = binding.value.as_u64() {
                        row.insert(column.key.into(), json!(status_name(code)));
                        row.insert(format!("{}Code", column.key), json!(code));
                    }
                }
                Shape::IfType => {
                    if let Some(code) = binding.value.as_u64() {
                        row.insert(column.key.into(), json!(code));
                        if let Some(name) = if_type_name(code) {
                            row.insert("typeName".into(), json!(name));
                        }
                    }
                }
            }
        }
    }

    rows.into_values().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::snmp::Value as Raw;

    fn binding(column: &Column, index: u32, value: Raw) -> Binding {
        let mut oid = column.oid.to_vec();
        oid.push(index);
        Binding { oid, value }
    }

    fn column(key: &str) -> &'static Column {
        COLUMNS.iter().find(|c| c.key == key).expect("no such column")
    }

    /// The shape a display is written against: one row per interface, in
    /// ifIndex order, with the words rather than the codes on the status keys.
    #[test]
    fn columns_become_one_row_per_interface() {
        let oper = column("oper");
        let descr = column("descr");
        let speed = column("speedBps");
        let gathered = vec![
            (
                descr,
                vec![
                    binding(descr, 2, Raw::Bytes(b"Port 2".to_vec())),
                    binding(descr, 1, Raw::Bytes(b"Port 1".to_vec())),
                ],
            ),
            (
                oper,
                vec![binding(oper, 1, Raw::Int(1)), binding(oper, 2, Raw::Int(2))],
            ),
            (
                speed,
                vec![binding(speed, 1, Raw::Gauge32(1_000_000_000))],
            ),
        ];

        let rows = merge(&gathered);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["ifIndex"], json!(1));
        assert_eq!(rows[0]["descr"], json!("Port 1"));
        assert_eq!(rows[0]["oper"], json!("up"));
        assert_eq!(rows[0]["operCode"], json!(1));
        assert_eq!(rows[0]["speedBps"], json!(1_000_000_000u64));
        assert_eq!(rows[1]["ifIndex"], json!(2));
        assert_eq!(rows[1]["oper"], json!("down"));
        // Port 2 answered no speed. The key is absent, not zero -- a zero here
        // would render as a port negotiated down to nothing.
        assert!(!rows[1].contains_key("speedBps"));
    }

    /// A Counter32 above 2^31 must survive as a positive number. This is the
    /// case that reads as a negative octet count when the decoder treats an
    /// unsigned SMI type as a signed INTEGER.
    #[test]
    fn a_high_counter_stays_positive() {
        let octets = column("inOctets");
        let rows = merge(&[(octets, vec![binding(octets, 1, Raw::Counter32(4_000_000_000))])]);
        assert_eq!(rows[0]["inOctets"], json!(4_000_000_000u64));
    }

    /// A MAC is hex, and a logical interface with no MAC gets no key at all.
    #[test]
    fn a_mac_is_hex_and_an_absent_one_is_absent() {
        let mac = column("mac");
        let rows = merge(&[(
            mac,
            vec![
                binding(mac, 1, Raw::Bytes(vec![0x00, 0x14, 0xD1, 0x2A, 0x3B, 0x4C])),
                binding(mac, 2, Raw::Bytes(vec![])),
            ],
        )]);
        assert_eq!(rows[0]["mac"], json!("00:14:D1:2A:3B:4C"));
        assert!(!rows[1].contains_key("mac"));
    }

    /// A v2c exception is not a value, and folding one onto a row would put
    /// the string "endOfMibView" in a speed column.
    #[test]
    fn an_exception_never_lands_on_a_row() {
        let speed = column("speedBps");
        let rows = merge(&[(
            speed,
            vec![
                binding(speed, 1, Raw::EndOfMibView),
                binding(speed, 2, Raw::Gauge32(100_000_000)),
            ],
        )]);
        // ifIndex 1 was created by nothing else, so only ifIndex 2 has a row.
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["ifIndex"], json!(2));
    }

    /// A binding from a differently-indexed table is dropped rather than folded
    /// onto a row it does not describe.
    #[test]
    fn a_multi_arc_index_is_dropped() {
        let descr = column("descr");
        let mut oid = descr.oid.to_vec();
        oid.extend_from_slice(&[1, 7]);
        let rows = merge(&[(
            descr,
            vec![Binding { oid, value: Raw::Bytes(b"not a port".to_vec()) }],
        )]);
        assert!(rows.is_empty());
    }

    /// `notPresent` is an empty SFP cage and must not read as a fault.
    #[test]
    fn the_status_vocabulary_is_the_rfc_one() {
        assert_eq!(status_name(1), "up");
        assert_eq!(status_name(2), "down");
        assert_eq!(status_name(6), "notPresent");
        assert_eq!(status_name(99), "unrecognised");
        assert_eq!(if_type_name(6), Some("ethernetCsmacd"));
        assert_eq!(if_type_name(9999), None);
    }

    /// Every scalar is an instance -- `.0` -- and every column is not. A column
    /// OID that carried an instance arc would walk one leaf and report a
    /// one-port switch.
    #[test]
    fn the_oid_set_is_shaped_the_way_the_mib_is() {
        for (key, oid) in SCALARS {
            assert_eq!(*oid.last().unwrap(), 0, "{key} is not an instance");
        }
        for column in &COLUMNS {
            assert!(
                column.oid.starts_with(&[1, 3, 6, 1, 2, 1]),
                "{} is not under mib-2",
                column.key
            );
        }
        // No two columns share a key, or one silently overwrites the other.
        let mut keys: Vec<&str> = COLUMNS.iter().map(|c| c.key).collect();
        keys.sort_unstable();
        let count = keys.len();
        keys.dedup();
        assert_eq!(keys.len(), count, "two columns share a key");
    }
}
