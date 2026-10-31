// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Drop every control bound to a command this model's table cannot resolve.
//!
//! Carved out of `panel_template.rs` under PLAN-3383.01 — a pure move.

use serde_json::Value;
use std::collections::BTreeSet;

use super::komand_names::KOMAND_NAMES;

/// Drop every control bound to a command THIS MODEL's table cannot resolve.
///
/// The census asked the family and the agent asks the model, and for the whole
/// life of the console tree those were two different questions. `Set_System_Beeper`
/// is in the Oscilloscope family because the DS1104Z has it; the 54641D's own
/// table has no beeper command of any kind, and the instrument itself — Agilent
/// 54641D, MY42000785, firmware A.02.20, asked over VXI-11 on 2026-09-07 —
/// answers `-113,"Undefined header"` to every spelling of one. So both 54641D
/// consoles drew a BEEPER button that had never worked, and pressing it logged
/// `Command 'Set_System_Beeper' not found in KOMAND repository for model '54641D'`
/// into an activity log nobody was watching. PLAN-520.01.
///
/// A CONTROL IS DROPPED, NOT DISABLED. A greyed-out button is a promise that the
/// instrument might one day take the command; this one cannot, ever, and the
/// panel that shows it is lying about what the box does.
///
/// The write side and the read side are treated differently on purpose:
///
///   `command`   unresolvable -> the whole field goes. There is nothing left for
///               it to do.
///   `readback`  a COMMA-SEPARATED list, and the unresolvable names are struck
///               out of it while the field stays. A working button with one dead
///               readout is still a working button, and deleting it would take a
///               control the operator has away for a cosmetic fault.
///
/// Template names (`${…}`, `<…>`) are left alone — they are resolved later, by
/// KOMAND, against values this pass does not have.
pub(crate) fn prune_unbindable(mut node: Value, caps: &Value) -> Value {
    let Some(Value::Array(declared)) = caps.get(KOMAND_NAMES) else { return node };
    let vocabulary: BTreeSet<&str> = declared.iter().filter_map(|n| n.as_str()).collect();
    if vocabulary.is_empty() {
        return node;
    }
    let model = caps.get("model").and_then(|m| m.as_str()).unwrap_or("?");
    strike(&mut node, &vocabulary, model);
    node
}

/// True for a name KOMAND fills in later rather than one this pass can check.
fn deferred(name: &str) -> bool {
    name.contains("${") || name.contains('<')
}

fn strike(node: &mut Value, vocabulary: &BTreeSet<&str>, model: &str) {
    match node {
        Value::Object(map) => {
            let doomed: Vec<String> = map
                .iter()
                .filter(|(_, field)| {
                    field
                        .get("komand_handler")
                        .and_then(|h| h.get("command"))
                        .and_then(|c| c.as_str())
                        .is_some_and(|c| !c.is_empty()
                            && !deferred(c)
                            && !vocabulary.contains(c))
                })
                .map(|(name, _)| name.clone())
                .collect();
            for name in doomed {
                // Said out loud: a control removed in silence looks exactly like
                // a control that was never authored, and the next person to open
                // the template wonders why their button never appears.
                println!(
                    "[instrument-gui] {model}: dropping control '{name}' — its command is not \
                     in {model}.komand"
                );
                map.remove(&name);
            }
            if let Some(Value::Object(handler)) = map.get_mut("komand_handler") {
                if let Some(Value::String(readback)) = handler.get(KOMAND_READBACK).cloned() {
                    let kept: Vec<&str> = readback
                        .split(',')
                        .map(str::trim)
                        .filter(|n| !n.is_empty()
                            && (deferred(n) || vocabulary.contains(n)))
                        .collect();
                    if kept.join(",") != readback {
                        match kept.is_empty() {
                            true => handler.remove(KOMAND_READBACK),
                            false => handler
                                .insert(KOMAND_READBACK.to_string(), Value::String(kept.join(","))),
                        };
                    }
                }
            }
            for (_, value) in map.iter_mut() {
                strike(value, vocabulary, model);
            }
        }
        Value::Array(items) => {
            for item in items {
                strike(item, vocabulary, model);
            }
        }
        _ => {}
    }
}

/// What a control asks the instrument to say back — one name, or several.
const KOMAND_READBACK: &str = "readback";

#[cfg(test)]
#[path = "prune_tests.rs"]
mod prune_tests;
