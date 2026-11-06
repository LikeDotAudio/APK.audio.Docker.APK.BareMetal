// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Tests for the capability sheets in `library.rs` — declared instruments and their network.

use super::*;

/// EVERY AUTHORED SHEET THAT NAMES AN ADDRESS NAMES THE NETWORK IT IS ON.
///
/// `bench.json` asks every addressed row for the CIDR its host sits inside, and
/// PLAN-815.01 is the plan about a row that wrote an address and no network.
/// A `<Model>.gui` sheet can declare a `resource` too — that is the whole of
/// `declared_devices` — and until PLAN-1031.01 nothing asked the same question
/// of it.
///
/// THE REASON IT WENT UNASKED IS THE SHAPE OF THE SWEEP, not the rule. The gate
/// that held this walked `*.json`; a `.gui` file is JSON content under a name
/// that is not `.json`, so 181 of them were never opened — the same blind spot
/// `*.generated-by-apkaudio` sat in for the life of that gate (PLAN-932.01).
/// One `.gui` in the tree declares an address today and it does carry its
/// network; the plan was carved for the 182nd, which would have added one in
/// silence. `*.komand` (16) and `*.old` (24) declare no address at all — one
/// `.komand` mentions a resource inside a bench NOTE, which is prose and not a
/// declaration — so there is nothing to widen for them and this comment is that
/// finding, recorded so the next reader does not re-run the same sweep from
/// zero.
///
/// THE ADDRESS MOVED, THE RULE FOLLOWS IT. Since INSTRUMENT.Router 7951a07
/// (2026-11-04) WHICH box is a 3235 is an installation fact, declared by a person
/// in the Rosetta Stone override `_komand/declared.json` (read by the VISA
/// plugin, `declarations.rs`); the sheet keeps only how any 3235 behaves. That
/// move dropped the sheet's `network` with nothing to catch it, and this test
/// fell to "no .gui sheet declares an address" — the floor doing its job
/// (ROAD-3559's pass found it). So it now asks the same question of every
/// declaration whose locator is a network VISA resource (TCPIP…), and still of
/// any sheet that declares a resource.
///
/// AGAINST THE REAL TREE, because a fixture agrees with whoever wrote it. The
/// gate this replaces is gone with the script folder it lived in; `cargo test`
/// is what runs now.
#[test]
fn every_gui_sheet_that_declares_an_address_declares_its_network() {
    let root = crate::repository_root();
    let library = crate::library_root(&root);
    assert!(library.is_dir(), "no instrument library at {}", library.display());

    let mut sheets = 0usize;
    let mut addressed = 0usize;
    let mut silent: Vec<String> = vec![];
    let mut stack = vec![library.clone()];
    while let Some(directory) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&directory) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            if path.extension().map_or(true, |e| e != "gui") {
                continue;
            }
            sheets += 1;
            let Ok(body) = std::fs::read_to_string(&path) else { continue };
            let Ok(document) = serde_json::from_str::<Value>(&body) else {
                // A `.gui` that is not JSON is a different defect and not this
                // test's; it is counted as a sheet and skipped, not passed over
                // in silence.
                silent.push(format!("{} does not parse as JSON", path.display()));
                continue;
            };
            let Some(declared) = document.get("declared") else { continue };
            if declared.get("resource").and_then(Value::as_str).unwrap_or("").is_empty() {
                continue;
            }
            addressed += 1;
            let network = declared.get("network").and_then(Value::as_str).unwrap_or("");
            if network.is_empty() {
                silent.push(format!(
                    "{} declares a resource and no network",
                    path.display()
                ));
            }
        }
    }

    // The Rosetta Stone override: a locator that IS a network address names the
    // network it is on, the way a sheet's `resource` had to.
    let declared_path = library.join("_komand").join("declared.json");
    let declared: Value = serde_json::from_str(&std::fs::read_to_string(&declared_path).unwrap_or_default())
        .unwrap_or(Value::Null);
    for (locator, entry) in declared.get("declarations").and_then(Value::as_object).into_iter().flatten() {
        if !locator.to_ascii_uppercase().starts_with("TCPIP") {
            continue; // a USB serial, a port path or a tty is not on a network
        }
        addressed += 1;
        if entry.get("network").and_then(Value::as_str).unwrap_or("").is_empty() {
            silent.push(format!("{} declares {locator} and no network", declared_path.display()));
        }
    }

    assert!(sheets > 100, "only {sheets} .gui sheets found under {}", library.display());
    assert!(
        silent.is_empty(),
        "a sheet names an address without naming the network it is on:\n  {}",
        silent.join("\n  ")
    );
    // Not a ceiling, a floor: the one authored declaration in this tree is the
    // case this test exists to keep honest, and a run that found zero of them
    // is a run that proved nothing.
    assert!(addressed >= 1, "no .gui sheet nor declared.json entry declares an address, so nothing was checked");
}

#[test]
fn an_instrument_that_never_answers_is_declared_rather_than_discovered() {
    // The HP 3235 matrix takes commands and answers none, so `*IDN?` gets
    // nothing and no scan can see it. Its sheet says where it is instead,
    // and names the command that puts it in a known state — resolved
    // through the model's OWN vocabulary, so the address lives in the sheet
    // and the words live in the KOMAND table.
    let temporary = std::env::temp_dir().join(format!("oa-declared-{}", std::process::id()));
    // The library's own layout: the family folder is `INSTRUMENT.Router`, and
    // the type the sheet declares is still the bare `Router`.
    let directory = temporary.join("Instruments").join("INSTRUMENT.Router").join("3235");
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(directory.join("3235.gui"), r#"{
        "model": "3235", "type": "Router", "manufacturer": "HP",
        "declared": {
            "resource": "TCPIP::44.44.44.222::gpib7,10::INSTR",
            "listen_only": true,
            "on_connect": ["Open_All", "No_Such_Command"]
        }
    }"#).unwrap();
    std::fs::write(directory.join("3235.komand"),
        r#"{"do": {"Open_All": {"scpi": "OPEN 000-999"}}}"#).unwrap();

    let found = declared_devices(&temporary);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].resource, "TCPIP::44.44.44.222::gpib7,10::INSTR");
    assert_eq!(found[0].dtype, "Router");
    assert!(found[0].listen_only, "the heartbeat must know not to probe it");
    // The real command resolved; the fictional one was dropped with a
    // complaint rather than sent as its own name.
    assert_eq!(found[0].on_connect, vec!["OPEN 000-999".to_string()]);

    // A sheet with no resource is a declaration of nothing.
    std::fs::write(directory.join("3235.gui"),
        r#"{"model": "3235", "type": "Router", "declared": {"listen_only": true}}"#).unwrap();
    assert!(declared_devices(&temporary).is_empty());
    let _ = std::fs::remove_dir_all(&temporary);
}
