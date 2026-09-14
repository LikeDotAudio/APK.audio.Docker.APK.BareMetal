// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! `stub_snmp_switch` — an SNMPv2c agent on a UDP port that answers MIB-II and
//! nothing else. It is a FIXTURE, and it is not a TEG-240WS.
//!
//! WHAT THIS OWNS. One `UdpSocket`, one sorted table of `(oid, value)` pairs,
//! and the two PDUs `snmp::Session` sends: GetRequest and GetNextRequest. It is
//! the counterpart of `apkaudio-netgear`'s `examples/stub_switch.rs`, and it
//! exists for the same reason: `check.sh trendnet` has to be able to prove
//! `trendnet-agent` end to end on a bench with no switch on it.
//!
//! WHAT IT IS NOT EVIDENCE OF. Nothing here says anything about a real switch.
//! Every byte below agrees with RFC 1213 and IF-MIB *by construction*, so a
//! green lane measures the agent, the wire format and the bus — never the
//! hardware. `BLOCKED-PLAN-504.01` records that no TEG-240WS is reachable from
//! this bench and no address for one could be verified by anything; that stays
//! true with this file in the tree. Do not read a passing lane as a switch that
//! answered.
//!
//! IT ENCODES BER ITSELF, AND THE DUPLICATION IS THE POINT. `snmp.rs`'s encoder
//! is private and this is an example — an external consumer of the crate — so
//! it could not reuse it even if that were wanted. It is not wanted: a fixture
//! built out of the encoder under test agrees with it whatever either of them
//! does, and the whole value of this file is that two independently written BER
//! implementations have to meet on the wire. Same argument as
//! `check_netgear_bus.py` restating `LEAVES` rather than importing them.
//!
//! NO Q-BRIDGE-MIB, DELIBERATELY. `dot1qVlanStaticTable` is answered with
//! `endOfMibView` like every other OID this table does not carry, so
//! `mib::vlans` takes its `Ok(None)` arm and the agent publishes three leaves
//! and reports `listening`. That is the assertion this fixture is for: the
//! agent's header claims an optional table that is legitimately absent must not
//! put a permanent `partial` on the agent's own state topic, and until now
//! nothing had made that claim meet a socket. Serving a VLAN table here — with
//! an offset `dot1dBasePort`, a `PortList` whose MSB is port 1, and the rest of
//! the decoder questions — belongs to PLAN-844.01, which owns that fixture and
//! is a different level: in-process against `Session`, not a second process on
//! a bus.
//!
//! THE PORT IS ALWAYS GIVEN, NEVER DEFAULTED TO 161. Binding 161 needs
//! privilege and would collide with a real agent on this host. The harness
//! takes an ephemeral port from the kernel and hands it here, which is also why
//! two sessions can run this lane a second apart.

use std::net::UdpSocket;

/// The community this fixture answers to. A request carrying anything else is
/// DROPPED rather than refused, which is what a real agent does — an SNMP agent
/// with the wrong community is indistinguishable from one that is not there,
/// and the lane asserts that the agent reports that as an unreachable switch
/// rather than as its own failure.
const DEFAULT_COMMUNITY: &str = "public";

const TAG_INTEGER: u8 = 0x02;
const TAG_OCTET_STRING: u8 = 0x04;
const TAG_OID: u8 = 0x06;
const TAG_SEQUENCE: u8 = 0x30;
const TAG_COUNTER32: u8 = 0x41;
const TAG_GAUGE32: u8 = 0x42;
const TAG_TIMETICKS: u8 = 0x43;
const TAG_NO_SUCH_OBJECT: u8 = 0x80;
const TAG_END_OF_MIB_VIEW: u8 = 0x82;

const PDU_GET: u8 = 0xA0;
const PDU_GET_NEXT: u8 = 0xA1;
const PDU_RESPONSE: u8 = 0xA2;

/// What one OID holds. Only the shapes MIB-II actually uses here — a fixture
/// that could encode every SMI type would be a second BER library.
enum Cell {
    Int(i64),
    /// Text or raw bytes; `ifPhysAddress` is the second kind.
    Bytes(Vec<u8>),
    Oid(Vec<u32>),
    Counter32(u32),
    Gauge32(u32),
    TimeTicks(u32),
}

fn oid(dotted: &str) -> Vec<u32> {
    dotted
        .trim_start_matches('.')
        .split('.')
        .map(|arc| arc.parse().expect("the fixture table holds only literal OIDs"))
        .collect()
}

/// The whole MIB this fixture implements, and it is deliberately small.
///
/// Two ports, because two is the smallest number that proves the merge folded
/// columns onto rows by index rather than by position. Port 1 is up and port 2
/// is down, so `ports.up` is 1 rather than `ports.count` — a count that equals
/// the row count would pass against a merge that never read `ifOperStatus`.
///
/// `sysContact` is an EMPTY STRING and not an absent OID. `mib::device`'s header
/// says the two must not collapse, and this is the row that holds it to it: an
/// unlabelled switch answers `""`, a switch without the object answers
/// `noSuchObject`, and only one of the two belongs in `notImplemented`.
fn table() -> Vec<(Vec<u32>, Cell)> {
    let mut rows: Vec<(Vec<u32>, Cell)> = vec![
        (oid("1.3.6.1.2.1.1.1.0"), Cell::Bytes(
            b"TRENDnet TEG-240WS (STUB FIXTURE - not a switch, see stub_snmp_switch.rs)".to_vec())),
        // A deliberately UNASSIGNED enterprise arc. A real TRENDnet sysObjectID
        // written here would be a fact about hardware this file has never met.
        (oid("1.3.6.1.2.1.1.2.0"), Cell::Oid(oid("1.3.6.1.4.1.99999.1"))),
        (oid("1.3.6.1.2.1.1.3.0"), Cell::TimeTicks(123_456)),
        (oid("1.3.6.1.2.1.1.4.0"), Cell::Bytes(Vec::new())),
        (oid("1.3.6.1.2.1.1.5.0"), Cell::Bytes(b"stub-teg-240ws".to_vec())),
        (oid("1.3.6.1.2.1.1.6.0"), Cell::Bytes(b"a fixture, not a rack".to_vec())),
        (oid("1.3.6.1.2.1.1.7.0"), Cell::Int(74)),
        (oid("1.3.6.1.2.1.2.1.0"), Cell::Int(2)),
    ];

    // ifTable, the ten required columns of `mib::COLUMNS`.
    for (index, up) in [(1u32, true), (2u32, false)] {
        let n = index;
        let alive = if up { 1 } else { 2 };
        rows.push((oid(&format!("1.3.6.1.2.1.2.2.1.2.{n}")), Cell::Bytes(format!("Port {n}").into_bytes())));
        rows.push((oid(&format!("1.3.6.1.2.1.2.2.1.3.{n}")), Cell::Int(6)));
        rows.push((oid(&format!("1.3.6.1.2.1.2.2.1.5.{n}")),
                   Cell::Gauge32(if up { 1_000_000_000 } else { 0 })));
        // Six raw bytes, not text. `Value::to_json` must render this as
        // `{"hex": "…"}` and `Shape::Mac` must turn it into a MAC — a fixture
        // that sent an ASCII MAC would never exercise either.
        rows.push((oid(&format!("1.3.6.1.2.1.2.2.1.6.{n}")),
                   Cell::Bytes(vec![0x02, 0x00, 0x5E, 0x10, 0x00, n as u8])));
        rows.push((oid(&format!("1.3.6.1.2.1.2.2.1.7.{n}")), Cell::Int(1)));
        rows.push((oid(&format!("1.3.6.1.2.1.2.2.1.8.{n}")), Cell::Int(alive)));
        // Above 2^31 on purpose: `read_unsigned`'s header says a Counter32 read
        // as a signed INTEGER is a negative octet count, and this is the row
        // that would catch it.
        rows.push((oid(&format!("1.3.6.1.2.1.2.2.1.10.{n}")),
                   Cell::Counter32(if up { 3_000_000_000 } else { 0 })));
        rows.push((oid(&format!("1.3.6.1.2.1.2.2.1.14.{n}")), Cell::Counter32(0)));
        rows.push((oid(&format!("1.3.6.1.2.1.2.2.1.16.{n}")), Cell::Counter32(if up { 4096 } else { 0 })));
        rows.push((oid(&format!("1.3.6.1.2.1.2.2.1.20.{n}")), Cell::Counter32(0)));
        // ifAlias, the optional ifXTable column.
        rows.push((oid(&format!("1.3.6.1.2.1.31.1.1.1.18.{n}")),
                   Cell::Bytes(if up { b"uplink to nothing".to_vec() } else { Vec::new() })));
        // dot3StatsDuplexStatus, the other optional column: full on the live
        // port, half on the dead one, so `duplex_name` is exercised twice.
        rows.push((oid(&format!("1.3.6.1.2.1.10.7.2.1.19.{n}")), Cell::Int(if up { 3 } else { 2 })));
    }

    // Lexical order is the whole contract of GETNEXT, and the arcs above are
    // not written in it -- `…2.2.1.10.1` sorts after `…2.2.1.8.1` numerically
    // and before it as text. Sorting on the arc vectors is what makes a walk
    // terminate; sorting on the dotted strings is the classic way to make an
    // SNMP fixture skip every column past the ninth.
    rows.sort_by(|a, b| a.0.cmp(&b.0));
    rows
}

// ── BER, written here and not borrowed ─────────────────────────────────────

fn tlv(out: &mut Vec<u8>, tag: u8, body: &[u8]) {
    out.push(tag);
    if body.len() < 0x80 {
        out.push(body.len() as u8);
    } else {
        let bytes = body.len().to_be_bytes();
        let first = bytes.iter().position(|b| *b != 0).unwrap_or(bytes.len() - 1);
        out.push(0x80 | (bytes.len() - first) as u8);
        out.extend_from_slice(&bytes[first..]);
    }
    out.extend_from_slice(body);
}

/// Minimal signed big-endian. The leading zero is KEPT when dropping it would
/// set the top bit — 200 encoded as one byte is -56.
fn integer(value: i64) -> Vec<u8> {
    let bytes = value.to_be_bytes();
    let mut start = 0usize;
    while start < 7 {
        let redundant = (bytes[start] == 0x00 && bytes[start + 1] & 0x80 == 0)
            || (bytes[start] == 0xFF && bytes[start + 1] & 0x80 != 0);
        if !redundant {
            break;
        }
        start += 1;
    }
    bytes[start..].to_vec()
}

/// Unsigned SMI types are NOT signed INTEGERs: a Counter32 of 3,000,000,000 has
/// its top bit set and must go on the wire as four bytes, not five with a
/// leading zero. Encoding it through `integer()` would still decode correctly
/// here and would be wrong on a real agent, so the two are kept apart.
fn unsigned(value: u32) -> Vec<u8> {
    let bytes = value.to_be_bytes();
    let first = bytes.iter().position(|b| *b != 0).unwrap_or(3);
    bytes[first..].to_vec()
}

fn encode_oid(arcs: &[u32]) -> Vec<u8> {
    let mut out = Vec::new();
    if arcs.len() < 2 {
        for arc in arcs {
            base128(&mut out, *arc);
        }
        return out;
    }
    base128(&mut out, arcs[0] * 40 + arcs[1]);
    for arc in &arcs[2..] {
        base128(&mut out, *arc);
    }
    out
}

fn base128(out: &mut Vec<u8>, value: u32) {
    let mut septets = [0u8; 5];
    let mut count = 0;
    let mut remaining = value;
    loop {
        septets[count] = (remaining & 0x7F) as u8;
        count += 1;
        remaining >>= 7;
        if remaining == 0 {
            break;
        }
    }
    for index in (0..count).rev() {
        out.push(if index == 0 { septets[index] } else { septets[index] | 0x80 });
    }
}

fn encode_cell(out: &mut Vec<u8>, cell: &Cell) {
    match cell {
        Cell::Int(v) => tlv(out, TAG_INTEGER, &integer(*v)),
        Cell::Bytes(b) => tlv(out, TAG_OCTET_STRING, b),
        Cell::Oid(o) => tlv(out, TAG_OID, &encode_oid(o)),
        Cell::Counter32(v) => tlv(out, TAG_COUNTER32, &unsigned(*v)),
        Cell::Gauge32(v) => tlv(out, TAG_GAUGE32, &unsigned(*v)),
        Cell::TimeTicks(v) => tlv(out, TAG_TIMETICKS, &unsigned(*v)),
    }
}

// ── BER, decoding only as far as the request needs ─────────────────────────

fn read_tlv<'a>(buffer: &'a [u8], position: &mut usize) -> Option<(u8, &'a [u8])> {
    if *position + 2 > buffer.len() {
        return None;
    }
    let tag = buffer[*position];
    let first = buffer[*position + 1];
    *position += 2;
    let length = if first & 0x80 == 0 {
        first as usize
    } else {
        let count = (first & 0x7F) as usize;
        if count == 0 || count > 4 || *position + count > buffer.len() {
            return None;
        }
        let mut value = 0usize;
        for byte in &buffer[*position..*position + count] {
            value = (value << 8) | *byte as usize;
        }
        *position += count;
        value
    };
    if *position + length > buffer.len() {
        return None;
    }
    let body = &buffer[*position..*position + length];
    *position += length;
    Some((tag, body))
}

fn read_integer(body: &[u8]) -> i64 {
    let mut value: i64 = if body.first().is_some_and(|b| b & 0x80 != 0) { -1 } else { 0 };
    for byte in body {
        value = (value << 8) | *byte as i64;
    }
    value
}

fn read_oid(body: &[u8]) -> Option<Vec<u32>> {
    let first = *body.first()?;
    let mut arcs = vec![first as u32 / 40, first as u32 % 40];
    let mut accumulator: u32 = 0;
    for byte in &body[1..] {
        accumulator = accumulator.checked_mul(128)?.checked_add((*byte & 0x7F) as u32)?;
        if byte & 0x80 == 0 {
            arcs.push(accumulator);
            accumulator = 0;
        }
    }
    Some(arcs)
}

/// What one datagram asked for: the community, the PDU, the request id and the
/// single varbind OID. `None` is a datagram this fixture will not answer.
struct Ask {
    community: Vec<u8>,
    pdu: u8,
    request_id: i64,
    oid: Vec<u32>,
}

fn parse(datagram: &[u8]) -> Option<Ask> {
    let mut at = 0usize;
    let (tag, message) = read_tlv(datagram, &mut at)?;
    if tag != TAG_SEQUENCE {
        return None;
    }
    let mut at = 0usize;
    let (_, _version) = read_tlv(message, &mut at)?;
    let (community_tag, community) = read_tlv(message, &mut at)?;
    if community_tag != TAG_OCTET_STRING {
        return None;
    }
    let (pdu, body) = read_tlv(message, &mut at)?;
    if pdu != PDU_GET && pdu != PDU_GET_NEXT {
        return None;
    }

    let mut at = 0usize;
    let (_, request_id) = read_tlv(body, &mut at)?;
    let request_id = read_integer(request_id);
    let (_, _error_status) = read_tlv(body, &mut at)?;
    let (_, _error_index) = read_tlv(body, &mut at)?;
    let (_, bindings) = read_tlv(body, &mut at)?;

    let mut at = 0usize;
    let (_, binding) = read_tlv(bindings, &mut at)?;
    let mut at = 0usize;
    let (oid_tag, oid_body) = read_tlv(binding, &mut at)?;
    if oid_tag != TAG_OID {
        return None;
    }

    Some(Ask {
        community: community.to_vec(),
        pdu,
        request_id,
        oid: read_oid(oid_body)?,
    })
}

/// A Response carrying exactly one varbind, error-status 0.
///
/// The EXCEPTIONS ARE VALUES AND NOT ERRORS, which is the half of SNMPv2c a
/// fixture most often gets wrong. `noSuchObject` and `endOfMibView` are
/// zero-length context tags in the varbind's value position; answering with
/// error-status 2 instead would make every walk in `mib.rs` report a fault
/// where the agent meant "that is the end of the table".
fn respond(request_id: i64, community: &[u8], oid: &[u32], value: Option<&Cell>, exception: u8) -> Vec<u8> {
    let mut binding_body = Vec::new();
    tlv(&mut binding_body, TAG_OID, &encode_oid(oid));
    match value {
        Some(cell) => encode_cell(&mut binding_body, cell),
        None => tlv(&mut binding_body, exception, &[]),
    }

    let mut binding = Vec::new();
    tlv(&mut binding, TAG_SEQUENCE, &binding_body);
    let mut bindings = Vec::new();
    tlv(&mut bindings, TAG_SEQUENCE, &binding);

    let mut pdu_body = Vec::new();
    tlv(&mut pdu_body, TAG_INTEGER, &integer(request_id));
    tlv(&mut pdu_body, TAG_INTEGER, &integer(0));
    tlv(&mut pdu_body, TAG_INTEGER, &integer(0));
    pdu_body.extend_from_slice(&bindings);

    let mut pdu = Vec::new();
    tlv(&mut pdu, PDU_RESPONSE, &pdu_body);

    let mut message_body = Vec::new();
    tlv(&mut message_body, TAG_INTEGER, &integer(1));
    tlv(&mut message_body, TAG_OCTET_STRING, community);
    message_body.extend_from_slice(&pdu);

    let mut message = Vec::new();
    tlv(&mut message, TAG_SEQUENCE, &message_body);
    message
}

fn main() {
    let mut port: Option<u16> = None;
    let mut community = DEFAULT_COMMUNITY.to_string();
    let mut arguments = std::env::args().skip(1);
    while let Some(flag) = arguments.next() {
        match flag.as_str() {
            "--port" => port = arguments.next().and_then(|v| v.parse().ok()),
            "--community" => community = arguments.next().unwrap_or_default(),
            other => {
                eprintln!("{}", serde_json::json!({
                    "error": format!("unknown flag {other}; --port <n> [--community <s>]")
                }));
                std::process::exit(2);
            }
        }
    }
    let Some(port) = port else {
        // Refused rather than defaulted, for the reason in the header: 161
        // needs privilege and belongs to whatever else is on this host.
        eprintln!("{}", serde_json::json!({ "error": "--port is required" }));
        std::process::exit(2);
    };

    let socket = match UdpSocket::bind(("127.0.0.1", port)) {
        Ok(socket) => socket,
        Err(why) => {
            eprintln!("{}", serde_json::json!({ "error": format!("cannot bind 127.0.0.1:{port}: {why}") }));
            std::process::exit(1);
        }
    };
    let mib = table();
    // Loopback only, and said out loud: this answers with no authentication
    // worth the name, and a fixture reachable from the LAN is a switch-shaped
    // thing on somebody else's scan.
    eprintln!("🧪 [STUB-SNMP] 127.0.0.1:{port} community {community}, {} objects, MIB-II only",
              mib.len());

    let mut buffer = vec![0u8; 8192];
    loop {
        let Ok((read, from)) = socket.recv_from(&mut buffer) else { continue };
        let Some(ask) = parse(&buffer[..read]) else { continue };
        if ask.community != community.as_bytes() {
            // Silent. See DEFAULT_COMMUNITY.
            continue;
        }

        let answer = match ask.pdu {
            PDU_GET => match mib.iter().find(|(o, _)| *o == ask.oid) {
                Some((o, cell)) => respond(ask.request_id, &ask.community, o, Some(cell), 0),
                None => respond(ask.request_id, &ask.community, &ask.oid, None, TAG_NO_SUCH_OBJECT),
            },
            _ => match mib.iter().find(|(o, _)| *o > ask.oid) {
                Some((o, cell)) => respond(ask.request_id, &ask.community, o, Some(cell), 0),
                None => respond(ask.request_id, &ask.community, &ask.oid, None, TAG_END_OF_MIB_VIEW),
            },
        };
        let _ = socket.send_to(&answer, from);
    }
}
