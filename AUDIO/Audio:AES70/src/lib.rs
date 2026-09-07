// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! AES70 / OCA frame parsing over OCP.1.
//!
//! ONE lint is allowed crate-wide and it is not this crate's code:
//! `unsafe_op_in_unsafe_fn` fires inside pyo3's `#[pymethods]` expansion in
//! `ocp1`. The six-lint blanket this replaced also silenced
//! `dead_code`, `unused_imports`, `unused_mut`, `unused_variables` and
//! `non_snake_case` for the whole crate, which hid an unused import and four
//! elided lifetimes -- exactly what the compiler is best at reporting.
#![allow(unsafe_op_in_unsafe_fn)]
use nom::{
    bytes::complete::take,
    multi::count,
    number::complete::{be_u16, be_u32},
    IResult,
};
use serde_json::{json, Value};
use tokio::net::TcpStream;
use tokio::io::AsyncReadExt;
use tokio::sync::mpsc;

#[derive(Debug, Clone)]
pub struct Aes70Event {
    pub address: String,
    pub value: Value,
}

pub struct Aes70Agent {
    pub target_ip: String,
    pub target_port: u16,
}

impl Aes70Agent {
    pub fn new(target_ip: String, target_port: u16) -> Self {
        Self {
            target_ip,
            target_port,
        }
    }

    /// Connects to an AES70 Device and reads OCP.1 packets.
    pub async fn start(&self, tx: mpsc::Sender<Aes70Event>) -> std::io::Result<()> {
        let addr = format!("{}:{}", self.target_ip, self.target_port);
        println!("🔊 [AES70 AGENT] Attempting TCP connection to {}", addr);

        let mut stream = TcpStream::connect(&addr).await?;
        println!("🔊 [AES70 AGENT] Connected to {}", addr);

        let mut buf = vec![0u8; 65535];
        loop {
            match stream.read(&mut buf).await {
                Ok(0) => {
                    println!("🔊❌ [AES70 AGENT] Connection closed by remote host");
                    break;
                }
                Ok(size) => {
                    let data = &buf[..size];
                    match parse_pdu(data) {
                        Ok((_, pdu)) => {
                            for message in pdu.messages {
                                let _ = tx.send(event_for(&message)).await;
                            }
                        }
                        Err(e) => {
                            eprintln!("🔊⚙️❌ [AES70 AGENT] Failed to parse OCP.1 PDU: {:?}", e);
                        }
                    }
                }
                Err(e) => {
                    eprintln!("🔊⚙️❌ [AES70 AGENT] TCP Read error: {:?}", e);
                    break;
                }
            }
        }
        Ok(())
    }
}

/// One parsed OCA message as the single thing this crate puts on the bus.
///
/// A free function rather than a closure inside `start`, because the address
/// string IS this crate's wire contract -- `ONO/<target>/Method/<method>` is
/// what a subscriber matches on -- and a contract reachable only through a TCP
/// connection to a real device is a contract nothing can assert.
fn event_for(message: &OcaMessage<'_>) -> Aes70Event {
    Aes70Event {
        address: format!("ONO/{}/Method/{}", message.target_ono, message.method_id),
        value: json!({
            "handle": message.handle,
            "parameters_len": message.parameters.len()
        }),
    }
}

// OCP.1 Parser Definitions.
//
// `version`, `size` and `message_count` are parsed and never read. They are
// not dead: OCP.1 puts them on the wire ahead of the message array, so the
// parser must consume them to reach it, and holding them is what lets a
// malformed frame be reported rather than silently truncated.
#[allow(dead_code)]
struct OcaPdu<'a> {
    version: u16,
    size: u32,
    message_count: u16,
    messages: Vec<OcaMessage<'a>>,
}

// `size` is consumed for the same reason as OcaPdu's -- it delimits the
// parameter block this struct borrows.
#[allow(dead_code)]
struct OcaMessage<'a> {
    size: u32,
    handle: u32,
    target_ono: u32,
    method_id: u32,
    parameters: &'a [u8],
}

// Inline comment: Logic for parse_message
fn parse_message(input: &[u8]) -> IResult<&[u8], OcaMessage<'_>> {
    let (input, size) = be_u32(input)?;
    let (input, handle) = be_u32(input)?;
    let (input, target_ono) = be_u32(input)?;
    let (input, method_id) = be_u32(input)?;

    let param_size = if size > 16 { size - 16 } else { 0 };
    let (input, parameters) = take(param_size)(input)?;

    Ok((
        input,
        OcaMessage {
            size,
            handle,
            target_ono,
            method_id,
            parameters,
        },
    ))
}

// Inline comment: Logic for parse_pdu
fn parse_pdu(input: &[u8]) -> IResult<&[u8], OcaPdu<'_>> {
    let (input, version) = be_u16(input)?;
    let (input, size) = be_u32(input)?;
    let (input, message_count) = be_u16(input)?;

    let (input, messages) = count(parse_message, message_count as usize)(input)?;

    Ok((
        input,
        OcaPdu {
            version,
            size,
            message_count,
            messages,
        },
    ))
}

#[cfg(feature = "python")]
pub mod ocp1;

#[cfg(test)]
mod tests {
    //! The first tests this crate has ever had, and they PIN what the parser
    //! does rather than certify that it is right.
    //!
    //! ⚠️ THE HEADER LAYOUT BELOW HAS NEVER BEEN CHECKED AGAINST A DEVICE.
    //! `parse_pdu` consumes 8 bytes of header — `u16` version, `u32` size,
    //! `u16` message count — and AES70-3's OCP.1 message header is 10: a
    //! 1-byte SyncVal (`0x3B`) in front and a 1-byte PduType between the size
    //! and the count. If that reading is right, this parser is offset by two
    //! bytes against every real frame and no test written from the source can
    //! discover it. That is the failure PLAN-258.01 names — *a parser written
    //! from a struct definition rather than from a captured message is a guess
    //! with good sources* — and correcting it without a capture would only
    //! replace one guess with another.
    //!
    //! So these tests are the floor, not the ceiling: they fix the crate's
    //! current behaviour so that the day someone puts a real OCA device on the
    //! bench, the disagreement shows up as a diff instead of as silence.

    use super::*;

    /// An OCP.1 message: `size`, `handle`, `target_ono`, `method_id`, params.
    fn message(handle: u32, ono: u32, method: u32, parameters: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&(16u32 + parameters.len() as u32).to_be_bytes());
        out.extend_from_slice(&handle.to_be_bytes());
        out.extend_from_slice(&ono.to_be_bytes());
        out.extend_from_slice(&method.to_be_bytes());
        out.extend_from_slice(parameters);
        out
    }

    /// A PDU as this parser reads one: version, size, count, then the messages.
    fn pdu(version: u16, messages: &[Vec<u8>]) -> Vec<u8> {
        let body: Vec<u8> = messages.concat();
        let mut out = Vec::new();
        out.extend_from_slice(&version.to_be_bytes());
        out.extend_from_slice(&(8u32 + body.len() as u32).to_be_bytes());
        out.extend_from_slice(&(messages.len() as u16).to_be_bytes());
        out.extend_from_slice(&body);
        out
    }

    #[test]
    fn one_message_round_trips_out_of_a_frame() {
        let frame = pdu(1, &[message(0x1122_3344, 0x0A, 0x0004_0005, &[0xDE, 0xAD, 0xBE, 0xEF])]);
        let (rest, parsed) = parse_pdu(&frame).expect("a well-formed frame parses");

        assert!(rest.is_empty(), "the whole frame is consumed");
        assert_eq!(parsed.version, 1);
        assert_eq!(parsed.message_count, 1);
        assert_eq!(parsed.size as usize, frame.len());
        assert_eq!(parsed.messages.len(), 1);

        let m = &parsed.messages[0];
        assert_eq!(m.handle, 0x1122_3344);
        assert_eq!(m.target_ono, 0x0A);
        assert_eq!(m.method_id, 0x0004_0005);
        assert_eq!(m.parameters, &[0xDE, 0xAD, 0xBE, 0xEF]);
    }

    #[test]
    fn the_address_on_the_bus_is_built_from_the_object_and_the_method() {
        let frame = pdu(1, &[message(7, 4097, 66, &[0x01])]);
        let (_, parsed) = parse_pdu(&frame).unwrap();
        let event = event_for(&parsed.messages[0]);

        // This string is the crate's wire contract; a subscriber matches on it.
        assert_eq!(event.address, "ONO/4097/Method/66");
        assert_eq!(event.value["handle"], 7);
        assert_eq!(event.value["parameters_len"], 1);
    }

    #[test]
    fn several_messages_in_one_frame_stay_in_order_and_keep_their_own_parameters() {
        let frame = pdu(
            1,
            &[
                message(1, 10, 100, &[]),
                message(2, 20, 200, &[0xAA]),
                message(3, 30, 300, &[0xBB, 0xCC, 0xDD]),
            ],
        );
        let (rest, parsed) = parse_pdu(&frame).unwrap();

        assert!(rest.is_empty());
        assert_eq!(parsed.messages.len(), 3);
        let widths: Vec<usize> = parsed.messages.iter().map(|m| m.parameters.len()).collect();
        assert_eq!(widths, vec![0, 1, 3]);
        let handles: Vec<u32> = parsed.messages.iter().map(|m| m.handle).collect();
        assert_eq!(handles, vec![1, 2, 3]);
    }

    #[test]
    fn a_message_whose_size_is_the_header_alone_carries_no_parameters() {
        // `size <= 16` is the branch that would underflow if it were subtracted
        // blind; a device that sends 0 must not panic the agent.
        let mut body = 0u32.to_be_bytes().to_vec(); // size = 0, not 16
        body.extend_from_slice(&1u32.to_be_bytes());
        body.extend_from_slice(&2u32.to_be_bytes());
        body.extend_from_slice(&3u32.to_be_bytes());
        let frame = pdu(1, &[body]);

        let (_, parsed) = parse_pdu(&frame).expect("a zero size is clamped, not subtracted");
        assert!(parsed.messages[0].parameters.is_empty());
    }

    #[test]
    fn a_truncated_frame_is_an_error_and_not_a_short_read() {
        let frame = pdu(1, &[message(1, 2, 3, &[0x01, 0x02, 0x03, 0x04])]);
        for cut in [1usize, 4, 7, 9, 15, frame.len() - 1] {
            assert!(
                parse_pdu(&frame[..cut]).is_err(),
                "{cut} bytes of a {}-byte frame parsed as if it were whole",
                frame.len()
            );
        }
    }

    #[test]
    fn a_count_larger_than_the_frame_fails_rather_than_returning_what_fitted() {
        // The header claims three messages and the frame carries one. A parser
        // that returned the one it found would hand a partial reading upward as
        // though it were the whole PDU.
        let one = message(1, 2, 3, &[]);
        let mut frame = Vec::new();
        frame.extend_from_slice(&1u16.to_be_bytes());
        frame.extend_from_slice(&(8u32 + one.len() as u32).to_be_bytes());
        frame.extend_from_slice(&3u16.to_be_bytes());
        frame.extend_from_slice(&one);

        assert!(parse_pdu(&frame).is_err());
    }

    #[test]
    fn an_empty_frame_is_an_error() {
        assert!(parse_pdu(&[]).is_err());
    }

    /// The layout this parser implements, written down so the discrepancy the
    /// module note describes is a checkable claim rather than a memory.
    #[test]
    fn the_header_this_parser_reads_is_eight_bytes_and_is_unverified() {
        let frame = pdu(2, &[message(0, 0, 0, &[])]);
        let (_, parsed) = parse_pdu(&frame).unwrap();
        assert_eq!(parsed.version, 2, "version is the FIRST two bytes — no SyncVal ahead of it");
        assert_eq!(&frame[0..2], &2u16.to_be_bytes(), "and nothing precedes it on the wire");
        assert_eq!(parsed.message_count, 1, "the count sits at byte 6 — no PduType ahead of it");
    }
}

/// This crate's own self test — what it can prove about itself with nothing
/// plugged in. Reached from the bus through `outgoing/selftest_run`; see
/// `apkaudio_contracts::self_test` for the two inputs and the withdrawal the
/// first of them performs. PLAN-459.01.
pub mod self_test;
