// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! SNMPv2c over UDP: enough of it to ask a switch a question, and no more.
//!
//! WHAT THIS OWNS. The wire. One `Session` is one UDP socket pointed at one
//! agent, plus the BER encoding of a GetRequest / GetNextRequest and the
//! decoding of the Response that comes back. It knows nothing about switches,
//! interfaces or MQTT -- `mib.rs` owns which OIDs are worth asking for and
//! `publish.rs` owns where the answers go.
//!
//! WHAT IT MUST NOT DO. It must not SET. There is no SetRequest here and there
//! must not be one: a community string with write access turns a poller into a
//! configuration plane, and outward-facing changes to real hardware go through
//! a path where a human confirmed them. It must not retry forever, and it must
//! not hold a socket between calls to `Session::open`.
//!
//! WHY HAND-ROLLED. See the manifest: this is a hundred lines of tag-length-
//! value against `std::net::UdpSocket`, it has tests that need no switch, and
//! it adds nothing to a lockfile that is built offline.
//!
//! WHAT v2c MEANS HERE, AND WHAT IT DOES NOT. Version byte 1, a community
//! string in clear text, and no authentication worth the name -- SNMPv2c is a
//! READ credential shouted across the LAN. That is a property of the protocol
//! the switch offers, not a shortcut taken here, and it is why the agent takes
//! the community from the environment rather than argv and why nothing in this
//! file can write.
//!
//! GETNEXT, NOT GETBULK. A walk of the interface table on a 24-port switch is a
//! few hundred round trips of a few dozen bytes on the same LAN segment; GETBULK
//! would make it one tenth as many packets and twice as much decoder, and the
//! poll interval is thirty seconds. If a walk ever spans a WAN link, that trade
//! flips and this is where it changes.

use std::cell::Cell;
use std::net::{ToSocketAddrs, UdpSocket};
use std::time::Duration;

/// An object identifier as its arcs. `1.3.6.1.2.1.1.1.0` is nine of them.
pub type Oid = Vec<u32>;

/// SNMP application tags. The four SMI types below are why a decoder cannot
/// just handle the universal ones: a Counter32 is `0x41`, not an INTEGER, and a
/// reader that does not know that reports a port's octet count as unparseable.
const TAG_INTEGER: u8 = 0x02;
const TAG_OCTET_STRING: u8 = 0x04;
const TAG_NULL: u8 = 0x05;
const TAG_OID: u8 = 0x06;
const TAG_SEQUENCE: u8 = 0x30;
const TAG_IP_ADDRESS: u8 = 0x40;
const TAG_COUNTER32: u8 = 0x41;
const TAG_GAUGE32: u8 = 0x42;
const TAG_TIMETICKS: u8 = 0x43;
const TAG_OPAQUE: u8 = 0x44;
const TAG_COUNTER64: u8 = 0x46;

/// The three exception values v2c answers a walk with instead of an error.
/// `EndOfMibView` in particular is NOT a failure -- it is how the agent says
/// "there is nothing after that", and treating it as one turns the end of every
/// walk into a reported fault.
const TAG_NO_SUCH_OBJECT: u8 = 0x80;
const TAG_NO_SUCH_INSTANCE: u8 = 0x81;
const TAG_END_OF_MIB_VIEW: u8 = 0x82;

const PDU_GET: u8 = 0xA0;
const PDU_GET_NEXT: u8 = 0xA1;
const PDU_RESPONSE: u8 = 0xA2;

/// The registered SNMP agent port. Overridable by writing `host:port`, which is
/// what a stub in a test harness needs.
pub const DEFAULT_PORT: u16 = 161;

/// One datagram may not exceed this. 65535 is the theoretical ceiling; a
/// response to a single-varbind GETNEXT is tens of bytes, and a switch that
/// answered with more than 8 KiB has answered a question we did not ask.
const MAX_DATAGRAM: usize = 8192;

/// How many times one request is put on the wire before it is called lost.
///
/// UDP HAS NO RETRANSMISSION AND THIS IS THE WHOLE OF OURS. A dropped packet on
/// a busy switch's management CPU is ordinary, and a walk that abandons the
/// table on the first drop reports a 24-port switch as a 9-port one -- a wrong
/// answer, which is worse than a slow one.
const ATTEMPTS: u32 = 3;

/// A value as the agent sent it, before anything decided what it means.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Int(i64),
    /// Not necessarily text. `ifPhysAddress` is six raw bytes and `sysDescr` is
    /// a string, and both arrive as OCTET STRING; deciding which is which is
    /// `mib.rs`'s job, not this one's.
    Bytes(Vec<u8>),
    Null,
    Oid(Oid),
    Ip([u8; 4]),
    Counter32(u32),
    Gauge32(u32),
    TimeTicks(u32),
    Counter64(u64),
    /// The agent knows of no such object / instance, or the walk ran off the
    /// end of the view. Carried rather than discarded so a caller can tell
    /// "the switch does not implement this" from "the switch did not answer".
    NoSuchObject,
    NoSuchInstance,
    EndOfMibView,
    /// A tag this decoder has no opinion about, kept whole. Reporting the bytes
    /// is honest; guessing a type is not.
    Unknown(u8, Vec<u8>),
}

impl Value {
    /// The value as a `serde_json::Value`, for a payload or for stdout.
    ///
    /// An OCTET STRING is rendered as text when it is valid UTF-8 with no
    /// control bytes, and as `{"hex": "00:11:.."}` otherwise. That split is
    /// here rather than in `mib.rs` because it is a property of the wire type:
    /// a MAC address put through `from_utf8_lossy` becomes replacement
    /// characters, and a payload of those is unrecoverable.
    pub fn to_json(&self) -> serde_json::Value {
        match self {
            Value::Int(v) => serde_json::json!(v),
            Value::Bytes(b) => match printable(b) {
                Some(text) => serde_json::json!(text),
                None => serde_json::json!({ "hex": hex_colons(b) }),
            },
            Value::Null => serde_json::Value::Null,
            Value::Oid(oid) => serde_json::json!(oid_to_dotted(oid)),
            Value::Ip(v) => serde_json::json!(format!("{}.{}.{}.{}", v[0], v[1], v[2], v[3])),
            Value::Counter32(v) => serde_json::json!(v),
            Value::Gauge32(v) => serde_json::json!(v),
            Value::TimeTicks(v) => serde_json::json!(v),
            Value::Counter64(v) => serde_json::json!(v),
            Value::NoSuchObject => serde_json::json!("noSuchObject"),
            Value::NoSuchInstance => serde_json::json!("noSuchInstance"),
            Value::EndOfMibView => serde_json::json!("endOfMibView"),
            Value::Unknown(tag, body) => {
                serde_json::json!({ "tag": tag, "hex": hex_colons(body) })
            }
        }
    }

    /// The value as an unsigned number when it is one, whatever flavour of
    /// integer the agent chose. `ifSpeed` is a Gauge32, `ifInOctets` a
    /// Counter32 and `ifIndex` an INTEGER; a caller that wants the number
    /// should not have to know which.
    pub fn as_u64(&self) -> Option<u64> {
        match self {
            Value::Int(v) if *v >= 0 => Some(*v as u64),
            Value::Counter32(v) | Value::Gauge32(v) | Value::TimeTicks(v) => Some(*v as u64),
            Value::Counter64(v) => Some(*v),
            _ => None,
        }
    }

    /// True for the three v2c exceptions. A varbind carrying one holds no data
    /// and must not be merged into a table row as if it did.
    pub fn is_exception(&self) -> bool {
        matches!(
            self,
            Value::NoSuchObject | Value::NoSuchInstance | Value::EndOfMibView
        )
    }
}

/// One name and one value, which is all an SNMP response ever carries.
#[derive(Debug, Clone, PartialEq)]
pub struct Binding {
    pub oid: Oid,
    pub value: Value,
}

/// A pointed UDP socket and a community string.
///
/// NOT A CONNECTION. SNMP has none; `open` resolves the address and calls
/// `connect` so the kernel filters replies from anywhere else, and that is the
/// entire session state apart from the request-id counter.
pub struct Session {
    socket: UdpSocket,
    community: Vec<u8>,
    /// Monotonic per session. It is what pairs a reply with its request, and a
    /// reply carrying a stale id -- a late retransmission of a request we gave
    /// up on -- is dropped rather than believed.
    next_id: Cell<i32>,
}

impl Session {
    /// `host` is an address, optionally `host:port`; port 161 when unwritten.
    ///
    /// IPv6 IS REFUSED RATHER THAN GUESSED AT, and that is the point of the
    /// third arm. `fe80::1` carries colons that are not a port separator, so
    /// appending `:161` to it yields an address that RESOLVES -- to something
    /// nobody asked for. Every managed switch on this bench is v4; a v6 one
    /// should arrive as a stated limit here, not as a silent wrong target.
    pub fn open(host: &str, community: &str, timeout: Duration) -> Result<Session, String> {
        let target = match host.matches(':').count() {
            0 => format!("{host}:{DEFAULT_PORT}"),
            1 => host.to_string(),
            _ => {
                return Err(format!(
                    "`{host}` looks like an IPv6 literal, and this crate speaks IPv4 only"
                ))
            }
        };

        let address = target
            .to_socket_addrs()
            .map_err(|e| format!("Cannot resolve {target}: {e}"))?
            .next()
            .ok_or_else(|| format!("Cannot resolve {target}: no address"))?;

        // 0.0.0.0:0 -- an ephemeral local port. Binding the SNMP port would
        // need privilege and would collide with an agent running on this box.
        let socket = UdpSocket::bind("0.0.0.0:0")
            .map_err(|e| format!("Cannot open a local UDP socket: {e}"))?;
        socket
            .set_read_timeout(Some(timeout))
            .map_err(|e| format!("Cannot set the read timeout: {e}"))?;
        socket
            .connect(address)
            .map_err(|e| format!("Cannot point a socket at {address}: {e}"))?;

        Ok(Session {
            socket,
            community: community.as_bytes().to_vec(),
            next_id: Cell::new(1),
        })
    }

    /// One GetRequest for one object. The varbind comes back whatever it holds,
    /// including a `noSuchObject` -- an OID the switch does not implement is an
    /// answer, and callers that walk a list of candidates depend on getting it.
    pub fn get(&self, oid: &[u32]) -> Result<Binding, String> {
        self.one(PDU_GET, oid)
    }

    /// One GetNextRequest. The lexical successor of `oid`, which is how a table
    /// is read without knowing its indices in advance.
    pub fn get_next(&self, oid: &[u32]) -> Result<Binding, String> {
        self.one(PDU_GET_NEXT, oid)
    }

    /// Every object under `root`, in lexical order.
    ///
    /// THREE THINGS END A WALK and all three are normal: an OID that no longer
    /// starts with `root` (the subtree is finished), an `endOfMibView` (the MIB
    /// is finished), and `limit` (this is finished being reasonable). The limit
    /// is not a timeout in disguise -- an agent that answers a GETNEXT with an
    /// OID that does not increase would otherwise loop here forever, and buggy
    /// agents that do exactly that are why every SNMP tool has this guard.
    pub fn walk(&self, root: &[u32], limit: usize) -> Result<Vec<Binding>, String> {
        let mut found = Vec::new();
        let mut cursor: Oid = root.to_vec();

        while found.len() < limit {
            let binding = self.get_next(&cursor)?;
            if binding.value.is_exception() || !binding.oid.starts_with(root) {
                break;
            }
            if binding.oid <= cursor {
                return Err(format!(
                    "The agent answered GETNEXT({}) with {}, which does not increase",
                    oid_to_dotted(&cursor),
                    oid_to_dotted(&binding.oid)
                ));
            }
            cursor = binding.oid.clone();
            found.push(binding);
        }
        Ok(found)
    }

    fn one(&self, pdu_tag: u8, oid: &[u32]) -> Result<Binding, String> {
        let request_id = self.next_id.get();
        self.next_id.set(request_id.wrapping_add(1));

        let datagram = encode_request(pdu_tag, &self.community, request_id, oid);
        let mut buffer = vec![0u8; MAX_DATAGRAM];

        let mut last: String = String::new();
        for _ in 0..ATTEMPTS {
            if let Err(e) = self.socket.send(&datagram) {
                last = format!("Cannot send to the agent: {e}");
                continue;
            }
            match self.socket.recv(&mut buffer) {
                Ok(read) => match decode_response(&buffer[..read], request_id) {
                    // A reply for a request we have given up on: read the next
                    // one rather than reporting the mismatch as a failure.
                    Ok(None) => continue,
                    Ok(Some(binding)) => return Ok(binding),
                    Err(e) => return Err(e),
                },
                Err(e) => last = format!("No answer from the agent: {e}"),
            }
        }
        Err(if last.is_empty() {
            format!("No answer for {} after {ATTEMPTS} attempts", oid_to_dotted(oid))
        } else {
            format!("{last} (after {ATTEMPTS} attempts)")
        })
    }
}

// ── BER, encoding ──────────────────────────────────────────────────────────

/// A tag, a length and a body. The length is short-form below 128 and long-form
/// above it, which is the one piece of BER that is easy to write and easy to get
/// wrong: a 200-byte body written with a short-form length says 200 is a tag.
fn encode_tlv(out: &mut Vec<u8>, tag: u8, body: &[u8]) {
    out.push(tag);
    let length = body.len();
    if length < 0x80 {
        out.push(length as u8);
    } else {
        let bytes = length.to_be_bytes();
        let first = bytes.iter().position(|b| *b != 0).unwrap_or(bytes.len() - 1);
        let significant = &bytes[first..];
        out.push(0x80 | significant.len() as u8);
        out.extend_from_slice(significant);
    }
    out.extend_from_slice(body);
}

/// Minimal two's-complement bytes, big-endian. INTEGER is signed even where the
/// value never is, so a leading zero byte is kept whenever dropping it would
/// make the top bit set and turn 200 into -56.
fn encode_integer(value: i64) -> Vec<u8> {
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

/// The BER form of an OID: the first two arcs share one byte, every arc after
/// them is base-128 with the continuation bit set on all but the last septet.
fn encode_oid(oid: &[u32]) -> Vec<u8> {
    let mut out = Vec::new();
    if oid.len() < 2 {
        // Not reachable from this crate -- every OID here is a constant in
        // `mib.rs` -- but a one-arc OID must not silently encode as nothing.
        for arc in oid {
            push_base128(&mut out, *arc);
        }
        return out;
    }
    push_base128(&mut out, oid[0] * 40 + oid[1]);
    for arc in &oid[2..] {
        push_base128(&mut out, *arc);
    }
    out
}

fn push_base128(out: &mut Vec<u8>, value: u32) {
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
        let last = index == 0;
        out.push(if last { septets[index] } else { septets[index] | 0x80 });
    }
}

/// A whole SNMPv2c request datagram for exactly one varbind.
///
/// Built inside-out because BER lengths cover what follows them: the varbind
/// list must exist before the PDU that states its length can be written.
fn encode_request(pdu_tag: u8, community: &[u8], request_id: i32, oid: &[u32]) -> Vec<u8> {
    let mut binding = Vec::new();
    let mut binding_body = Vec::new();
    encode_tlv(&mut binding_body, TAG_OID, &encode_oid(oid));
    encode_tlv(&mut binding_body, TAG_NULL, &[]);
    encode_tlv(&mut binding, TAG_SEQUENCE, &binding_body);

    let mut bindings = Vec::new();
    encode_tlv(&mut bindings, TAG_SEQUENCE, &binding);

    let mut pdu_body = Vec::new();
    encode_tlv(&mut pdu_body, TAG_INTEGER, &encode_integer(request_id as i64));
    encode_tlv(&mut pdu_body, TAG_INTEGER, &encode_integer(0)); // error-status
    encode_tlv(&mut pdu_body, TAG_INTEGER, &encode_integer(0)); // error-index
    pdu_body.extend_from_slice(&bindings);

    let mut pdu = Vec::new();
    encode_tlv(&mut pdu, pdu_tag, &pdu_body);

    let mut message_body = Vec::new();
    // Version 1 is the wire encoding of SNMPv2c. Version 0 would be v1, and the
    // difference matters: v1 has no exception values, so a v1 walk cannot tell
    // "no such object" from a table it has run off the end of.
    encode_tlv(&mut message_body, TAG_INTEGER, &encode_integer(1));
    encode_tlv(&mut message_body, TAG_OCTET_STRING, community);
    message_body.extend_from_slice(&pdu);

    let mut message = Vec::new();
    encode_tlv(&mut message, TAG_SEQUENCE, &message_body);
    message
}

// ── BER, decoding ──────────────────────────────────────────────────────────

/// One tag and its body, advancing `position` past both.
///
/// Every length is checked against what is actually in the buffer. A truncated
/// datagram is a hostile or broken agent, and slicing past the end on one is a
/// panic in a process whose whole job is to keep reporting.
fn read_tlv<'a>(buffer: &'a [u8], position: &mut usize) -> Result<(u8, &'a [u8]), String> {
    if *position + 2 > buffer.len() {
        return Err("Truncated BER: no room for a tag and a length".to_string());
    }
    let tag = buffer[*position];
    let first = buffer[*position + 1];
    *position += 2;

    let length = if first & 0x80 == 0 {
        first as usize
    } else {
        let count = (first & 0x7F) as usize;
        if count == 0 || count > 4 {
            return Err(format!("Unsupported BER length form: {count} bytes"));
        }
        if *position + count > buffer.len() {
            return Err("Truncated BER: length bytes run past the datagram".to_string());
        }
        let mut value = 0usize;
        for byte in &buffer[*position..*position + count] {
            value = (value << 8) | *byte as usize;
        }
        *position += count;
        value
    };

    if *position + length > buffer.len() {
        return Err(format!(
            "Truncated BER: tag 0x{tag:02X} claims {length} bytes and {} remain",
            buffer.len() - *position
        ));
    }
    let body = &buffer[*position..*position + length];
    *position += length;
    Ok((tag, body))
}

fn read_integer(body: &[u8]) -> Result<i64, String> {
    if body.is_empty() || body.len() > 8 {
        return Err(format!("An INTEGER of {} bytes is not readable here", body.len()));
    }
    let mut value: i64 = if body[0] & 0x80 != 0 { -1 } else { 0 };
    for byte in body {
        value = (value << 8) | *byte as i64;
    }
    Ok(value)
}

/// Unsigned, for the SMI types that are unsigned on the wire but may arrive
/// with the top bit set -- a Counter32 above 2^31 read as a signed INTEGER is a
/// negative octet count, which is how a busy port reads as broken.
fn read_unsigned(body: &[u8]) -> Result<u64, String> {
    if body.len() > 9 {
        return Err(format!("An unsigned of {} bytes is not readable here", body.len()));
    }
    let mut value: u64 = 0;
    for byte in body {
        value = (value << 8) | *byte as u64;
    }
    Ok(value)
}

fn read_oid(body: &[u8]) -> Result<Oid, String> {
    if body.is_empty() {
        return Err("An empty OID".to_string());
    }
    let mut arcs = Vec::new();
    arcs.push(body[0] as u32 / 40);
    arcs.push(body[0] as u32 % 40);

    let mut accumulator: u32 = 0;
    let mut pending = false;
    for byte in &body[1..] {
        accumulator = accumulator
            .checked_mul(128)
            .and_then(|v| v.checked_add((*byte & 0x7F) as u32))
            .ok_or("An OID arc overflows 32 bits")?;
        pending = true;
        if byte & 0x80 == 0 {
            arcs.push(accumulator);
            accumulator = 0;
            pending = false;
        }
    }
    if pending {
        return Err("An OID ends mid-arc".to_string());
    }
    Ok(arcs)
}

fn read_value(tag: u8, body: &[u8]) -> Result<Value, String> {
    Ok(match tag {
        TAG_INTEGER => Value::Int(read_integer(body)?),
        TAG_OCTET_STRING | TAG_OPAQUE => Value::Bytes(body.to_vec()),
        TAG_NULL => Value::Null,
        TAG_OID => Value::Oid(read_oid(body)?),
        TAG_IP_ADDRESS if body.len() == 4 => Value::Ip([body[0], body[1], body[2], body[3]]),
        TAG_COUNTER32 => Value::Counter32(read_unsigned(body)? as u32),
        TAG_GAUGE32 => Value::Gauge32(read_unsigned(body)? as u32),
        TAG_TIMETICKS => Value::TimeTicks(read_unsigned(body)? as u32),
        TAG_COUNTER64 => Value::Counter64(read_unsigned(body)?),
        TAG_NO_SUCH_OBJECT => Value::NoSuchObject,
        TAG_NO_SUCH_INSTANCE => Value::NoSuchInstance,
        TAG_END_OF_MIB_VIEW => Value::EndOfMibView,
        other => Value::Unknown(other, body.to_vec()),
    })
}

/// The first varbind of a Response, or `None` when the reply answers a request
/// this session has already given up on.
///
/// THE COMMUNITY IN THE REPLY IS NOT CHECKED, deliberately. It is not a
/// credential in v2c -- anyone who can see the request can echo it -- so
/// checking it would buy nothing and would drop the replies of the several
/// agents that echo a request's community differently from how they were asked.
/// The request-id is what pairs a reply with its question, and the kernel's
/// `connect` is what limits the sender.
fn decode_response(datagram: &[u8], expect_id: i32) -> Result<Option<Binding>, String> {
    let mut position = 0usize;
    let (tag, message) = read_tlv(datagram, &mut position)?;
    if tag != TAG_SEQUENCE {
        return Err(format!("An SNMP message must be a SEQUENCE, not 0x{tag:02X}"));
    }

    let mut inner = 0usize;
    let (_, version) = read_tlv(message, &mut inner)?;
    let version = read_integer(version)?;
    if version != 1 && version != 0 {
        return Err(format!("SNMP version {version} is not spoken here"));
    }
    let (_, _community) = read_tlv(message, &mut inner)?;

    let (pdu_tag, pdu) = read_tlv(message, &mut inner)?;
    if pdu_tag != PDU_RESPONSE {
        return Err(format!("Expected a Response PDU, got 0x{pdu_tag:02X}"));
    }

    let mut at = 0usize;
    let (_, id) = read_tlv(pdu, &mut at)?;
    if read_integer(id)? != expect_id as i64 {
        return Ok(None);
    }
    let (_, status) = read_tlv(pdu, &mut at)?;
    let status = read_integer(status)?;
    let (_, index) = read_tlv(pdu, &mut at)?;
    let index = read_integer(index)?;
    if status != 0 {
        return Err(format!(
            "The agent refused the request: {} (error-status {status}, index {index})",
            error_status_name(status)
        ));
    }

    let (bindings_tag, bindings) = read_tlv(pdu, &mut at)?;
    if bindings_tag != TAG_SEQUENCE {
        return Err("The variable-bindings field is not a SEQUENCE".to_string());
    }

    let mut walker = 0usize;
    let (binding_tag, binding) = read_tlv(bindings, &mut walker)?;
    if binding_tag != TAG_SEQUENCE {
        return Err("A variable binding is not a SEQUENCE".to_string());
    }

    let mut field = 0usize;
    let (name_tag, name) = read_tlv(binding, &mut field)?;
    if name_tag != TAG_OID {
        return Err("A variable binding does not begin with an OID".to_string());
    }
    let (value_tag, value) = read_tlv(binding, &mut field)?;

    Ok(Some(Binding {
        oid: read_oid(name)?,
        value: read_value(value_tag, value)?,
    }))
}

/// RFC 3416's error-status vocabulary, so a refusal names itself. `noSuchName`
/// in particular is the v1 spelling of "you asked for something I do not have",
/// and a switch that answers a v2c request with it is telling you its agent is
/// older than its firmware version suggests.
fn error_status_name(status: i64) -> &'static str {
    match status {
        1 => "tooBig",
        2 => "noSuchName",
        3 => "badValue",
        4 => "readOnly",
        5 => "genErr",
        6 => "noAccess",
        7 => "wrongType",
        16 => "authorizationError",
        _ => "an unnamed error",
    }
}

// ── Presentation ───────────────────────────────────────────────────────────

/// `1.3.6.1.2.1.1.1.0`. The dotted form, for a payload, a log line or a CLI.
pub fn oid_to_dotted(oid: &[u32]) -> String {
    oid.iter().map(|arc| arc.to_string()).collect::<Vec<_>>().join(".")
}

/// The dotted form back to arcs, for a `--oid` on argv. A leading dot is
/// accepted because half the world writes one.
pub fn oid_from_dotted(text: &str) -> Result<Oid, String> {
    let trimmed = text.trim().trim_start_matches('.');
    if trimmed.is_empty() {
        return Err("An empty OID".to_string());
    }
    trimmed
        .split('.')
        .map(|arc| arc.parse::<u32>().map_err(|_| format!("`{arc}` is not an OID arc")))
        .collect()
}

/// `00:11:22:33:44:55`. Upper case, because that is how the switch's own web UI
/// and `switches.json` both write a MAC.
pub fn hex_colons(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(":")
}

/// The bytes as text when they plainly are text.
///
/// `is_ascii_graphic` plus space rather than `from_utf8`: a six-byte MAC is
/// occasionally valid UTF-8 by accident, and rendering one as a string of
/// control characters is how a MAC ends up in a payload as unquotable garbage.
/// A `sysDescr` with a trailing newline -- several vendors ship one -- is
/// trimmed rather than rejected.
pub fn printable(bytes: &[u8]) -> Option<String> {
    if bytes.is_empty() {
        return Some(String::new());
    }
    let ok = bytes
        .iter()
        .all(|b| b.is_ascii_graphic() || *b == b' ' || *b == b'\n' || *b == b'\r' || *b == b'\t');
    if !ok {
        return None;
    }
    Some(String::from_utf8_lossy(bytes).trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The one encoding everybody gets wrong first: 1.3 share a byte as 43.
    #[test]
    fn the_first_two_arcs_share_a_byte() {
        assert_eq!(encode_oid(&[1, 3, 6, 1]), vec![0x2B, 0x06, 0x01]);
        assert_eq!(read_oid(&[0x2B, 0x06, 0x01]).unwrap(), vec![1, 3, 6, 1]);
    }

    /// An arc above 127 needs continuation bits. `ifXTable` lives under
    /// 1.3.6.1.2.1.31, and enterprise OIDs run to five digits.
    #[test]
    fn a_large_arc_survives_the_round_trip() {
        for oid in [
            vec![1u32, 3, 6, 1, 2, 1, 31, 1, 1, 1, 1],
            vec![1, 3, 6, 1, 4, 1, 20545, 1, 2, 3],
            vec![1, 3, 6, 1, 2, 1, 2, 2, 1, 10, 4294967295],
        ] {
            assert_eq!(read_oid(&encode_oid(&oid)).unwrap(), oid, "{oid:?}");
        }
    }

    /// A positive value whose top bit is set keeps its leading zero, or it is a
    /// negative number. This is the check that stops request-id 200 from
    /// arriving as -56 and never matching a reply.
    #[test]
    fn an_integer_is_minimal_but_still_signed() {
        assert_eq!(encode_integer(0), vec![0x00]);
        assert_eq!(encode_integer(127), vec![0x7F]);
        assert_eq!(encode_integer(128), vec![0x00, 0x80]);
        assert_eq!(encode_integer(-1), vec![0xFF]);
        assert_eq!(encode_integer(-129), vec![0xFF, 0x7F]);
        for value in [0i64, 1, 127, 128, 255, 65535, -1, -128, -129, i32::MAX as i64] {
            assert_eq!(read_integer(&encode_integer(value)).unwrap(), value, "{value}");
        }
    }

    /// A body of 200 bytes must state its length in long form, or the first
    /// byte of the body is read as a tag.
    #[test]
    fn a_long_body_gets_a_long_form_length() {
        let mut out = Vec::new();
        encode_tlv(&mut out, TAG_OCTET_STRING, &vec![0x41u8; 200]);
        assert_eq!(&out[..3], &[TAG_OCTET_STRING, 0x81, 200]);
        let mut position = 0;
        let (tag, body) = read_tlv(&out, &mut position).unwrap();
        assert_eq!(tag, TAG_OCTET_STRING);
        assert_eq!(body.len(), 200);
    }

    /// The request this crate actually puts on the wire, byte for byte: a
    /// GetRequest for sysDescr.0 with community `public`. Written out rather
    /// than compared to our own encoder, so a change to the encoder that breaks
    /// the wire format fails here instead of agreeing with itself.
    #[test]
    fn a_get_request_is_the_bytes_a_switch_expects() {
        let datagram = encode_request(PDU_GET, b"public", 1, &[1, 3, 6, 1, 2, 1, 1, 1, 0]);
        assert_eq!(
            datagram,
            vec![
                0x30, 0x26, // SEQUENCE, 38 bytes
                0x02, 0x01, 0x01, // version 1 == SNMPv2c
                0x04, 0x06, b'p', b'u', b'b', b'l', b'i', b'c', // community
                0xA0, 0x19, // GetRequest, 25 bytes
                0x02, 0x01, 0x01, // request-id 1
                0x02, 0x01, 0x00, // error-status
                0x02, 0x01, 0x00, // error-index
                0x30, 0x0E, // variable-bindings
                0x30, 0x0C, // one binding
                0x06, 0x08, 0x2B, 0x06, 0x01, 0x02, 0x01, 0x01, 0x01, 0x00, // sysDescr.0
                0x05, 0x00, // NULL
            ]
        );
    }

    /// A hand-built Response, decoded. `0x41` is Counter32 -- the tag a decoder
    /// that only knows the universal types reports as unparseable.
    #[test]
    fn a_response_decodes_to_its_varbind() {
        let datagram = vec![
            0x30, 0x2A, 0x02, 0x01, 0x01, 0x04, 0x06, b'p', b'u', b'b', b'l', b'i', b'c', 0xA2,
            0x1D, 0x02, 0x01, 0x07, 0x02, 0x01, 0x00, 0x02, 0x01, 0x00, 0x30, 0x12, 0x30, 0x10,
            0x06, 0x0A, 0x2B, 0x06, 0x01, 0x02, 0x01, 0x02, 0x02, 0x01, 0x0A, 0x02, // ifInOctets.2
            0x41, 0x02, 0x30, 0x39, // Counter32 12345
        ];
        let binding = decode_response(&datagram, 7).unwrap().unwrap();
        assert_eq!(binding.oid, vec![1, 3, 6, 1, 2, 1, 2, 2, 1, 10, 2]);
        assert_eq!(binding.value, Value::Counter32(12345));
        assert_eq!(binding.value.as_u64(), Some(12345));

        // A reply to a request we have stopped waiting for is not an error.
        assert_eq!(decode_response(&datagram, 8).unwrap(), None);
    }

    /// A refusal names itself rather than arriving as a parse failure.
    #[test]
    fn an_error_status_is_reported_by_name() {
        let datagram = vec![
            0x30, 0x1D, 0x02, 0x01, 0x01, 0x04, 0x06, b'p', b'u', b'b', b'l', b'i', b'c', 0xA2,
            0x10, 0x02, 0x01, 0x03, 0x02, 0x01, 0x02, 0x02, 0x01, 0x01, 0x30, 0x05, 0x30, 0x03,
            0x06, 0x01, 0x2B,
        ];
        let error = decode_response(&datagram, 3).unwrap_err();
        assert!(error.contains("noSuchName"), "{error}");
    }

    /// Every truncation must be an error and not a panic. A poller that dies on
    /// a short datagram stops reporting the whole switch.
    #[test]
    fn a_truncated_datagram_is_an_error_not_a_panic() {
        let whole = encode_request(PDU_GET, b"public", 1, &[1, 3, 6, 1, 2, 1, 1, 1, 0]);
        for cut in 1..whole.len() {
            let _ = decode_response(&whole[..cut], 1);
        }
        assert!(decode_response(&[], 1).is_err());
        assert!(decode_response(&[0x30, 0x7F, 0x01], 1).is_err());
    }

    /// A MAC is not text and a description is. The split is what keeps a
    /// payload readable.
    #[test]
    fn bytes_become_text_only_when_they_are_text() {
        assert_eq!(printable(b"TEG-240WS\n").as_deref(), Some("TEG-240WS"));
        assert_eq!(printable(&[0x00, 0x11, 0x22, 0x33, 0x44, 0x55]), None);
        assert_eq!(
            Value::Bytes(vec![0x00, 0x11, 0x22, 0x33, 0x44, 0x55]).to_json(),
            serde_json::json!({ "hex": "00:11:22:33:44:55" })
        );
        assert_eq!(
            Value::Bytes(b"Web Smart Gigabit Switch".to_vec()).to_json(),
            serde_json::json!("Web Smart Gigabit Switch")
        );
    }

    #[test]
    fn a_dotted_oid_round_trips_through_argv() {
        assert_eq!(oid_from_dotted(".1.3.6.1.2.1.1.5.0").unwrap(), vec![1, 3, 6, 1, 2, 1, 1, 5, 0]);
        assert_eq!(oid_to_dotted(&[1, 3, 6, 1]), "1.3.6.1");
        assert!(oid_from_dotted("1.3.six").is_err());
        assert!(oid_from_dotted("").is_err());
    }

    /// The three v2c exceptions carry no data, and a table builder must be able
    /// to tell that without inspecting a tag.
    #[test]
    fn the_exceptions_are_recognisable() {
        assert!(Value::EndOfMibView.is_exception());
        assert!(Value::NoSuchObject.is_exception());
        assert!(Value::NoSuchInstance.is_exception());
        assert!(!Value::Counter32(0).is_exception());
        assert_eq!(read_value(TAG_END_OF_MIB_VIEW, &[]).unwrap(), Value::EndOfMibView);
    }
}
