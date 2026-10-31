// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! A model's capability domain, stamped onto every `komand_domain` widget.
//!
//! Carved out of `panel_template.rs` under PLAN-3383.01 — a pure move.

use serde_json::{Map, Value};

use super::units::unit_ratio;

/// Resolve `"komand_domain": "volt"` against the model's capability sheet.
///
/// The template names the quantity; the model supplies units and limits. A
/// template cannot hardcode them and stay one template — this bench runs four
/// module models spanning 8V/16A to 60V/2.5A off the same panel.
pub(crate) fn apply_domains(node: &mut Value, caps: &Value) -> usize {
    let mut resolved = 0;
    match node {
        Value::Object(map) => {
            if let Some(Value::String(key)) = map.get("komand_domain").cloned() {
                match caps.get("domains").and_then(|d| d.get(&key)) {
                    Some(Value::Object(spec)) => {
                        let entry = map
                            .entry("domain".to_string())
                            .or_insert_with(|| Value::Object(Map::new()));
                        if let Value::Object(existing) = entry {
                            // The model declares the limit in the INSTRUMENT's
                            // units; the widget displays in its own. Copying the
                            // numbers across verbatim clamped a MHz fader to
                            // 3000000000 — the right limit, three orders of
                            // magnitude wrong. Scale into the widget's units and
                            // leave its `units` alone; only fall back to the
                            // model's unit when the widget declares none.
                            let widget_unit = existing
                                .get("units")
                                .and_then(|u| u.as_str())
                                .map(|u| u.to_string());
                            let spec_unit = spec.get("units").and_then(|u| u.as_str()).map(|u| u.to_string());
                            let factor = match (&spec_unit, &widget_unit) {
                                (Some(f), Some(t)) => unit_ratio(f, t),
                                _ => None,
                            };
                            for (k, v) in spec {
                                if k == "units" && widget_unit.is_some() {
                                    continue;
                                }
                                let scaled = match (factor, v.as_f64()) {
                                    (Some(r), Some(n)) if k == "min" || k == "max" => {
                                        // Round to 12 significant figures: 100000 Hz / 1e6
                                        // is 0.09999999999999999 in binary floating point,
                                        // and a limit renders on screen.
                                        let scaled = n * r;
                                        let scaled = format!("{scaled:.12e}")
                                            .parse::<f64>()
                                            .unwrap_or(scaled);
                                        serde_json::Number::from_f64(scaled)
                                            .map(Value::Number)
                                            .unwrap_or_else(|| v.clone())
                                    }
                                    _ => v.clone(),
                                };
                                existing.insert(k.clone(), scaled);
                            }
                        }
                        resolved += 1;
                    }
                    // Silence here would look identical to a clamped widget.
                    _ => println!(
                        "[instrument-gui] no '{key}' domain for model {} — widget left unclamped",
                        caps.get("model").and_then(|m| m.as_str()).unwrap_or("?")
                    ),
                }
            }
            for (_, v) in map.iter_mut() {
                resolved += apply_domains(v, caps);
            }
        }
        Value::Array(items) => {
            for item in items {
                resolved += apply_domains(item, caps);
            }
        }
        _ => {}
    }
    resolved
}
