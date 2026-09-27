// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Tests for `prune.rs` — the model question: a control its model cannot resolve is dropped.
//!
//! Were the inline `prune_tests` block of `panel_template.rs` (PLAN-520.01).

use super::*;
use serde_json::json;

/// A model whose table carries `Reset_Device` and `Get_System_Date`,
/// and — like the real 54641D — no beeper command of any kind.
fn sheet() -> Value {
    json!({
        "model": "54641D",
        KOMAND_NAMES: ["Reset_Device", "Get_System_Date", "Set_System_Date"],
    })
}

fn panel() -> Value {
    json!({
        "fields": {
            "Reset_Device": {
                "komand_handler": { "command": "Reset_Device", "model": "54641D" }
            },
            "Beeper_State": {
                "komand_handler": {
                    "command": "Set_System_Beeper",
                    "readback": "Get_System_Beeper",
                    "model": "54641D"
                }
            },
            "Clock": {
                "komand_handler": {
                    "command": "Set_System_Date",
                    "readback": "Get_System_Date,Get_System_Beeper",
                    "model": "54641D"
                }
            }
        }
    })
}

#[test]
fn a_control_its_model_cannot_resolve_is_dropped() {
    let pruned = prune_unbindable(panel(), &sheet());
    let fields = pruned.get("fields").unwrap();
    assert!(fields.get("Beeper_State").is_none(), "the BEEPER button must not survive");
    assert!(fields.get("Reset_Device").is_some(), "a command the model HAS must survive");
}

#[test]
fn a_dead_readback_strikes_the_name_and_keeps_the_button() {
    let pruned = prune_unbindable(panel(), &sheet());
    let clock = pruned.pointer("/fields/Clock").expect("the clock control must survive");
    assert_eq!(
        clock.pointer("/komand_handler/readback").and_then(|r| r.as_str()),
        Some("Get_System_Date"),
        "only the unresolvable half of the readback list is struck",
    );
}

/// ABSENT IS NOT EMPTY — a model with no `.komand` at all keeps every
/// control, because "no table" is a different fault (PLAN-750.01) and
/// stripping the console bare would hide it.
#[test]
fn a_model_with_no_table_loses_nothing() {
    let pruned = prune_unbindable(panel(), &json!({ "model": "8903B" }));
    assert!(pruned.pointer("/fields/Beeper_State").is_some());
}

/// A name KOMAND fills in at send time is not this pass's to judge.
#[test]
fn a_template_name_is_left_alone() {
    let doc = json!({ "f": { "komand_handler": { "command": "Set_CH<n>_Scale" } } });
    assert!(prune_unbindable(doc, &sheet()).pointer("/f").is_some());
}
