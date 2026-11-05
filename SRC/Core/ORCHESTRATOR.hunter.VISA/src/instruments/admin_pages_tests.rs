// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
use super::*;
use serde_json::json;

fn device() -> Device {
    Device {
        dtype: "Generator".into(),
        model: "33210A".into(),
        resource: "TCPIP::44.44.44.162::INSTR".into(),
        write_topic: "APK.audio/System/Protocols/visa/Device/Generator/33210A/DevMY48000299/Write".into(),
        serial: "MY48000299".into(),
    }
}

fn api() -> ModelApi {
    parse_api(&json!({
        "manufacturer": "HP / Agilent / Keysight",
        "notes": "10 MHz Function/Arb",
        "endpoints": {
            "get": {
                "Get_Idn": {"command": "Get_Idn", "scpi": "*IDN?", "subsystem": "Common", "args": [], "arg": {"kind": "none"}},
                "Get_System_Error": {"command": "Get_System_Error", "scpi": "SYST:ERR?", "subsystem": "SYST", "args": []},
                "Get_Frequency": {"command": "Get_Frequency", "scpi": "FREQ?", "subsystem": "FREQ", "args": []}
            },
            "do": {
                "Do_Rst": {"command": "Do_Rst", "scpi": "*RST", "subsystem": "Common", "args": []},
                "Do_Cal_Store": {"command": "Do_Cal_Store", "scpi": "CAL:STOR", "subsystem": "CAL", "args": []}
            },
            "set": {
                "Set_System_Beeper": {"command": "Set_System_Beeper", "subsystem": "SYST", "args": [{"name": "state"}], "arg": {"kind": "enum"}}
            }
        }
    }))
}

#[test]
fn reads_make_notes_and_commands() {
    let a = api();
    assert_eq!(a.manufacturer, "HP / Agilent / Keysight");
    assert_eq!(a.commands.len(), 6);
    assert!(a.commands.iter().find(|c| c.name == "Set_System_Beeper").unwrap().takes_args);
}

#[test]
fn admin_subsystems_by_standard_prefix() {
    assert_eq!(admin_group("Common"), Some("Common (IEEE 488.2)"));
    assert_eq!(admin_group("SYSTem"), Some("System"));
    assert_eq!(admin_group("CALibration"), Some("Calibration"));
    assert_eq!(admin_group("FREQ"), None);
}

#[test]
fn header_names_the_box() {
    let h = header(&api(), &device());
    let f = &h["fields"];
    assert_eq!(f["Name"]["value_default"], "HP / Agilent / Keysight 33210A");
    assert_eq!(f["Make_Model"]["value_default"], "HP / Agilent / Keysight · 33210A");
    assert_eq!(f["Address"]["value_default"], "TCPIP::44.44.44.162::INSTR");
}

#[test]
fn info_page_carries_identity_wire_and_live_idn() {
    let p = info_page(&api(), &device());
    let blocks = p[INFO_TAB]["blocks"].as_object().unwrap();
    assert_eq!(blocks.keys().next().unwrap(), HEADER_BLOCK);
    assert_eq!(p[INFO_TAB]["blocks"]["On_The_Wire"]["fields"]["Serial"]["value_default"], "MY48000299");
    assert_eq!(p[INFO_TAB]["blocks"]["On_The_Wire"]["fields"]["Topic"]["value_default"],
               "APK.audio/System/Protocols/visa/Device/Generator/33210A/DevMY48000299");
    assert_eq!(p[INFO_TAB]["blocks"]["Live"]["fields"]["Ask_Identity"]["komand_handler"]["command"], "Get_Idn");
    assert_eq!(p[INFO_TAB]["blocks"]["Live"]["fields"]["Identity_Readout"]["komand_readout"], true);
}

#[test]
fn admin_page_is_this_models_system_commands_only() {
    let p = admin_page(&api(), &device());
    let text = p.to_string();
    assert!(text.contains("Do_Rst") && text.contains("Get_System_Error") && text.contains("Do_Cal_Store"));
    assert!(!text.contains("Get_Frequency"), "not an admin subsystem");
    assert!(!text.contains("Set_System_Beeper"), "needs an argument: not a button");
    assert_eq!(p[ADMIN_TAB]["blocks"]["Common__IEEE_488_2_"]["fields"]["Do_Rst"]["komand_handler"]["sub_path"], "Generator");
}

#[test]
fn a_model_with_no_library_still_gets_header_and_says_so() {
    let empty = ModelApi::default();
    let h = header(&empty, &device());
    assert_eq!(h["fields"]["Name"]["value_default"], "33210A");
    assert!(admin_page(&empty, &device()).to_string().contains("declares none"));
}

#[test]
fn header_goes_first_once() {
    let mut doc = json!({"output": {"type": "OcaBin", "blocks": {"Frequency": {"type": "OcaBlock"}}}});
    let h = header(&api(), &device());
    with_header(&mut doc, &h);
    with_header(&mut doc, &h);
    let keys: Vec<&String> = doc["output"]["blocks"].as_object().unwrap().keys().collect();
    assert_eq!(keys, vec![HEADER_BLOCK, "Frequency"]);
}
