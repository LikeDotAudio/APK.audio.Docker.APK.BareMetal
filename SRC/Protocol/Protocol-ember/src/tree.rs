// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
// oaComEmber/Methods/oaEmberTree_rs/mod.rs
// Author: Anthony Peter Kuzub (via Gemini)
// Version: 20260413.1400.1
//
// Description: Native Ember+ tree parser and manager. Handles 
// hierarchical data structures and parameter synchronization 
// for broadcast control networks.

#[cfg(feature = "python")]
use pyo3::prelude::*;
#[cfg(feature = "python")]
use pyo3::types::{PyDict, PyBytes, PyList};
use nom::{
    IResult,
    bytes::complete::take,
    number::complete::u8,
    error::Error,
};

#[cfg(feature = "python")]
#[pyclass]
struct EmberParser;

#[cfg(feature = "python")]
#[pymethods]
impl EmberParser {
    #[new]
    fn new() -> Self {
        EmberParser
    }

    fn parse_ber_payload<'py>(&self, py: Python<'py>, data: &'py [u8]) -> PyResult<Option<Bound<'py, PyDict>>> {
        match parse_ber_tlv(data) {
            Ok((_, tlv)) => {
                let dict = tlv.to_py_dict(py)?;
                Ok(Some(dict))
            }
            Err(_) => Ok(None),
        }
    }
}

// The tag, the constructed flag and the class are on the wire and are parsed
// out of it; today the only reader of the three is `to_py_dict`, so a build
// without the `python` feature sees them as dead. They are not removable --
// dropping a field from a TLV header would change what the walker parses --
// so the lint is answered where it fires rather than crate-wide. PLAN-645.01.
#[cfg_attr(not(feature = "python"), allow(dead_code))]
#[derive(Debug)]
struct BerTlv<'a> {
    tag: u32,
    is_constructed: bool,
    class: u8,
    value: BerValue<'a>,
}

#[cfg_attr(not(feature = "python"), allow(dead_code))]
#[derive(Debug)]
enum BerValue<'a> {
    Primitive(&'a [u8]),
    Constructed(Vec<BerTlv<'a>>),
}

#[cfg(feature = "python")]
impl<'a> BerTlv<'a> {
    fn to_py_dict<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let dict = PyDict::new_bound(py);
        dict.set_item("tag", self.tag)?;
        dict.set_item("is_constructed", self.is_constructed)?;
        dict.set_item("class", self.class)?;
        
        match &self.value {
            BerValue::Primitive(p) => {
                dict.set_item("value", PyBytes::new_bound(py, p))?;
            }
            BerValue::Constructed(c) => {
                let list = PyList::empty_bound(py);
                for item in c {
                    list.append(item.to_py_dict(py)?)?;
                }
                dict.set_item("value", list)?;
            }
        }
        Ok(dict)
    }
}

// Inline comment: Logic for parse_tag
fn parse_tag(input: &[u8]) -> IResult<&[u8], (u32, bool, u8)> {
    let (input, first_byte) = u8(input)?;
    let class = (first_byte & 0xC0) >> 6;
    let is_constructed = (first_byte & 0x20) != 0;
    let mut tag = (first_byte & 0x1F) as u32;

    if tag == 0x1F {
        // High-tag-number form
        let mut input = input;
        tag = 0;
        loop {
            let (next_input, byte) = u8(input)?;
            input = next_input;
            tag = (tag << 7) | (byte & 0x7F) as u32;
            if (byte & 0x80) == 0 {
                break;
            }
        }
        Ok((input, (tag, is_constructed, class)))
    } else {
        Ok((input, (tag, is_constructed, class)))
    }
}

// Inline comment: Logic for parse_length
fn parse_length(input: &[u8]) -> IResult<&[u8], usize> {
    let (input, first_byte) = u8(input)?;
    if first_byte == 0x80 {
        // Indefinite length - not fully supported here for simplicity
        return Err(nom::Err::Error(Error::new(input, nom::error::ErrorKind::Tag)));
    }
    
    if (first_byte & 0x80) == 0 {
        // Short form
        Ok((input, first_byte as usize))
    } else {
        // Long form
        let n_bytes = (first_byte & 0x7F) as usize;
        let (input, length_bytes) = take(n_bytes)(input)?;
        let mut length = 0usize;
        for &b in length_bytes {
            length = (length << 8) | (b as usize);
        }
        Ok((input, length))
    }
}

// Inline comment: Logic for parse_ber_tlv
fn parse_ber_tlv(input: &[u8]) -> IResult<&[u8], BerTlv<'_>> {
    let (input, (tag, is_constructed, class)) = parse_tag(input)?;
    let (input, length) = parse_length(input)?;
    let (input, value_bytes) = take(length)(input)?;

    if is_constructed {
        let mut children = Vec::new();
        let mut remaining = value_bytes;
        while !remaining.is_empty() {
            let (next_remaining, child) = parse_ber_tlv(remaining)?;
            remaining = next_remaining;
            children.push(child);
        }
        Ok((input, BerTlv {
            tag,
            is_constructed,
            class,
            value: BerValue::Constructed(children),
        }))
    } else {
        Ok((input, BerTlv {
            tag,
            is_constructed,
            class,
            value: BerValue::Primitive(value_bytes),
        }))
    }
}

#[cfg(feature = "python")]
#[pymodule]
// Inline comment: Logic for oaembertree_rs
pub fn oaembertree_rs(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<EmberParser>()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    //! The first tests this crate has ever had. They PIN what this BER reader
    //! does rather than certify it against a Lawo device, and two of them pin
    //! a limit rather than a behaviour: an indefinite length is refused, and
    //! everything after the first top-level TLV is dropped. Both are states
    //! this crate is in today, written down so that changing either arrives
    //! here as a red test instead of as silence.

    use super::*;

    fn primitive(tlv: &BerTlv<'_>) -> Vec<u8> {
        match &tlv.value {
            BerValue::Primitive(bytes) => bytes.to_vec(),
            BerValue::Constructed(_) => panic!("expected a primitive, got a constructed TLV"),
        }
    }

    fn children<'a, 'b>(tlv: &'b BerTlv<'a>) -> &'b [BerTlv<'a>] {
        match &tlv.value {
            BerValue::Constructed(kids) => kids,
            BerValue::Primitive(_) => panic!("expected a constructed TLV, got a primitive"),
        }
    }

    #[test]
    fn a_primitive_tlv_gives_up_its_tag_class_and_bytes() {
        // 02 01 2A -- universal, primitive, tag 2 (INTEGER), one byte of value.
        let (rest, tlv) = parse_ber_tlv(&[0x02, 0x01, 0x2A]).expect("a well-formed TLV parses");

        assert!(rest.is_empty(), "the whole TLV is consumed");
        assert_eq!(tlv.tag, 2);
        assert_eq!(tlv.class, 0);
        assert!(!tlv.is_constructed);
        assert_eq!(primitive(&tlv), vec![0x2A]);
    }

    #[test]
    fn a_constructed_tlv_holds_its_children_in_the_order_they_arrived() {
        // 30 06 (SEQUENCE) { 02 01 01, 02 01 02 }
        let frame = [0x30, 0x06, 0x02, 0x01, 0x01, 0x02, 0x01, 0x02];
        let (rest, tlv) = parse_ber_tlv(&frame).unwrap();

        assert!(rest.is_empty());
        assert!(tlv.is_constructed);
        assert_eq!(tlv.tag, 0x10);
        let kids = children(&tlv);
        assert_eq!(kids.len(), 2);
        assert_eq!(primitive(&kids[0]), vec![0x01]);
        assert_eq!(primitive(&kids[1]), vec![0x02]);
    }

    #[test]
    fn the_high_tag_number_form_is_read_across_its_continuation_bytes() {
        // 5F 81 00 -- application class, low bits 0x1F, so the tag is the
        // 7-bit groups that follow: 0x81 continues, 0x00 ends -> 128. Ember+
        // addresses its glow types in the application class, so this branch is
        // the one a real tree actually takes.
        let (rest, tlv) = parse_ber_tlv(&[0x5F, 0x81, 0x00, 0x01, 0xFF]).unwrap();

        assert!(rest.is_empty());
        assert_eq!(tlv.tag, 128);
        assert_eq!(tlv.class, 1, "application class");
        assert!(!tlv.is_constructed);
        assert_eq!(primitive(&tlv), vec![0xFF]);
    }

    #[test]
    fn the_long_form_length_reads_its_bytes_big_endian() {
        assert_eq!(parse_length(&[0x02]).unwrap().1, 2, "short form is the byte itself");

        // 82 01 00 -> two length bytes, 0x0100 = 256.
        let body = vec![0xAB; 256];
        let mut frame = vec![0x04, 0x82, 0x01, 0x00];
        frame.extend_from_slice(&body);
        let (rest, tlv) = parse_ber_tlv(&frame).unwrap();

        assert!(rest.is_empty());
        assert_eq!(primitive(&tlv).len(), 256);
    }

    #[test]
    fn an_indefinite_length_is_refused_and_that_is_a_limit_not_a_decision() {
        // 0x80 is BER's indefinite length, terminated by an end-of-contents
        // octet pair. This reader rejects it outright -- `parse_length` says
        // "not fully supported here for simplicity" -- so a device that streams
        // its tree with indefinite lengths parses as nothing at all rather than
        // as a partial tree. Nothing has ever put a Lawo frame through this.
        assert!(parse_length(&[0x80, 0x02, 0x01, 0x01, 0x00, 0x00]).is_err());
        assert!(parse_ber_tlv(&[0x30, 0x80, 0x02, 0x01, 0x01, 0x00, 0x00]).is_err());
    }

    #[test]
    fn a_truncated_value_is_an_error_and_not_a_short_read() {
        // The length says four bytes and two arrived. A reader that returned
        // what fitted would hand a half-read parameter upward as though it
        // were whole.
        assert!(parse_ber_tlv(&[0x04, 0x04, 0xAA, 0xBB]).is_err());
        assert!(parse_ber_tlv(&[0x04]).is_err(), "a tag with no length");
        assert!(parse_ber_tlv(&[]).is_err(), "nothing at all");
    }

    #[test]
    fn everything_after_the_first_top_level_tlv_is_dropped() {
        // `parse_ber_tlv` hands the remainder back, and it is real: two TLVs in
        // one payload leave the second unread here.
        let frame = [0x02, 0x01, 0x01, 0x02, 0x01, 0x02];
        let (rest, first) = parse_ber_tlv(&frame).unwrap();

        assert_eq!(primitive(&first), vec![0x01]);
        assert_eq!(rest, &[0x02, 0x01, 0x02]);

        // And `EmberParser::parse_ber_payload` discards that remainder -- it
        // matches `Ok((_, tlv))`. So a payload carrying two root TLVs reaches
        // Python as one. Ember+ frames a tree as a single root, so this holds
        // today; it is written down because nothing else says it.
    }
}

/// Read one BER TLV, for `crate::self_test`.
///
/// Same door as `ocp1::self_test_parse`, and for the same reason: the walker is
/// otherwise reachable only through `#[pymethods]`, and a crate that can only
/// be tested with an interpreter attached cannot be tested by its supervisor.
pub(crate) fn self_test_tlv(bytes: &[u8]) -> Result<(), String> {
    match parse_ber_tlv(bytes) {
        Ok((rest, tlv)) => {
            if !rest.is_empty() {
                return Err(format!("{} trailing bytes after one TLV", rest.len()));
            }
            match tlv.value {
                BerValue::Primitive(value) if !value.is_empty() => Ok(()),
                BerValue::Primitive(_) => Err("the TLV carried no value".to_string()),
                BerValue::Constructed(_) => {
                    Err("a primitive tag was read as constructed".to_string())
                }
            }
        }
        Err(e) => Err(format!("{e:?}")),
    }
}
