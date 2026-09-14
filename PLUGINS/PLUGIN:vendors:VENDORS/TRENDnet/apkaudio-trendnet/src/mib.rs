// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Which objects are worth asking a web-smart switch for, and what its answers
//! mean.
//!
//! WHAT THIS OWNS. Two questions and their shapes: `device()`, the system group
//! as one object, and `ports()`, the interface table as one array. Plus the
//! translation of the small integers SNMP answers with -- `ifOperStatus` 1 --
//! into the words a display can render -- `"up"`.
//!
//! `ports` IS A CONTRACT WITH THE OTHER SWITCH AGENTS, NOT A LOCAL SHAPE.
//! `230_📐📡🤝 Standards and Protocols/SWITCH_PORTS_ROW.md` is the ruling: a leaf
//! named `ports` under `APK.audio/System/Protocols/{proto}/Device/{host}/`
//! promises the decoded row `COLUMNS` below defines, where every key is a name
//! this repository chose and this header defends. This crate is the one that
//! conforms. `apkaudio-netgear` republishes an M4350's own JSON untouched and
//! therefore publishes `ports-vendor` instead -- PLAN-759.01 found the two
//! sharing the name and having nothing else in common. Widening or respelling a
//! key here changes that document too; the two are one contract in two places.
//!
//! EVERY OID HERE IS A STANDARD MIB, AND NOTHING VENDOR-PRIVATE IS ASKED FOR.
//! That is a decision rather than an omission: an OID under
//! `1.3.6.1.4.1.<enterprise>` is a promise about one firmware's private tree,
//! and a poller built on those breaks on the next release with no error message
//! worth reading. Port mirroring, QoS and ACLs are vendor-private on a switch
//! this size and are therefore ABSENT HERE ON PURPOSE, not pending.
//!
//! MIB-II IS THE FLOOR, NOT THE CEILING. RFC 1213's system group and IF-MIB's
//! `ifTable` are the two things every SNMP-capable switch implements, from any
//! vendor at any firmware, so `device` and `ports` are never allowed to be
//! absent. `vlans` is the one leaf reaching past that floor -- Q-BRIDGE-MIB's
//! `dot1qVlanStaticTable`, RFC 4363, standard and vendor-neutral but OPTIONAL
//! in a way MIB-II is not. A web-smart agent may simply not implement it, so
//! `vlans` RETURNS `Ok(None)` RATHER THAN AN EMPTY TABLE and the leaf is not
//! published at all. An empty VLAN list is a switch with 802.1Q configured and
//! nothing in it; no leaf is a switch that was never asked to have one, and a
//! display must be able to tell those apart.
//!
//! FOUR LEAVES, AND THE ONES THAT ARE ABSENT ARE ABSENT ON PURPOSE.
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
//! DUPLEX IS THE ONE COLUMN THAT IS NEITHER `ifTable` NOR `ifXTable`, AND IT IS
//! A WIDENING OF `COLUMNS` RATHER THAN A SECOND GATHERING PASS.
//! `dot3StatsDuplexStatus` -- EtherLike-MIB, RFC 3635,
//! `1.3.6.1.2.1.10.7.2.1.19` -- is standard and vendor-neutral, so it passes
//! the rule above, and RFC 3635 types `dot3StatsIndex` as an `InterfaceIndex`
//! naming THE SAME INTERFACE AS `ifIndex`. It therefore needs no join key,
//! unlike everything in `vlans`, and folds onto a `ports` row through the
//! `merge` that is already there; a second pass would be a second copy of
//! `merge` bought for nothing. This does not reopen the `neighbors` decision
//! above: LLDP-MIB would be a whole leaf with its own gather, publish and
//! absence story, whereas an agent with no EtherLike-MIB simply leaves an
//! OPTIONAL column silent -- which `alias` already proves this table can carry.
//! A half-duplex gigabit port is invisible on a front panel and silent in the
//! counters until collisions start, which is what the extra walk buys.
//!
//! AND NO SWITCH HAS ANSWERED THAT COLUMN YET -- said here rather than left to
//! be inferred, because the two paragraphs above this one record what this
//! switch CANNOT do as measurements, and a reader is entitled to know which of
//! these statements is which. The three tests behind `duplex` build `Binding`s
//! by hand and assert that `3` becomes `fullDuplex`: that is this program
//! agreeing with RFC 3635 by construction, and it is no evidence at all about
//! a TEG-240WS. Two things stay unmeasured until `trendnet-cli walk` is pointed
//! at one: whether a web-smart agent implements EtherLike-MIB at all -- it is
//! allowed not to, which is why the column is `required: false`, and the silent
//! -optional path makes an absent table look exactly like a table nobody asked
//! for -- and whether `dot3StatsIndex` really is `ifIndex` on this firmware.
//! The second is the same class of assumption as `dot1dBasePort == ifIndex`,
//! which PLAN-644.01 exists to check precisely because nobody has looked.
//! PLAN-758.01, blocked on the rig.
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

/// A walk of the VLAN tables stops here instead. 802.1Q allows VLAN IDs 1..4094
/// and this is that ceiling rather than a guess: unlike `ifTable`, a switch
/// really can carry thousands of rows here, so borrowing `MAX_ROWS` would
/// silently truncate a large VLAN table into a short and wrong one.
const MAX_VLANS: usize = 4094;

/// Q-BRIDGE-MIB's static VLAN table, `1.3.6.1.2.1.17.7.1.4.3.1.<n>`, indexed by
/// `dot1qVlanIndex`. Column 3 -- `dot1qVlanForbiddenEgressPorts` -- is left out:
/// it is a configuration constraint rather than a membership, and column 5 is
/// `RowStatus`, which is the WRITE path this crate refuses to have.
const VLAN_NAME: &[u32] = &[1, 3, 6, 1, 2, 1, 17, 7, 1, 4, 3, 1, 1];
const VLAN_EGRESS: &[u32] = &[1, 3, 6, 1, 2, 1, 17, 7, 1, 4, 3, 1, 2];
const VLAN_UNTAGGED: &[u32] = &[1, 3, 6, 1, 2, 1, 17, 7, 1, 4, 3, 1, 4];

/// `dot1qPvid`, `1.3.6.1.2.1.17.7.1.4.5.1.1` -- the VLAN an untagged frame
/// arriving on a port is put into. Indexed by `dot1qPort`.
const PORT_PVID: &[u32] = &[1, 3, 6, 1, 2, 1, 17, 7, 1, 4, 5, 1, 1];

/// `dot1dBasePortIfIndex`, `1.3.6.1.2.1.17.1.4.1.2`, and it is NOT decoration.
///
/// A BRIDGE PORT NUMBER IS NOT AN ifIndex. Every port number in this leaf --
/// the `PortList` bits and the `dot1qPvid` index alike -- is a `dot1dBasePort`,
/// and BRIDGE-MIB's whole reason for having this column is that the two
/// numbering spaces are allowed to differ. They are usually equal on a switch
/// this size, which is exactly what makes the mistake survive testing: a
/// consumer that joins `bridgePort` to `ifIndex` directly is right on this
/// bench and wrong on the first switch where an SFP cage shifts the numbering.
/// The mapping is walked and published so nobody has to guess.
const PORT_IFINDEX: &[u32] = &[1, 3, 6, 1, 2, 1, 17, 1, 4, 1, 2];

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
    /// `dot3StatsDuplexStatus`, published as the word AND the number.
    ///
    /// ITS OWN VARIANT RATHER THAN `Status`, BECAUSE THE TWO VOCABULARIES
    /// COLLIDE AT 1. `ifOperStatus(1)` is `up`; duplex `1` is `unknown`. A
    /// column rendered through the wrong one of those is a port that reports
    /// its duplex as "up", which is not even wrong.
    Duplex,
}

/// One column walked per interface: the key it lands on, the column's OID and
/// how to render it. Mostly `ifTable`, plus one `ifXTable` and one
/// EtherLike-MIB column -- see the header for why that widening is allowed.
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
/// table -- twelve columns on a 26-interface switch is 312 round trips -- so a
/// column earns its place by being something a display or an audit reads.
/// `ifMtu`, `ifLastChange` and the discard counters are the ones deliberately
/// left out.
pub const COLUMNS: [Column; 12] = [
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
    // on that table worth a walk of a second table, because it is what the
    // operator typed into the web UI and the only thing on the row that says
    // what the cable goes to.
    Column { key: "alias", oid: &[1, 3, 6, 1, 2, 1, 31, 1, 1, 1, 18], shape: Shape::Text, required: false },
    // EtherLike-MIB, RFC 3635 -- a THIRD table, and the header says why it is
    // allowed to be here. `dot3StatsIndex` is an `InterfaceIndex` naming the
    // same interface as `ifIndex`, so this merges on the same single arc every
    // other column does. Optional twice over: a web-smart agent need not
    // implement EtherLike-MIB at all, and the table only carries rows for
    // ethernet-like interfaces, so a loopback or a VLAN interface gets NO
    // `duplex` key rather than a wrong one.
    Column { key: "duplex", oid: &[1, 3, 6, 1, 2, 1, 10, 7, 2, 1, 19], shape: Shape::Duplex, required: false },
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

/// `dot3StatsDuplexStatus`, RFC 3635.
///
/// `unknown` IS A REAL ANSWER AND IT IS NOT HALF DUPLEX. RFC 3635 has the agent
/// report `unknown(1)` whenever the current duplex mode cannot be determined --
/// a port that is down, or one that has not finished auto-negotiating -- and a
/// reader that renders that as `halfDuplex` invents the exact fault this column
/// was added to find. Three words, and the code is published beside them so a
/// reader that wants the number never has to parse the word back.
pub fn duplex_name(code: u64) -> &'static str {
    match code {
        1 => "unknown",
        2 => "halfDuplex",
        3 => "fullDuplex",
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
                Shape::Duplex => {
                    if let Some(code) = binding.value.as_u64() {
                        row.insert(column.key.into(), json!(duplex_name(code)));
                        row.insert(format!("{}Code", column.key), json!(code));
                    }
                }
            }
        }
    }

    rows.into_values().collect()
}

/// The 802.1Q static VLAN table, or nothing at all.
///
/// `Ok(None)` IS A SWITCH WITHOUT THE TABLE AND IS NOT A FAULT. Q-BRIDGE-MIB is
/// optional in a way MIB-II is not, and `Session::walk` is what keeps the two
/// answers apart without a second round trip: a `noSuchObject` ENDS a walk and
/// comes back as `Ok(vec![])`, while a switch that stopped answering comes back
/// as `Err`. So an empty name column with no error behind it is an agent that
/// does not implement the MIB, and the caller publishes no `vlans` leaf rather
/// than a leaf saying this switch has zero VLANs.
///
/// EVERY PORT NUMBER IN HERE IS A BRIDGE PORT. See `PORT_IFINDEX`.
pub fn vlans(session: &Session) -> Result<Option<Value>, String> {
    /// A column that is not the presence test: a failure is carried out beside
    /// the rows rather than dropping the table, the same way `ports()` treats a
    /// column that would not answer.
    fn walk_or_note(
        session: &Session,
        root: &'static [u32],
        what: &'static str,
        errors: &mut Vec<String>,
    ) -> Vec<Binding> {
        match session.walk(root, MAX_VLANS) {
            Ok(rows) => rows,
            Err(why) => {
                errors.push(format!("{what}: {why}"));
                Vec::new()
            }
        }
    }

    let mut errors: Vec<String> = Vec::new();

    // The name column is the presence test, and it is the only walk here whose
    // failure is the whole leaf's failure.
    let names = session.walk(VLAN_NAME, MAX_VLANS)?;
    let egress = walk_or_note(session, VLAN_EGRESS, "dot1qVlanStaticEgressPorts", &mut errors);

    if names.is_empty() && egress.is_empty() {
        // An error alongside an empty table is a read that failed, not a table
        // that is absent, and the two must not both come back as "this switch
        // has no VLANs" -- one of them is a silence worth reporting.
        return if errors.is_empty() {
            Ok(None)
        } else {
            Err(errors.join("; "))
        };
    }

    let untagged = walk_or_note(session, VLAN_UNTAGGED, "dot1qVlanStaticUntaggedPorts", &mut errors);
    let pvid = walk_or_note(session, PORT_PVID, "dot1qPvid", &mut errors);
    let if_index = walk_or_note(session, PORT_IFINDEX, "dot1dBasePortIfIndex", &mut errors);

    let rows = vlan_rows(&names, &egress, &untagged);
    let ports = bridge_port_rows(&pvid, &if_index);

    let mut out = Map::new();
    out.insert("count".into(), json!(rows.len()));
    out.insert("vlans".into(), Value::Array(rows.into_iter().map(Value::Object).collect()));
    if !ports.is_empty() {
        out.insert(
            "bridgePorts".into(),
            Value::Array(ports.into_iter().map(Value::Object).collect()),
        );
    }
    if !errors.is_empty() {
        out.insert("errors".into(), json!(errors));
    }
    Ok(Some(Value::Object(out)))
}

/// A `PortList` OCTET STRING to the port numbers whose bits are set.
///
/// MOST SIGNIFICANT BIT FIRST, WHICH IS THE OPPOSITE OF THE OBVIOUS READING.
/// RFC 2674 numbers the first octet's ports 1..8 and puts the LOWEST numbered
/// port in the HIGHEST bit, so `0x80` is port 1 and `0x01` is port 8. A decoder
/// that shifts from the LSB is off by a mirror -- it reports port 8 for port 1
/// on a one-port VLAN and is only visibly wrong when the membership is not
/// symmetric, which on a small bench can take months to notice.
///
/// The list is one-based and its length is the switch's, not ours: a trailing
/// zero octet contributes no ports and an empty string is a VLAN with no
/// members, which is a legal thing to have configured.
pub fn port_list(bytes: &[u8]) -> Vec<u32> {
    let mut ports = Vec::new();
    for (octet, byte) in bytes.iter().enumerate() {
        for bit in 0..8u32 {
            if byte & (0x80u8 >> bit) != 0 {
                ports.push(octet as u32 * 8 + bit + 1);
            }
        }
    }
    ports
}

/// The single index arc under `root`, for a binding that carries a value.
///
/// A binding whose suffix is longer than one arc belongs to a table indexed
/// some other way -- `dot1qVlanCurrentTable` is indexed by a TimeFilter AND a
/// VLAN id, and an agent that answers a walk of the static table with a current
/// row would otherwise fold a TimeFilter onto a VLAN number.
fn single_index(binding: &Binding, root: &[u32]) -> Option<u32> {
    if binding.value.is_exception() {
        return None;
    }
    let suffix = &binding.oid[root.len().min(binding.oid.len())..];
    match suffix {
        [index] => Some(*index),
        _ => None,
    }
}

/// Three columns to one row per VLAN, in VLAN id order.
///
/// PURE, FOR THE SAME REASON `merge` IS. The part with an opinion in it -- what
/// the index means, what a `PortList` decodes to, what happens to a VLAN that
/// answered a name and no membership -- is the part that must be testable with
/// no switch on the LAN.
///
/// A VLAN THAT ANSWERED A MEMBERSHIP AND NO NAME STILL GETS A ROW. An unnamed
/// VLAN is a configured VLAN; dropping it because the name column was empty
/// would under-report the tagging on a trunk.
pub fn vlan_rows(
    names: &[Binding],
    egress: &[Binding],
    untagged: &[Binding],
) -> Vec<Map<String, Value>> {
    use std::collections::BTreeMap;
    let mut rows: BTreeMap<u32, Map<String, Value>> = BTreeMap::new();

    fn blank(id: u32) -> Map<String, Value> {
        let mut row = Map::new();
        row.insert("vlanId".into(), json!(id));
        row
    }

    for binding in names {
        let Some(id) = single_index(binding, VLAN_NAME) else { continue };
        rows.entry(id)
            .or_insert_with(|| blank(id))
            .insert("name".into(), binding.value.to_json());
    }

    for (bindings, root, key) in [
        (egress, VLAN_EGRESS, "egress"),
        (untagged, VLAN_UNTAGGED, "untagged"),
    ] {
        for binding in bindings {
            let Some(id) = single_index(binding, root) else { continue };
            // A PortList is bytes. Anything else on this column is an agent
            // answering with a type the MIB does not define, and a guess at it
            // would become a membership list nobody can trace.
            let crate::snmp::Value::Bytes(bytes) = &binding.value else { continue };
            rows.entry(id)
                .or_insert_with(|| blank(id))
                .insert(key.into(), json!(port_list(bytes)));
        }
    }

    rows.into_values().collect()
}

/// The per-port half: PVID and the bridge-port-to-ifIndex mapping, one row per
/// bridge port.
///
/// THIS IS THE JOIN KEY FOR THE `ports` LEAF AND IT IS PUBLISHED FOR THAT
/// REASON. `ports` is indexed by `ifIndex` and everything in `vlans` is indexed
/// by `dot1dBasePort`; without this array a consumer has to assume they are the
/// same number, and BRIDGE-MIB exists because they are allowed not to be.
pub fn bridge_port_rows(pvid: &[Binding], if_index: &[Binding]) -> Vec<Map<String, Value>> {
    use std::collections::BTreeMap;
    let mut rows: BTreeMap<u32, Map<String, Value>> = BTreeMap::new();

    for (bindings, root, key) in [(pvid, PORT_PVID, "pvid"), (if_index, PORT_IFINDEX, "ifIndex")] {
        for binding in bindings {
            let Some(port) = single_index(binding, root) else { continue };
            let Some(number) = binding.value.as_u64() else { continue };
            rows.entry(port)
                .or_insert_with(|| {
                    let mut row = Map::new();
                    row.insert("bridgePort".into(), json!(port));
                    row
                })
                .insert(key.into(), json!(number));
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

    /// The duplex vocabulary is RFC 3635's and it is NOT `ifOperStatus`'s.
    /// Both tables answer a bare `1` and the two ones mean unrelated things.
    #[test]
    fn the_duplex_vocabulary_is_its_own() {
        assert_eq!(duplex_name(1), "unknown");
        assert_eq!(duplex_name(2), "halfDuplex");
        assert_eq!(duplex_name(3), "fullDuplex");
        assert_eq!(duplex_name(99), "unrecognised");
        // The collision `Shape::Duplex` exists to keep apart.
        assert_ne!(duplex_name(1), status_name(1));
    }

    /// `dot3StatsDuplexStatus` comes off a third table and still lands on the
    /// interface's own row, because RFC 3635 makes `dot3StatsIndex` the same
    /// number as `ifIndex`. That is the whole reason this is a column rather
    /// than a second gathering pass.
    #[test]
    fn duplex_folds_onto_the_interface_row_by_ifindex() {
        let duplex = column("duplex");
        let oper = column("oper");
        let rows = merge(&[
            (oper, vec![binding(oper, 1, Raw::Int(1)), binding(oper, 2, Raw::Int(2))]),
            (duplex, vec![binding(duplex, 1, Raw::Int(3)), binding(duplex, 2, Raw::Int(1))]),
        ]);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["ifIndex"], json!(1));
        assert_eq!(rows[0]["duplex"], json!("fullDuplex"));
        assert_eq!(rows[0]["duplexCode"], json!(3));
        // A port that is down reports `unknown`, and it must not render as
        // half duplex -- the one wrong answer that would raise a fault on a
        // healthy switch every time a cable is unplugged.
        assert_eq!(rows[1]["duplex"], json!("unknown"));
        assert_eq!(rows[1]["duplexCode"], json!(1));
        assert_eq!(rows[1]["oper"], json!("down"));

        // A loopback has no `dot3StatsTable` row at all. The key is absent
        // rather than "unknown", because "unknown" is the switch answering.
        let rows = merge(&[(oper, vec![binding(oper, 24, Raw::Int(1))])]);
        assert!(!rows[0].contains_key("duplex"));
    }

    /// EtherLike-MIB is standard but not MIB-II, so the column is optional and
    /// rooted where RFC 3635 puts it -- not under `interfaces`.
    #[test]
    fn the_duplex_column_is_optional_and_rooted_in_etherlike() {
        let duplex = column("duplex");
        assert!(!duplex.required, "EtherLike-MIB is not MIB-II");
        assert_eq!(duplex.oid, &[1, 3, 6, 1, 2, 1, 10, 7, 2, 1, 19]);
        assert!(duplex.shape == Shape::Duplex, "duplex must not borrow the ifOperStatus words");
        // And it is genuinely off the interfaces subtree, which is the claim
        // the header's widening paragraph is about.
        assert!(!duplex.oid.starts_with(&[1, 3, 6, 1, 2, 1, 2]));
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

        // The VLAN columns are standard-MIB and table columns too. Q-BRIDGE
        // and BRIDGE both live under mib-2.17, so this catches an enterprise
        // OID sneaking in as much as it catches a stray instance arc.
        for (what, oid) in [
            ("dot1qVlanStaticName", VLAN_NAME),
            ("dot1qVlanStaticEgressPorts", VLAN_EGRESS),
            ("dot1qVlanStaticUntaggedPorts", VLAN_UNTAGGED),
            ("dot1qPvid", PORT_PVID),
            ("dot1dBasePortIfIndex", PORT_IFINDEX),
        ] {
            assert!(oid.starts_with(&[1, 3, 6, 1, 2, 1, 17]), "{what} is not under the bridge MIBs");
            assert_ne!(*oid.last().unwrap(), 0, "{what} carries an instance arc");
        }
    }

    fn at(root: &[u32], index: u32, value: Raw) -> Binding {
        let mut oid = root.to_vec();
        oid.push(index);
        Binding { oid, value }
    }

    /// The mirror this decoder is most likely to be written with. RFC 2674 puts
    /// the LOWEST numbered port in the HIGHEST bit, so `0x80` is port 1 -- an
    /// LSB-first reading would call it port 8 and be invisible on a symmetric
    /// membership.
    #[test]
    fn a_port_list_is_most_significant_bit_first() {
        assert_eq!(port_list(&[0x80]), vec![1]);
        assert_eq!(port_list(&[0x01]), vec![8]);
        assert_eq!(port_list(&[0x00, 0x80]), vec![9]);
        assert_eq!(port_list(&[0xFF, 0x01]), vec![1, 2, 3, 4, 5, 6, 7, 8, 16]);
        // A VLAN with no members is a legal configuration, not a decode fault.
        assert!(port_list(&[]).is_empty());
        assert!(port_list(&[0x00, 0x00, 0x00]).is_empty());
    }

    /// The shape a display is written against: one row per VLAN, in id order,
    /// with the port lists already decoded to numbers.
    #[test]
    fn columns_become_one_row_per_vlan() {
        let names = vec![
            at(VLAN_NAME, 20, Raw::Bytes(b"AUDIO".to_vec())),
            at(VLAN_NAME, 1, Raw::Bytes(b"default".to_vec())),
        ];
        let egress = vec![
            at(VLAN_EGRESS, 1, Raw::Bytes(vec![0xFF, 0x00])),
            at(VLAN_EGRESS, 20, Raw::Bytes(vec![0x00, 0xC0])),
        ];
        let untagged = vec![at(VLAN_UNTAGGED, 1, Raw::Bytes(vec![0xF0, 0x00]))];

        let rows = vlan_rows(&names, &egress, &untagged);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["vlanId"], json!(1));
        assert_eq!(rows[0]["name"], json!("default"));
        assert_eq!(rows[0]["egress"], json!([1, 2, 3, 4, 5, 6, 7, 8]));
        assert_eq!(rows[0]["untagged"], json!([1, 2, 3, 4]));
        assert_eq!(rows[1]["vlanId"], json!(20));
        assert_eq!(rows[1]["name"], json!("AUDIO"));
        assert_eq!(rows[1]["egress"], json!([9, 10]));
        // VLAN 20 tags every member, so it has no untagged key at all rather
        // than an empty list that reads as "configured with none".
        assert!(!rows[1].contains_key("untagged"));
    }

    /// An unnamed VLAN is a configured VLAN. Dropping it because the name
    /// column was empty would under-report the tagging on a trunk.
    #[test]
    fn a_vlan_with_a_membership_and_no_name_still_gets_a_row() {
        let rows = vlan_rows(&[], &[at(VLAN_EGRESS, 300, Raw::Bytes(vec![0x40]))], &[]);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["vlanId"], json!(300));
        assert_eq!(rows[0]["egress"], json!([2]));
        assert!(!rows[0].contains_key("name"));
    }

    /// `dot1qVlanCurrentTable` is indexed by a TimeFilter AND a VLAN id. A row
    /// from it must not fold its TimeFilter onto a VLAN number.
    #[test]
    fn a_two_arc_index_never_becomes_a_vlan() {
        let mut oid = VLAN_NAME.to_vec();
        oid.extend_from_slice(&[0, 20]);
        let rows = vlan_rows(&[Binding { oid, value: Raw::Bytes(b"AUDIO".to_vec()) }], &[], &[]);
        assert!(rows.is_empty());

        // And a v2c exception is not a name.
        let rows = vlan_rows(&[at(VLAN_NAME, 1, Raw::NoSuchObject)], &[], &[]);
        assert!(rows.is_empty());
    }

    /// The join key. A bridge port number is not an ifIndex, and this array is
    /// the only thing in the payload that says which is which.
    #[test]
    fn the_bridge_port_rows_carry_the_ifindex_mapping() {
        let pvid = vec![at(PORT_PVID, 1, Raw::Int(1)), at(PORT_PVID, 2, Raw::Int(20))];
        let if_index = vec![at(PORT_IFINDEX, 1, Raw::Int(49)), at(PORT_IFINDEX, 2, Raw::Int(50))];
        let rows = bridge_port_rows(&pvid, &if_index);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["bridgePort"], json!(1));
        assert_eq!(rows[0]["pvid"], json!(1));
        assert_eq!(rows[0]["ifIndex"], json!(49));
        assert_eq!(rows[1]["pvid"], json!(20));
        assert_eq!(rows[1]["ifIndex"], json!(50));

        // A switch that answers the mapping and no PVID still yields the
        // mapping: half the join is better than none of it.
        let rows = bridge_port_rows(&[], &[at(PORT_IFINDEX, 3, Raw::Int(3))]);
        assert_eq!(rows.len(), 1);
        assert!(!rows[0].contains_key("pvid"));
    }
}
