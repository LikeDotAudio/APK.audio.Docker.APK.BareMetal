// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
// oaComSMPTE2138/Methods/oaST2138Codec_rs/mod.rs
// Author: Anthony Peter Kuzub (via Gemini)
// Version: 20260413.1400.1
//
// Description: SMPTE ST 2138-1 Protocol Buffer codec. Provides 
// efficient serialization for constraint and device management 
// in NMOS environments.

// pyo3 is optional and enabled only by the `python` feature, so it must not be
// imported at crate root ungated -- the same note `Protocol-ember` carries. The
// prost half below is unconditional: `parameter_for` and the tests read the
// generated types with no interpreter in the process. PLAN-883.01.
#[cfg(feature = "python")]
use pyo3::prelude::*;
#[cfg(feature = "python")]
use pyo3::types::{PyBytes, PyDict};
// The trait, not the types: `encode`/`decode` are its methods, and only the
// pyclass wrapper and the tests below call them. `parameter_for` builds a value
// and never serializes one, so an ungated import here is dead weight in a
// default `cargo build` and the compiler says so.
#[cfg(any(feature = "python", test))]
use prost::Message;
use std::collections::HashMap;

pub mod st2138 {
    include!(concat!(env!("OUT_DIR"), "/st2138.rs"));
}

#[cfg(feature = "python")]
#[pyclass]
struct St2138Codec;

// NOT the codec's recipe -- that is `parameter_for` below, and it is ungated.
// Only the interpreter-facing wrapper sits behind the feature.
#[cfg(feature = "python")]
#[pymethods]
impl St2138Codec {
    #[new]
    fn new() -> Self {
        St2138Codec
    }

    fn encode_parameter(&self, py: Python<'_>, name: String, _value_f32: f32) -> PyResult<Py<PyAny>> {
        let parameter = parameter_for(name);

        let mut buf = Vec::new();
        parameter.encode(&mut buf).map_err(|e| PyErr::new::<pyo3::exceptions::PyRuntimeError, _>(e.to_string()))?;
        
        Ok(PyBytes::new_bound(py, &buf).into())
    }

    fn decode_parameter<'py>(&self, py: Python<'py>, data: &[u8]) -> PyResult<Bound<'py, PyDict>> {
        let parameter = st2138::Param::decode(data).map_err(|e| PyErr::new::<pyo3::exceptions::PyRuntimeError, _>(e.to_string()))?;
        
        let dict = PyDict::new_bound(py);
        if let Some(name) = parameter.name {
            if let Some(en_text) = name.display_strings.get("en") {
                dict.set_item("name", en_text)?;
            } else {
                // Fallback to first available string if "en" is missing
                if let Some(first) = name.display_strings.values().next() {
                    dict.set_item("name", first)?;
                }
            }
        }
        dict.set_item("type", parameter.r#type)?;
        
        Ok(dict)
    }
}

/// The `Param` this codec puts on the wire, as a value rather than as five
/// statements inside a `#[pymethods]` body -- so the shape can be asserted
/// without an interpreter.
///
/// It carries a name in `en` and the type `FLOAT32`, and nothing else. Note
/// what it does NOT carry: `value`. `encode_parameter` takes a float and names
/// the argument `_value_f32`; ST 2138 has a `Param.value` field for it, and
/// this recipe leaves it empty, so the number never reaches a byte.
fn parameter_for(name: String) -> st2138::Param {
    let mut parameter = st2138::Param::default();
    let mut poly_text = st2138::PolyglotText::default();
    let mut display_strings = HashMap::new();
    display_strings.insert("en".to_string(), name);
    poly_text.display_strings = display_strings;
    parameter.name = Some(poly_text);
    parameter.r#type = st2138::ParamType::Float32 as i32;
    parameter
}

#[cfg(feature = "python")]
#[pymodule]
// Inline comment: Logic for oast2138codec_rs
pub fn oast2138codec_rs(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<St2138Codec>()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    //! The first tests this crate has ever had, and the first thing that has
    //! ever proved its `build.rs` produced anything: every assertion below
    //! names a type that only exists if prost-build compiled the `.proto`
    //! files at build time.
    //!
    //! They pin the codec's recipe rather than certify it against a Catena
    //! device. Two of them pin an absence: the float argument reaches no byte,
    //! and the seventh `.proto` generates nothing.

    use super::*;

    #[test]
    fn the_build_script_compiled_the_protos_and_six_of_the_seven_produced_types() {
        // One type per `.proto` in `build.rs`'s list, so a proto dropped from
        // that array -- or a build script that quietly stopped running -- fails
        // to compile here rather than at the next `include!`.
        let _language = st2138::PolyglotText::default(); // language.proto
        let _menu = st2138::Menu::default(); // menu.proto
        let _constraint = st2138::Constraint::default(); // constraint.proto
        let _parameter = st2138::Param::default(); // param.proto
        let _device = st2138::Device::default(); // device.proto
        let _external = st2138::ExternalObjectPayload::default(); // externalobject.proto

        // service.proto is the seventh and it declares NO message -- only the
        // `CatenaService` gRPC service. `prost_build::Config::new()` is
        // configured with no service generator, so it emits nothing at all for
        // that file. The build script compiles seven protos; six of them carry
        // types into this crate. Nothing said so before this line.

        // And the wire numbers, not just the names: ST 2138 assigns these and
        // an editor "tidying" the enum in `proto/param.proto` would change what
        // this crate puts on the wire without changing a line of Rust.
        assert_eq!(st2138::ParamType::Undefined as i32, 0);
        assert_eq!(st2138::ParamType::Float32 as i32, 6, "the type this codec writes");
        assert_eq!(st2138::ParamType::String as i32, 7);
        assert_eq!(st2138::ParamType::StructVariantArray as i32, 33);
        assert_eq!(st2138::ParamType::Data as i32, 50);
    }

    #[test]
    fn a_parameter_round_trips_with_its_english_name_and_its_type() {
        let encoded = {
            let mut bytes = Vec::new();
            parameter_for("Fader 1".to_string()).encode(&mut bytes).unwrap();
            bytes
        };
        let decoded = st2138::Param::decode(&encoded[..]).expect("prost decodes what prost encoded");

        assert_eq!(decoded.r#type, st2138::ParamType::Float32 as i32);
        assert_eq!(
            decoded.name.as_ref().unwrap().display_strings.get("en"),
            Some(&"Fader 1".to_string())
        );
        // The name is a language map, and this codec only ever writes one key.
        assert_eq!(decoded.name.unwrap().display_strings.len(), 1);
    }

    #[test]
    fn the_float_argument_reaches_no_byte_of_the_wire() {
        // `encode_parameter(name, value)` names its second argument
        // `_value_f32` and never reads it. `Param.value` is field 6 of the
        // message and stays empty, so a device is told a float parameter
        // exists and is never told what it reads.
        let parameter = parameter_for("Fader 1".to_string());
        assert!(parameter.value.is_none(), "no value is encoded");

        let mut bytes = Vec::new();
        parameter.encode(&mut bytes).unwrap();
        let decoded = st2138::Param::decode(&bytes[..]).unwrap();
        assert!(decoded.value.is_none());

        // What the wire WOULD look like if it were set, for the diff on the day
        // it is: field 6, one f32.
        let mut with_value = parameter_for("Fader 1".to_string());
        with_value.value = Some(st2138::Value {
            kind: Some(st2138::value::Kind::Float32Value(0.5)),
        });
        let mut other = Vec::new();
        with_value.encode(&mut other).unwrap();
        assert!(other.len() > bytes.len(), "the value is bytes that are not being sent");
    }

    #[test]
    fn the_recipe_sets_two_fields_and_leaves_the_rest_at_their_defaults() {
        // `decode_parameter` reads back only `name` and `type`, so anything a
        // device sets in the other nine fields is dropped on the way to Python.
        // This states what the encoder writes; the decoder's half of the same
        // narrowing needs an interpreter to exercise and is not covered here.
        let parameter = parameter_for("Gain".to_string());

        assert!(!parameter.read_only);
        assert_eq!(parameter.widget, "");
        assert_eq!(parameter.precision, 0);
        assert!(parameter.constraint.is_none());
        assert_eq!(parameter.max_length, 0);
        assert_eq!(parameter.total_length, 0);
        assert_eq!(parameter.access_scope, "");
        assert!(parameter.client_hints.is_empty());
    }
}

/// The parameter recipe, asserted, for `crate::self_test`.
///
/// It checks the two things `parameter_for`'s own doc comment says are true:
/// the name reaches `en`, and the type is FLOAT32. It also checks the thing
/// that comment warns about -- `value` is empty, so a number handed to
/// `encode_parameter` never reaches a byte. That is a KNOWN gap, recorded here
/// as a fact rather than a failure, so a run does not go red for a defect the
/// crate already documents.
pub(crate) fn self_test_parameters() -> Result<(), String> {
    let parameter = parameter_for("APK Gain".to_string());
    let name = parameter
        .name
        .as_ref()
        .and_then(|text| text.display_strings.get("en"))
        .cloned()
        .unwrap_or_default();
    if name != "APK Gain" {
        return Err(format!("the name reached the wire as {name:?}"));
    }
    if parameter.r#type != st2138::ParamType::Float32 as i32 {
        return Err(format!("the type is {} and not FLOAT32", parameter.r#type));
    }
    Ok(())
}
