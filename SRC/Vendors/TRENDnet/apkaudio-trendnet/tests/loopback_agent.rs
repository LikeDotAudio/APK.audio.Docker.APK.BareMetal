// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! `loopback_agent` — the SNMP decoders and `Session` itself, driven over a
//! real UDP socket by an agent this file writes and serves in-process.
//!
//! **THIS IS A FIXTURE AND IT IS NOT A TEG-240WS.** Nothing measured here says
//! anything about a switch. Every byte the agent below puts on the wire agrees
//! with RFC 1213, IF-MIB and Q-BRIDGE-MIB *by construction*, so a green run
//! measures the decoder, the BER on both sides and `Session`'s walk — never the
//! hardware. `BLOCKED-PLAN-504.01` records that no TEG-240WS is reachable from
//! this bench. Do not read a passing test here as a switch that answered.
//!
//! WHY IT EXISTS AT ALL, GIVEN THAT. The crate's 38 unit tests build a
//! `Binding` or a byte slice by hand and assert what the decoder makes of it.
//! That is a fair test of the translation and no test of the PROTOCOL: the
//! lexical stop condition, the request-id pairing, the retry, the timeout, and
//! what happens when an agent answers an exception mid-table are reachable only
//! by putting a datagram on a socket. PLAN-455.01 measured four of the VLAN
//! decoder's answers against a stub it wrote in a session scratchpad; that plan
//! is swept and the scratchpad is gone, so a measurement nobody can re-run had
//! become a claim. These are the same four, durable. PLAN-844.01.
//!
//! IT ENCODES BER ITSELF AND THE DUPLICATION IS THE POINT. `snmp.rs`'s encoder
//! is private and an integration test is an external consumer of the crate, so
//! it could not be reused even if that were wanted — and it is not: a fixture
//! built out of the encoder under test agrees with it whatever either of them
//! does. Two independently written BER implementations meeting on a socket is
//! the whole value. Same argument `examples/stub_snmp_switch.rs` makes for
//! itself; that file is a SECOND PROCESS for the agent-on-a-bus level, and this
//! one is in-process against `Session`, which is why they are not one file.
//!
//! THE PORT IS ALWAYS THE KERNEL'S. Every agent below binds `127.0.0.1:0` and
//! reads the port back, so two `cargo test` runs a second apart never fight for
//! a number and nothing here needs privilege.

use std::net::UdpSocket;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use apkaudio_trendnet::mib;
use apkaudio_trendnet::snmp::Session;
use serde_json::Value as Json;

// ── what one OID holds ─────────────────────────────────────────────────────

/// A value the fixture can put in a varbind. Only the shapes these tests use —
/// a fixture that could encode every SMI type would be a second BER library.
#[derive(Clone)]
enum Cell {
    Int(i64),
    /// Text or a `PortList`. Both arrive as OCTET STRING and only `mib.rs`
    /// decides which is which, which is exactly what the PortList tests read.
    Bytes(Vec<u8>),
    /// An SNMPv2c EXCEPTION sitting at a real OID, rather than past the end of
    /// the table. `noSuchObject` mid-walk is the case a hand-built `Binding`
    /// can construct and no hand-built table can make a walk MEET.
    Exception(u8),
}

const TAG_INTEGER: u8 = 0x02;
const TAG_OCTET_STRING: u8 = 0x04;
const TAG_OID: u8 = 0x06;
const TAG_SEQUENCE: u8 = 0x30;
const TAG_NO_SUCH_OBJECT: u8 = 0x80;
const TAG_END_OF_MIB_VIEW: u8 = 0x82;

const PDU_GET: u8 = 0xA0;
const PDU_GET_NEXT: u8 = 0xA1;
const PDU_RESPONSE: u8 = 0xA2;

const COMMUNITY: &str = "public";

fn oid(dotted: &str) -> Vec<u32> {
    dotted
        .trim_start_matches('.')
        .split('.')
        .map(|arc| arc.parse().expect("the fixture table holds only literal OIDs"))
        .collect()
}

// ── the agent ──────────────────────────────────────────────────────────────

/// A UDP socket answering GET and GETNEXT out of a sorted table, on a thread.
///
/// STOPPED IN `Drop` RATHER THAN LEAKED. A test binary that leaves one thread
/// and one socket per test behind still passes, and it also hides a serve loop
/// that spins; the flag and the 50 ms read timeout mean the thread notices the
/// end of the test it belongs to.
struct Agent {
    port: u16,
    running: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Agent {
    /// Serve `rows`. They are sorted here, on the ARC VECTORS: lexical order is
    /// the whole contract of GETNEXT, and `…1.10.1` sorts after `…1.8.1`
    /// numerically and before it as text — sorting the dotted strings is the
    /// classic way to build a fixture that silently skips every column past the
    /// ninth.
    fn serving(rows: Vec<(Vec<u32>, Cell)>) -> Agent {
        let mut table = rows;
        table.sort_by(|a, b| a.0.cmp(&b.0));

        let socket = UdpSocket::bind(("127.0.0.1", 0)).expect("the kernel has a loopback port");
        let port = socket.local_addr().expect("a bound socket has an address").port();
        socket
            .set_read_timeout(Some(Duration::from_millis(50)))
            .expect("a read timeout the shutdown flag can be noticed through");

        let running = Arc::new(AtomicBool::new(true));
        let flag = running.clone();
        let thread = std::thread::spawn(move || {
            let mut buffer = vec![0u8; 8192];
            while flag.load(Ordering::Relaxed) {
                let Ok((read, from)) = socket.recv_from(&mut buffer) else { continue };
                let Some(ask) = parse(&buffer[..read]) else { continue };
                if ask.community != COMMUNITY.as_bytes() {
                    continue;
                }
                let answer = match ask.pdu {
                    PDU_GET => match table.iter().find(|(o, _)| *o == ask.oid) {
                        Some((o, cell)) => respond(ask.request_id, &ask.community, o, Some(cell), 0),
                        None => respond(ask.request_id, &ask.community, &ask.oid, None, TAG_NO_SUCH_OBJECT),
                    },
                    _ => match table.iter().find(|(o, _)| *o > ask.oid) {
                        Some((o, cell)) => respond(ask.request_id, &ask.community, o, Some(cell), 0),
                        None => respond(ask.request_id, &ask.community, &ask.oid, None, TAG_END_OF_MIB_VIEW),
                    },
                };
                let _ = socket.send_to(&answer, from);
            }
        });

        Agent { port, running, thread: Some(thread) }
    }

    /// A session pointed at this agent. One second, not the CLI's default: a
    /// loopback answer that takes a second has failed, and a test that waits
    /// out a real timeout on every case is a test nobody runs.
    fn session(&self) -> Session {
        Session::open(&format!("127.0.0.1:{}", self.port), COMMUNITY, Duration::from_secs(1))
            .expect("a session against a socket this process is holding open")
    }
}

impl Drop for Agent {
    fn drop(&mut self) {
        self.running.store(false, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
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
        Cell::Exception(tag) => tlv(out, *tag, &[]),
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

/// What one datagram asked for. `None` is a datagram this fixture will not
/// answer at all, which is what a real agent does with a malformed one.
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

    Some(Ask { community: community.to_vec(), pdu, request_id, oid: read_oid(oid_body)? })
}

/// A Response carrying exactly one varbind, error-status 0.
///
/// THE EXCEPTIONS ARE VALUES AND NOT ERRORS, which is the half of SNMPv2c a
/// fixture most often gets wrong. `noSuchObject` and `endOfMibView` are
/// zero-length context tags in the varbind's VALUE position; answering with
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

// ── the tables these tests serve ───────────────────────────────────────────

const VLAN_NAME: &str = "1.3.6.1.2.1.17.7.1.4.3.1.1";
const VLAN_EGRESS: &str = "1.3.6.1.2.1.17.7.1.4.3.1.2";
const VLAN_UNTAGGED: &str = "1.3.6.1.2.1.17.7.1.4.3.1.4";
const PORT_PVID: &str = "1.3.6.1.2.1.17.7.1.4.5.1.1";
const PORT_IFINDEX: &str = "1.3.6.1.2.1.17.1.4.1.2";

/// MIB-II scalars and nothing under `dot1q` — a switch whose Q-BRIDGE-MIB is
/// genuinely absent rather than one that would not answer.
fn mib_two_only() -> Vec<(Vec<u32>, Cell)> {
    vec![
        (oid("1.3.6.1.2.1.1.1.0"), Cell::Bytes(b"a fixture, not a switch".to_vec())),
        (oid("1.3.6.1.2.1.1.5.0"), Cell::Bytes(b"loopback-fixture".to_vec())),
        (oid("1.3.6.1.2.1.2.1.0"), Cell::Int(2)),
    ]
}

/// Two static VLANs, and every number in it chosen so a decoder that took the
/// obvious wrong turn is visibly wrong rather than accidentally right.
///
/// VLAN 1's egress is `0x81`: ports 1 AND 8, MSB first. A decoder shifting from
/// the LSB reports `[1, 8]` for this too — the pattern is a palindrome — so
/// VLAN 20 carries `0x40`, which is port 2 read correctly and port 7 read
/// backwards. A one-port asymmetric membership is the only shape that catches
/// the mirror, and PLAN-455.01's fourth measurement was exactly this.
///
/// `dot1dBasePortIfIndex` is DELIBERATELY NOT THE IDENTITY: bridge port 1 is
/// ifIndex 101 and bridge port 2 is ifIndex 102. BRIDGE-MIB exists because the
/// two index spaces are allowed to differ, `vlans` is indexed by bridge port
/// and `ports` by ifIndex, and a consumer with no join key has to ASSUME they
/// are the same number. A fixture that used the identity here would pass
/// against a decoder that never read the column.
fn two_vlans_and_an_offset_bridge_port_map() -> Vec<(Vec<u32>, Cell)> {
    let mut rows = mib_two_only();
    rows.extend([
        (oid(&format!("{PORT_IFINDEX}.1")), Cell::Int(101)),
        (oid(&format!("{PORT_IFINDEX}.2")), Cell::Int(102)),
        (oid(&format!("{VLAN_NAME}.1")), Cell::Bytes(b"default".to_vec())),
        (oid(&format!("{VLAN_NAME}.20")), Cell::Bytes(b"studio-a".to_vec())),
        (oid(&format!("{VLAN_EGRESS}.1")), Cell::Bytes(vec![0x81])),
        (oid(&format!("{VLAN_EGRESS}.20")), Cell::Bytes(vec![0x40])),
        (oid(&format!("{VLAN_UNTAGGED}.1")), Cell::Bytes(vec![0x80])),
        (oid(&format!("{VLAN_UNTAGGED}.20")), Cell::Bytes(vec![0x00])),
        (oid(&format!("{PORT_PVID}.1")), Cell::Int(1)),
        (oid(&format!("{PORT_PVID}.2")), Cell::Int(20)),
    ]);
    rows
}

fn vlan_rows(payload: &Json) -> &Vec<Json> {
    payload["vlans"].as_array().expect("the leaf carries a vlans array")
}

fn row_for(payload: &Json, vlan_id: u64) -> &Json {
    vlan_rows(payload)
        .iter()
        .find(|row| row["vlanId"].as_u64() == Some(vlan_id))
        .unwrap_or_else(|| panic!("no row for VLAN {vlan_id} in {payload}"))
}

// ── PLAN-455.01's four measurements, made durable ──────────────────────────

/// An agent with no Q-BRIDGE-MIB answers `endOfMibView` to the name walk, and
/// that must read as "this switch has no VLAN table" rather than as a failure.
///
/// The distinction is `vlans()`'s own: `Ok(None)` is an absent table and `Err`
/// is a read that did not happen, and the agent's header states that an
/// optional table legitimately absent must not put a permanent `partial` on the
/// agent's state topic. Nothing had made that claim meet a socket in-process.
#[test]
fn an_absent_vlan_table_is_no_table_and_not_an_error() {
    let agent = Agent::serving(mib_two_only());
    let answer = mib::vlans(&agent.session()).expect("an absent table is not a read failure");
    assert!(answer.is_none(), "an agent with no dot1q subtree answered {answer:?}");
}

/// A two-VLAN static table comes back as two rows, in VLAN id order, each
/// carrying the name the agent put on the wire.
#[test]
fn a_two_vlan_static_table_comes_back_as_two_named_rows() {
    let agent = Agent::serving(two_vlans_and_an_offset_bridge_port_map());
    let payload = mib::vlans(&agent.session())
        .expect("the table reads")
        .expect("the table is present");

    assert_eq!(payload["count"].as_u64(), Some(2));
    let ids: Vec<u64> = vlan_rows(&payload).iter().filter_map(|r| r["vlanId"].as_u64()).collect();
    assert_eq!(ids, vec![1, 20], "rows come back in VLAN id order");
    assert_eq!(row_for(&payload, 1)["name"], Json::from("default"));
    assert_eq!(row_for(&payload, 20)["name"], Json::from("studio-a"));
}

/// A `PortList` is read MOST SIGNIFICANT BIT FIRST, over a socket rather than
/// out of a hand-built `Binding`.
///
/// `0x40` is the assertion that matters. It is port 2 read per RFC 2674 and
/// port 7 read from the LSB, and a decoder off by that mirror is only visibly
/// wrong when a membership is asymmetric — which on a small bench can take
/// months to notice.
#[test]
fn a_port_list_is_read_most_significant_bit_first() {
    let agent = Agent::serving(two_vlans_and_an_offset_bridge_port_map());
    let payload = mib::vlans(&agent.session())
        .expect("the table reads")
        .expect("the table is present");

    assert_eq!(row_for(&payload, 1)["egress"], serde_json::json!([1, 8]), "0x81 is ports 1 and 8");
    assert_eq!(row_for(&payload, 20)["egress"], serde_json::json!([2]), "0x40 is port 2, not port 7");
    assert_eq!(row_for(&payload, 1)["untagged"], serde_json::json!([1]), "0x80 is port 1");
    assert_eq!(
        row_for(&payload, 20)["untagged"],
        serde_json::json!([]),
        "an all-zero PortList is a VLAN with no untagged members, not an absent column"
    );
}

/// THE ONE THAT MATTERS. `dot1dBasePort` is not `ifIndex` here, and the
/// published `bridgePorts` array has to carry the mapping rather than let a
/// consumer assume the identity.
///
/// This is the assumption PLAN-644.01 says cannot be checked against hardware
/// nobody can reach. A fixture that offsets the two index spaces is what proves
/// the join key is USED: delete the `dot1dBasePortIfIndex` walk from
/// `mib::vlans`, or the `ifIndex` arm from `mib::bridge_port_rows`, and this
/// test fails. A fixture whose removal breaks nothing was not testing anything.
#[test]
fn a_bridge_port_that_is_not_its_ifindex_is_published_as_the_join_key() {
    let agent = Agent::serving(two_vlans_and_an_offset_bridge_port_map());
    let payload = mib::vlans(&agent.session())
        .expect("the table reads")
        .expect("the table is present");

    let ports = payload["bridgePorts"].as_array().expect("the join key is published");
    assert_eq!(ports.len(), 2);
    assert_eq!(ports[0]["bridgePort"].as_u64(), Some(1));
    assert_eq!(ports[0]["ifIndex"].as_u64(), Some(101), "the join key is read, not assumed");
    assert_eq!(ports[0]["pvid"].as_u64(), Some(1));
    assert_eq!(ports[1]["bridgePort"].as_u64(), Some(2));
    assert_eq!(ports[1]["ifIndex"].as_u64(), Some(102));
    assert_eq!(ports[1]["pvid"].as_u64(), Some(20));

    // And the two spaces really are different in this fixture, so the assertion
    // above cannot be satisfied by a decoder that echoed the index back.
    for row in ports {
        assert_ne!(row["bridgePort"], row["ifIndex"], "the fixture offsets the two on purpose");
    }
}

// ── the protocol paths a hand-built Binding cannot reach ───────────────────

/// A walk stops when the agent's answer leaves the subtree, and the object it
/// stopped ON is not in the result.
///
/// Reachable only over a socket: `walk` asks GETNEXT until the OID it gets back
/// no longer starts with the root, and the object that ends it is whatever the
/// agent happens to hold next. Here that is the `dot1q` name column sitting
/// lexically after the bridge-port map, so the walk is ended by a real
/// neighbour rather than by the end of the MIB.
#[test]
fn a_walk_stops_when_the_agent_leaves_the_subtree() {
    let agent = Agent::serving(two_vlans_and_an_offset_bridge_port_map());
    let session = agent.session();

    let found = session.walk(&oid(PORT_IFINDEX), 64).expect("the walk completes");
    assert_eq!(found.len(), 2, "two bridge ports and nothing from the neighbouring subtree");
    for binding in &found {
        assert!(binding.oid.starts_with(&oid(PORT_IFINDEX)), "{:?} left the subtree", binding.oid);
    }

    // The whole dot1q name column, by contrast, ends at the end of the MIB.
    let names = session.walk(&oid(VLAN_NAME), 64).expect("the walk completes");
    assert_eq!(names.len(), 2);
}

/// An exception mid-table ends the walk rather than being folded into it.
///
/// A varbind carrying `noSuchObject` holds no data, and a walk that pushed it
/// would put a row into a table for an object the agent said it does not have.
/// This is the case a hand-built `Binding` can construct and no hand-built
/// table can make `walk` MEET — the agent has to answer one.
#[test]
fn a_nosuchobject_mid_table_ends_the_walk_rather_than_becoming_a_row() {
    let mut rows = mib_two_only();
    rows.extend([
        (oid(&format!("{VLAN_NAME}.1")), Cell::Bytes(b"default".to_vec())),
        (oid(&format!("{VLAN_NAME}.20")), Cell::Exception(TAG_NO_SUCH_OBJECT)),
        (oid(&format!("{VLAN_NAME}.30")), Cell::Bytes(b"never reached".to_vec())),
    ]);
    let agent = Agent::serving(rows);

    let found = agent.session().walk(&oid(VLAN_NAME), 64).expect("an exception is not a read failure");
    assert_eq!(found.len(), 1, "the walk stopped at the exception: {found:?}");
    assert_eq!(found[0].oid, oid(&format!("{VLAN_NAME}.1")));

    // And a GET of that same OID still HANDS BACK the exception rather than
    // erroring, because "the switch does not implement this" is an answer.
    let binding = agent
        .session()
        .get(&oid(&format!("{VLAN_NAME}.20")))
        .expect("an exception comes back as a value");
    assert!(binding.value.is_exception(), "{:?} is not an exception", binding.value);
}

/// An agent that never answers is reported, not waited on forever.
///
/// The socket is bound and read from by nobody, so the datagrams arrive and
/// nothing comes back — a genuine timeout rather than the ICMP port-unreachable
/// an unbound port would produce, which takes a different arm entirely.
#[test]
fn an_agent_that_never_answers_times_out_with_a_sentence() {
    let black_hole = UdpSocket::bind(("127.0.0.1", 0)).expect("the kernel has a loopback port");
    let port = black_hole.local_addr().expect("a bound socket has an address").port();

    let session = Session::open(&format!("127.0.0.1:{port}"), COMMUNITY, Duration::from_millis(120))
        .expect("opening a session sends nothing and cannot time out");

    let started = std::time::Instant::now();
    let answer = session.get(&oid("1.3.6.1.2.1.1.1.0"));
    let waited = started.elapsed();

    let why = answer.expect_err("a silent agent is not a successful read");
    assert!(why.contains("No answer"), "the sentence does not name the silence: {why}");
    assert!(why.contains("attempts"), "the sentence does not say it retried: {why}");
    // Three attempts at 120 ms, and nothing like the CLI's default: a timeout
    // that is not honoured is the failure this asserts against.
    assert!(waited < Duration::from_secs(3), "the read timeout was not honoured: waited {waited:?}");
}

/// The wrong community is silence on the wire, and silence is a timeout.
///
/// An SNMP agent with the wrong community is indistinguishable from one that is
/// not there, and this asserts the crate reports it that way rather than as its
/// own failure. Only reachable over a socket: nothing in a hand-built `Binding`
/// carries a community at all.
#[test]
fn the_wrong_community_is_indistinguishable_from_an_agent_that_is_not_there() {
    let agent = Agent::serving(mib_two_only());
    let session = Session::open(
        &format!("127.0.0.1:{}", agent.port),
        "not-the-community",
        Duration::from_millis(120),
    )
    .expect("a session opens against any address");

    let why = session
        .get(&oid("1.3.6.1.2.1.1.1.0"))
        .expect_err("the fixture drops a request it will not answer");
    assert!(why.contains("No answer"), "{why}");
}
