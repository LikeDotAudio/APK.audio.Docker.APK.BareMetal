// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! `${name}` expansion — in values and in key names.
//!
//! Carved out of `panel_template.rs` under PLAN-3383.01 — a pure move.

use regex::Regex;
use serde_json::{Map, Value};
use std::collections::BTreeMap;

/// `${name}`, and deliberately not `<name>`: panel templates carry SCPI
/// fragments (`"command_value": "VOLT <value>"`) and KOMAND's own command tables
/// use `<chan>`, `<n>`, `<slot>`. Two substitution passes run over this data —
/// this one at build time, KOMAND's at send time — and giving them the same
/// delimiter is how a slot number ends up where a voltage belongs.
pub(crate) fn token_re() -> &'static Regex {
    static RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\$\{(\w+)\}").unwrap())
}

/// Replace `${...}` through a copied template — in values AND in key names.
///
/// Key names matter as much as values: a panel's identity in the frontend tree
/// is its top-level key, so eight copies of one module template all named
/// `Power_Module_1` would be eight panels claiming to be the same panel. That
/// single differing line is the only thing the eight hand-maintained module
/// files ever encoded.
pub(crate) fn substitute(node: &Value, tokens: &BTreeMap<String, String>) -> Value {
    match node {
        Value::Object(map) => {
            let mut out = Map::new();
            for (k, v) in map {
                out.insert(expand_tokens(k, tokens), substitute(v, tokens));
            }
            Value::Object(out)
        }
        Value::Array(items) => Value::Array(items.iter().map(|v| substitute(v, tokens)).collect()),
        Value::String(s) => Value::String(expand_tokens(s, tokens)),
        other => other.clone(),
    }
}

/// One string's `${...}`, filled from `tokens`. An unknown token is left as
/// written, so a pass that does not know `n` yet hands `${n}` on intact to the
/// pass that does — which is what lets a channel strip survive `prepare` and be
/// repeated afterwards.
pub(crate) fn expand_tokens(s: &str, tokens: &BTreeMap<String, String>) -> String {
    token_re()
        .replace_all(s, |c: &regex::Captures| {
            tokens.get(&c[1]).cloned().unwrap_or_else(|| c[0].to_string())
        })
        .into_owned()
}

#[cfg(test)]
#[path = "tokens_tests.rs"]
mod tokens_tests;
