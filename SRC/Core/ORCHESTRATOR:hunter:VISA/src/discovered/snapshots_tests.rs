// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Tests for `snapshots`: the cold-start reload.

use super::*;

#[test]
fn an_address_less_snapshot_row_is_dropped_rather_than_named_after_its_index() {
    // The loader used to key a row on `cat_entry.len()` when it carried none of
    // `IDENTITY_FIELDS`. `dev_10` means "the tenth thing in this category last
    // time": it is not an address, was never on a bus, and it travelled
    // downstream as a `resource` into `Core/Database/bench.json`, which put 54
    // invented instruments on the bench roster (PLAN-207.01).
    let root = std::env::temp_dir().join(format!("apkaudio-addressless-{}", std::process::id()));
    let directory = root.join("FrontEnd/Gui_Frames/0_discovered/1_Lab_Instruments/DMM");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&directory).expect("snapshot directory");
    std::fs::write(
        directory.join("DMM.json"),
        r#"{"DMM":{"blocks":{
            "Devices":{"data":[
                {"resource":"TCPIP::44.44.44.111::INSTR","model":"34401A"},
                {"_row_state":"online","reading":"1.0"}
            ]},
            "Agent":{"data":[{"property":"state","value":"idle"}]}
        }}}"#,
    )
    .expect("snapshot written");

    let mut state = State::default();
    load_snapshots_from_disk(&root, &mut state);
    let _ = std::fs::remove_dir_all(&root);

    let dmm = &state.collected["DMM"];
    assert_eq!(dmm.len(), 1, "only the addressable row is admitted");
    assert!(dmm.contains_key("TCPIP::44.44.44.111::INSTR"));
    assert!(
        !dmm.keys().any(|k| k.starts_with("dev_")),
        "a synthesised key reached the mirror: {:?}",
        dmm.keys().collect::<Vec<_>>()
    );
}
