// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Per-device instrument panels — one control surface per discovered instrument.
//!
//! The Rust port of `build_instrument_panels.py`. Authored panels live in
//! `Instruments/`, alongside each model's KOMAND vocabulary — a control surface
//! and the commands behind it are two halves of one declaration. This module
//! stamps ONE INSTANCE PER DISCOVERED DEVICE into the frontend tree: eight
//! 34401As on the bench become eight tabs, each bound to its own VISA resource,
//! rather than one hand-placed tab bound to no instrument in particular.
//!
//! An instrument type is TWO authored files and no folders:
//!
//! ```text
//! <Type>/<Type>.json     the instrument      — stamped once per device
//! <Type>/<Type>_N.json   N of the instrument — the block that repeats
//! ```
//!
//! A device panel's sub-tab structure comes from the instrument file's
//! top-level keys, so the tree the author edits is flat and the tree the UI
//! renders is not. That makes key ORDER load-bearing throughout this module —
//! see the `preserve_order` note in Cargo.toml.
//!
//! Generated output is data, and pruned when a device disappears. It is NOT
//! gitignored: 394 files under `7_Device_Consoles` alone are tracked, across
//! 151 stamped device folders. So a layout change here lands as a diff of
//! hundreds of generated files, and the tree on disk must be rebuilt in the
//! same commit as the code that changes its shape — the display reads
//! `APK:OS/system/trees/<display>.json`, written by
//! `.apk.scripts/build_os_manifests.py` and not by a scan.
//!
//! THAT REBUILD DOES NOT NEED A BROKER. `build` is a pure function of its
//! `&[Device]` slice — it holds no client and reads no bus; only its production
//! caller (`Discovered::build()`) needs MQTT. And the slice is already on disk:
//! `write_stamp` records all four `Device` fields into every generated folder's
//! `STAMP`, so the tree is its own device list. `devices_from_stamps` reads it
//! back and `rebuild_from_stamps` — reached as `--rebuild-consoles` — calls
//! `build` with it and never constructs a `Mirror`. Use that to land a template
//! change with the rig down (PLAN-566.01); it refuses an empty walk, because
//! `prune` would take the tree with it.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use regex::Regex;
use serde_json::{json, Map, Value};

use crate::discovered::{Collected, Fields};
mod panel_template;

// The roster, carved out under PLAN-343.01 — a CHILD module; see its header.
#[path = "roster.rs"]
mod roster;
use roster::{merge_roster, roster_path, state_path};

use panel_template::{
    apply_domains, bind_control, bind_node, bind_readout, bind_state, channel_count,
    channel_tokens, chunk, prune_unbindable, repeat_channels, stamp_bank_names, stamp_link_veto,
    substitute, with_komand_names,
};

/// The topic root every VISA instrument's Write topic starts with.
///
/// It is the test for "is this device a bench instrument?", and it is the
/// honest one: the bench roster keys on a VISA resource string and rebuilds a
/// VISA write topic from it, so what belongs in the roster is exactly what
/// speaks VISA. A Cast speaker has no resource and no Dev index, and putting
/// one in the roster would invent both.
const VISA_TOPIC_ROOT: &str = "APK.audio/System/Protocols/visa/";

/// Marker file identifying a generated device folder.
///
/// Pruning only ever deletes directories carrying this, so a hand-authored panel
/// dropped into the same tree survives — deleting someone's authored work
/// because it sat in a generated directory is not a recoverable mistake.
const STAMP: &str = ".generated-by-apkaudio";

/// One discovered instrument, as the builder needs it.
#[derive(Clone, Debug)]
pub struct Device {
    pub dtype: String,
    pub model: String,
    pub resource: String,
    pub write_topic: String,
    /// The box's own serial, `""` when it gave a placeholder — `roster::real_serial`
    /// owns that rule. Two devices agreeing here are ONE instrument at two
    /// addresses, and the roster gives them one `Dev<n>` between them.
    pub serial: String,
}

/// Every root a family's authored files may live under, VISA bench first.
///
/// A family is declared and drawn by the crate that speaks its protocol:
/// `Audio:Dante/gui/dante/dante.json` beside `Audio:Dante/src/`. The VISA bench
/// is the one root holding many families, because one crate drives all thirteen
/// of them over one transport. So this is a stack rather than a path, and the
/// order is precedence: a name that exists in two roots resolves to the bench.
///
/// Rebuilt per call rather than cached. It is a handful of `read_dir`s against a
/// tree of forty entries, run a handful of times per build pass, and a cache
/// here would mean a crate added mid-session draws nothing until a restart — the
/// exact failure mode `library_root` was written to end.
///
/// A DEPTH, NOT A NAMED TREE, for the reason `broker::module_dirs` states at
/// length: this walked the node root plus the one folder called `Vendors`, and a
/// crate that moved into a group folder stopped having a console with nothing
/// logged anywhere. `Audio:*` and `CLOCK:PTP` went into `AUDIO/` and `CLOCK/` on
/// 2026-09-04 and `Protocol-*` into `Protocol/` on 2026-09-07; measured at the
/// repair, this returned **7** crate roots where the tree holds **13**, and the
/// six it had lost are exactly the six families `check.sh deviceguis` was
/// reporting as `NO CONSOLE` — avb, dante, dante_channels, midi, nmos, ptp.
/// Every one of them had a panel authored, in a folder nothing looked in.
///
/// So a directory carrying `gui/` is a crate and is taken; anything else is a
/// GROUP and is descended into, to `MAX_TEMPLATE_DEPTH`. That is the node root
/// at 1, a group at 2 and `Vendors/<vendor>/` at 3.
///
/// `check_device_consoles.py` mirrors this function and must move with it — the
/// two are read against each other, and a root one of them knows is a console
/// the other reports as missing.
const MAX_TEMPLATE_DEPTH: usize = 3;

fn template_roots(root: &Path) -> Vec<PathBuf> {
    fn crates_in(directory: &Path, depth: usize, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(directory) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() { continue }
            if path.join("gui").is_dir() {
                out.push(path);
                continue;
            }
            if depth + 1 < MAX_TEMPLATE_DEPTH {
                crates_in(&path, depth + 1, out);
            }
        }
    }

    let mut roots = vec![crate::library_root(root)];
    let mut crates: Vec<PathBuf> = Vec::new();
    crates_in(&crate::baremetal_root(root), 0, &mut crates);
    // Sorted as one list, vendors among the rest: the order is PRECEDENCE, and
    // two benches serving the same commit must resolve a family the same way.
    crates.sort();
    roots.extend(crates.into_iter().map(|c| c.join("gui")));
    roots
}

/// Where a family's own files are, or None if no root declares it.
fn template_root_for(root: &Path, itype: &str) -> Option<PathBuf> {
    template_roots(root).into_iter().find(|r| r.join(itype).is_dir())
}

/// Every family declaration, merged across the roots in `template_roots` order.
///
/// One table keyed by device type, exactly as the single `manifest.json` was
/// before the families moved into their crates — so `build` still asks it one
/// question per device. A family declared twice keeps the first root's entry,
/// which is the bench, and `check.sh binding` is what holds the set honest.
fn read_manifest(root: &Path) -> Option<Value> {
    let mut merged = serde_json::Map::new();
    for base in template_roots(root) {
        let Some(Value::Object(entries)) = read_panel(&base.join("manifest.json")) else { continue };
        for (key, value) in entries {
            if key.starts_with('_') { continue }
            merged.entry(key).or_insert(value);
        }
    }
    (!merged.is_empty()).then(|| Value::Object(merged))
}

fn komand_root(root: &Path) -> PathBuf {
    // Same tree as the panels: an instrument's vocabulary and its control
    // surface are two halves of one declaration and now live together.
    crate::library_root(root)
}

/// Output root for by-type instrument panels: the Instruments tab.
///
/// `left_100`, not `left_50` — an instrument gets the FULL tab width, because a
/// bench panel reads better across the whole window than squeezed into a column.
/// See `WindowManager.parseSplitName` — `/^(left|right|top|bottom)_(\d+)$/`,
/// the number being percent of the parent.
fn out_root(root: &Path) -> PathBuf {
    tree_root(root, INSTRUMENT_TREE)
}

/// The frame tree the bench's own panels are written into.
const INSTRUMENT_TREE: &str = "1_Instruments/left_100";

/// The frame tree behind the Device Consoles display — ONE TAB PER DEVICE.
///
/// This tree is deliberately FLAT: a device folder sits directly in it, so the
/// tab strip's tier 1 is the device and tier 2 is that device's own panels.
/// Every other tree in this module nests the device one level down under a
/// family or type tab. This one must not: a tier-1 strip of
/// RAVENNA / SAP / NMOS / GOOGLE CAST makes finding one box depend on knowing
/// which protocol found it first, and the nine VISA types name no `tree` at all,
/// so they would fall to `INSTRUMENT_TREE` and leave the bench off a display
/// that promises everything the scan found.
///
/// So there is no family tab here and every device is stamped in, VISA
/// included. See `build` for the two placements a bench instrument gets.
const CONSOLE_TREE: &str = "7_Device_Consoles";

/// Which frame tree a family's consoles land in, and therefore which OS display
/// shows them.
///
/// A bench instrument belongs on the Instruments tab (`out_root`). A Cast
/// speaker in the next room does not — filing it there would put a television in
/// the rack and the Instruments tab would stop meaning "the bench". So a
/// family's manifest entry may name its own tree with `"tree"`, and every
/// network family does.
///
/// `"tree"` names a family's SECOND home, not its only one: every device is on
/// Device Consoles regardless, and this says whether it is ALSO filed by type on
/// the bench.
fn tree_root(root: &Path, tree: &str) -> PathBuf {
    let mut path = crate::frontend_root(root).join("Gui_Frames");
    for segment in tree.split('/') {
        path = path.join(segment);
    }
    path
}

fn slot_re() -> &'static Regex {
    static RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)gpib\d+,(\d+),(\d+)").unwrap())
}

fn chassis_re() -> &'static Regex {
    static RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)(gpib\d+,\d+),\d+").unwrap())
}

// ── Instrument facts ─────────────────────────────────────────────────────────

/// What each model IS, from `Instruments/<Family>/<Model>/model.json`.
///
/// Channel counts and voltage/current ranges are properties of the instrument,
/// so they live with the SCPI vocabulary rather than in the panel. They must be
/// machine-readable here: this is what clamps a widget, and without it the 8V
/// module and the 60V module get the same one.
///
/// Keyed by model name, not by type — model names are unique across the KOMAND
/// tree, and a second type→directory table is a second thing to keep in sync.
/// The directory may carry a manufacturer prefix (`HP_8903B`), which is split
/// off so the key is the bare model.
fn load_capabilities(root: &Path) -> HashMap<String, Value> {
    let mut caps = HashMap::new();
    let komand = komand_root(root);
    let Ok(families) = std::fs::read_dir(&komand) else {
        return caps;
    };
    let mut families: Vec<_> = families.flatten().map(|e| e.path()).collect();
    families.sort();
    for family in families {
        let Ok(models) = std::fs::read_dir(&family) else {
            continue;
        };
        let mut models: Vec<_> = models.flatten().map(|e| e.path()).collect();
        models.sort();
        for model_directory in models {
            if !model_directory.is_dir() || model_directory.file_name().and_then(|n| n.to_str()) == Some("gui") {
                continue;
            }
            // `<Model>.gui` — what the instrument IS, named for it. Located by
            // extension: the folder may carry a manufacturer prefix (`HP_8903B`)
            // or an underscore in the model itself (`Porta_one`), so deriving
            // the filename from the directory would be wrong in both directions.
            let Some(path) = std::fs::read_dir(&model_directory).ok().and_then(|rd| {
                let mut hits: Vec<PathBuf> = rd
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| p.extension().map_or(false, |e| e == "gui"))
                    .collect();
                hits.sort();
                hits.into_iter().next()
            }) else {
                continue;
            };
            let Some(dir_name) = model_directory.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            // `HP_8903B` -> `8903B`; a bare `34401A` is unchanged.
            let key = dir_name.splitn(2, '_').last().unwrap_or(dir_name).to_string();
            if let Ok(body) = std::fs::read_to_string(&path) {
                if let Ok(value) = serde_json::from_str::<Value>(&body) {
                    caps.entry(key).or_insert(with_komand_names(value, &model_directory));
                }
            }
        }
    }
    caps
}

/// An instrument that is wired to the bench but cannot be discovered.
pub struct Declared {
    pub dtype: String,
    pub model: String,
    pub manufacturer: String,
    pub notes: String,
    pub resource: String,
    pub listen_only: bool,
    /// SCPI to send the moment this instrument is declared, already resolved
    /// from the model's own vocabulary.
    pub on_connect: Vec<String>,
}

/// Where a model's two authored files live, by model name.
fn model_directory(root: &Path, model: &str) -> Option<PathBuf> {
    let families = std::fs::read_dir(komand_root(root)).ok()?;
    for family in families.flatten() {
        let Ok(models) = std::fs::read_dir(family.path()) else { continue };
        for directory in models.flatten() {
            let name = directory.file_name();
            let name = name.to_str().unwrap_or_default();
            if name == "gui" {
                continue;
            }
            // `HP_8903B` -> `8903B`, matching load_capabilities' key.
            if name.splitn(2, '_').last().unwrap_or(name) == model {
                return Some(directory.path());
            }
        }
    }
    None
}

/// One command's SCPI out of a model's KOMAND table, whichever verb holds it.
fn komand_scpi(root: &Path, model: &str, command: &str) -> Option<String> {
    let directory = model_directory(root, model)?;
    let path = directory.join(format!("{model}.komand"));
    let document: Value = serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
    for verb in ["do", "set", "rig", "nab"] {
        if let Some(s) = document.get(verb).and_then(|v| v.get(command))
            .and_then(|c| c.get("scpi")).and_then(|s| s.as_str())
        {
            return Some(s.to_string());
        }
    }
    None
}

/// Instruments declared in their own capability sheet rather than found.
///
/// Discovery asks `*IDN?` and believes the answer. That is the right test for
/// almost everything, and useless for a switch matrix: the HP 3235 takes
/// commands and answers none of them, so a probe concludes it is absent while
/// it sits there routing audio. A scan can only ever find instruments that
/// talk.
///
/// So the sheet says so, next to everything else that is true of the model:
///
/// ```json
/// "declared": {
///   "resource": "TCPIP::44.44.44.222::gpib7,10::INSTR",
///   "listen_only": true
/// }
/// ```
///
/// One place, and the same file that already carries channel counts and
/// domains — an address is a fact about an installation the same way a channel
/// count is a fact about a model, and neither belongs in a panel.
pub fn declared_devices(root: &Path) -> Vec<Declared> {
    let mut out = Vec::new();
    for (model, caps) in load_capabilities(root) {
        let Some(d) = caps.get("declared") else { continue };
        let Some(resource) = d.get("resource").and_then(|r| r.as_str()) else {
            println!("[instrument-gui] {model} declares itself with no resource — skipped");
            continue;
        };
        let Some(dtype) = caps.get("type").and_then(|t| t.as_str()) else {
            println!("[instrument-gui] {model} is declared but names no type — skipped");
            continue;
        };
        // `on_connect` names COMMANDS, not SCPI: an installation fact belongs in
        // the sheet, but the words an instrument understands belong in its
        // vocabulary, and writing them twice is how the two drift apart.
        let on_connect = d
            .get("on_connect")
            .and_then(|v| v.as_array())
            .map(|names| {
                names.iter().filter_map(|n| n.as_str()).filter_map(|name| {
                    match komand_scpi(root, &model, name) {
                        Some(scpi) => Some(scpi),
                        None => {
                            println!("[instrument-gui] {model} names '{name}' on connect, \
                                      and its KOMAND table has no such command — skipped");
                            None
                        }
                    }
                }).collect()
            })
            .unwrap_or_default();

        out.push(Declared {
            dtype: dtype.to_string(),
            manufacturer: caps.get("manufacturer").and_then(|m| m.as_str())
                .unwrap_or("").to_string(),
            notes: caps.get("notes").and_then(|n| n.as_str()).unwrap_or("").to_string(),
            resource: resource.to_string(),
            listen_only: d.get("listen_only") == Some(&Value::Bool(true)),
            on_connect,
            model,
        });
    }
    // Stable order, so two runs stamp the same Dev index on the same box.
    out.sort_by(|a, b| (&a.dtype, &a.model).cmp(&(&b.dtype, &b.model)));
    out
}

/// Mainframe slot from a VISA resource, or None if the device isn't in one.
///
/// `TCPIP::44.44.44.111::gpib7,30,4::INSTR` — board 7, primary 30, SECONDARY 4.
/// The secondary address is the 66000A slot, and the only thing distinguishing
/// the eight modules that all answer at primary 30.
///
/// Three comma-parts is the test, and it has to be: the scope at `gpib7,6::INSTR`
/// has two, where the `6` is its own primary address. Reading that as a slot
/// would stamp `INST:NSEL 6` onto an instrument that has no slots.
fn slot_of(resource: &str) -> Option<u32> {
    slot_re()
        .captures(resource)
        .and_then(|c| c.get(2))
        .and_then(|m| m.as_str().parse().ok())
}

/// Key identifying the mainframe a device is plugged into.
///
/// The resource with the secondary address removed, so all eight modules at
/// `44.44.44.111::gpib7,30,*` share one key and group together, while a
/// standalone supply is its own chassis of one.
fn chassis_of(resource: &str) -> String {
    chassis_re().replace_all(resource, "$1").into_owned()
}

/// The instrument's host, for grouping things that share a bench but not a box.
///
/// The eight 34401As are eight separate meters at eight GPIB primary addresses
/// behind one gateway — no mainframe to group them by, yet a bank of eight is
/// exactly the view that bench wants. `by: "host"` in the manifest selects this
/// axis; `by: "chassis"` (the default) is for modules that really do plug into
/// the same frame.
fn host_of(resource: &str) -> String {
    resource
        .split("::")
        .nth(1)
        .unwrap_or(resource)
        .to_string()
}

/// Which devices a group view gathers, by the manifest's `by` axis.
///
/// `chassis` and `host` both ask where an instrument is PLUGGED IN, and answer
/// with a group of one for anything standing on its own. Two signal generators
/// at two addresses are exactly that — and "link both generators" is exactly
/// the view they need, so `type` gathers every instrument of the type wherever
/// it sits. The bench is the axis, not the box.
fn group_key(axis: &str, itype: &str, resource: &str) -> String {
    match axis {
        "host" => host_of(resource),
        "type" | "all" => itype.to_string(),
        _ => chassis_of(resource),
    }
}

/// Folder name for one device — this becomes its tab label.
///
/// Model alone is not identity: this bench has eight 34401As reporting serial
/// "0", so `34401A` would name all eight. The VISA resource is what actually
/// distinguishes them (host + GPIB address), so the address tail rides along:
/// `34401A_44-44-44-111_gpib7-4`. Ugly, and correct; a friendly name belongs in
/// a user-editable alias map, not in the identity that panels are keyed on.
///
/// Correct for a bench instrument, and WRONG for anything holding a DHCP lease.
/// A cast device's `resource` is its address, so a lease move mints a second
/// slug and the console tree ends up with a live tab and a dead twin. Measured
/// 2026-09-10 (PLAN-859.01): thirteen cast consoles, ten `write_topic`s, three
/// pairs —
///
/// * `Video_Cast/Garage_TV` at `Chromecast_44-44-44-152` and `…-160`
/// * `Speaker/Basement_speaker` at `Google_Home_Mini_44-44-44-160` and `…-165`
/// * `Speaker_Group/WHOLE_SHABANG` at `Google_Cast_Group_44-44-44-164` and `…-165`
///
/// `44.44.44.160` is claimed by a television AND a loudspeaker, so at least one
/// of those two consoles points at the wrong box. Probing that night: `.152` did
/// not answer at all; `.160` (`20:df:b9:9e:cd:4b`) and `.164`
/// (`54:60:09:d1:52:ee`) answered with 8008/8009/8443 open; `.165`
/// (`30:c9:ab:9e:b6:e5`) answered ARP with every cast port shut.
///
/// The stable key exists and is already carried: `Discovery:ChromeCast` puts the
/// mDNS `id` into `serial` (`sighting.serial(&cast_id)`), and
/// `Chromecast/src/discovery.rs` already dedupes endpoints on it. It is not used
/// here because `serial` is NOT universally an identity — this bench has eight
/// 34401As all reporting `"0"` — so keying on it needs a per-family rule, not a
/// swap. Whoever writes that rule must also retire the dead twins: this function
/// only names a folder, and nothing prunes a slug that stopped being minted.
fn device_slug(model: &str, resource: &str) -> String {
    let tail = resource.replace("TCPIP::", "").replace("::INSTR", "");
    let tail = Regex::new(r"[^A-Za-z0-9]+")
        .unwrap()
        .replace_all(&tail, "-")
        .trim_matches('-')
        .to_string();
    let slug = if tail.is_empty() {
        model.to_string()
    } else {
        format!("{model}_{tail}")
    };
    Regex::new(r"[^A-Za-z0-9_.-]+")
        .unwrap()
        .replace_all(&slug, "_")
        .into_owned()
}

/// Folder name for one device, by IDENTITY rather than by address.
///
/// A VISA instrument with a real serial is named for the serial:
/// `33210A_MY48000299`. The address changes under it — DHCP moved this
/// generator .155 -> .152 — and a folder named for the address both minted a
/// twin on every move and went on showing an address the box no longer had
/// (`N9340B_TCPIP0-192-168-1-188` for an analyser not on the network at all).
/// Everything with no serial (eight 34401As answer `0`) and every non-VISA
/// device keeps [`device_slug`]'s model + address, which is its identity.
fn device_folder_slug(device: &Device) -> String {
    if device.write_topic.starts_with(VISA_TOPIC_ROOT) {
        let serial = roster::real_serial(&device.serial);
        if !serial.is_empty() {
            return device_slug(&device.model, &serial);
        }
    }
    device_slug(&device.model, &device.resource)
}

// ── Template binding ─────────────────────────────────────────────────────────

/// Bind one panel document to one device: tokens, limits, topics, slot.
///
/// Every panel goes through here, whether it was stamped on its own or nested
/// into a group, so a module strip in the bank-of-8 is bound exactly as tightly
/// as the same strip on its own tab. Returns `(doc, (writes, reads))` — what the
/// panel can SAY against what it can HEAR, counted apart because a console with
/// controls and no readouts (PLAN-60.02) is invisible under one "bound" total.
fn prepare(
    document: &Value,
    device: &Device,
    tokens: Option<&BTreeMap<String, String>>,
    caps_by_model: &HashMap<String, Value>,
) -> (Value, (usize, usize)) {
    let slot = slot_of(&device.resource);
    let empty = Value::Object(Map::new());
    let caps = caps_by_model.get(&device.model).unwrap_or(&empty);

    let mut marks = tokens.cloned().unwrap_or_default();
    marks.entry("model".into()).or_insert_with(|| device.model.clone());
    marks.entry("resource".into()).or_insert_with(|| device.resource.clone());
    marks.entry("family".into()).or_insert_with(|| device.dtype.clone());
    // The device's identity as a topic segment — the same string its folder is
    // named for. A panel needs it to address something ABOUT this instrument
    // that is not on this instrument: the LINK page and a module's own page are
    // two files, and "this module is excluded from the link" is one fact they
    // both have to see.
    marks
        .entry("slug".into())
        .or_insert_with(|| device_folder_slug(device));
    marks
        .entry("slot".into())
        .or_insert_with(|| slot.map(|s| s.to_string()).unwrap_or_else(|| "-".into()));

    let mut document = prune_unbindable(substitute(document, &marks), caps);
    apply_domains(&mut document, caps);

    // SCPI channel numbering is 1-based; the GPIB secondary address is 0-based.
    //
    // Both spellings of the index go out, because both are in use across the
    // vocabularies this binds: a mainframe addresses a slot as
    // `INST:NSEL <chan>`, the Rigol a channel as `:CHANnel<n>:SCALe`. They name
    // the same fact, and a strip that stands for one channel means the same
    // thing by either.
    let mut parameters = BTreeMap::new();
    if let Some(chan) = marks.get("chan") {
        parameters.insert("chan".to_string(), chan.clone());
        parameters.insert("n".to_string(), chan.clone());
    } else if let Some(s) = slot {
        parameters.insert("chan".to_string(), (s + 1).to_string());
        parameters.insert("n".to_string(), (s + 1).to_string());
    }

    let (mut writes, mut reads) = (bind_node(&mut document, &device.write_topic, &device.model, &parameters), 0);

    // `/Read` is where the VISA daemon publishes what the instrument answered;
    // the Write topic is where commands go.
    if let Some(base) = device.write_topic.strip_suffix("/Write") {
        reads += bind_readout(&mut document, &format!("{base}/Read"));
        // The same base serves the other two directions a non-VISA device uses:
        // `<base>/Control/<Verb>` for what the operator asks of it, and what its
        // discovery agent already says about it: `<base>/<field>` leaves, or for
        // VISA one object at `<base>` read by key (see `bind_state`).
        writes += bind_control(&mut document, base);
        reads += bind_state(&mut document, base);
    }
    (document, (writes, reads))
}


// ── Files ────────────────────────────────────────────────────────────────────

/// Path of one of an instrument's two authored files.
fn template(root: &Path, itype: &str, suffix: &str) -> PathBuf {
    let leaf = |base: PathBuf| {
        let nested_gui = base.join(itype).join("gui").join(format!("{itype}{suffix}.json"));
        if nested_gui.is_file() {
            nested_gui
        } else {
            base.join(itype).join(format!("{itype}{suffix}.json"))
        }
    };
    // The fallback keeps the RETURN TYPE a path rather than an Option: callers
    // read it and treat "not there" as "not authored", which is the same answer
    // an undeclared family gave when there was one root.
    template_root_for(root, itype)
        .map(leaf)
        .unwrap_or_else(|| leaf(crate::library_root(root)))
}

/// Load one authored panel, or None if it isn't one.
fn read_panel(path: &Path) -> Option<Value> {
    let body = std::fs::read_to_string(path).ok()?;
    match serde_json::from_str(&body) {
        Ok(v) => Some(v),
        Err(e) => {
            println!("[instrument-gui] skipping malformed {}: {e}", path.display());
            None
        }
    }
}

fn write_panel(path: &Path, document: &Value) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    match serde_json::to_string_pretty(document) {
        Ok(body) => {
            if let Err(e) = std::fs::write(path, body) {
                println!("[instrument-gui] could not write {}: {e}", path.display());
            }
        }
        Err(e) => println!("[instrument-gui] could not serialize {}: {e}", path.display()),
    }
}

/// `(repeating block, {deck name: deck block})` from `<Type>_N.json`.
///
/// The N file is an ordinary panel — one OcaBin — so it opens in the WYSIWYG
/// editor like anything else. Grouping unwraps it: the repeating block becomes
/// one field of a generated station block, reached by composition rather than by
/// writing the same strip out N times.
///
/// The repeating block is the one carrying `${n}` in its NAME, because that is
/// already what makes N copies of it N distinct panels rather than one panel
/// claiming to exist N times. Every OTHER block is a header deck — a strip that
/// commands the whole group (`OUTP:ALL`) rather than one member — which a group
/// spec asks for by name. Power keeps both of its decks that way: the bank of
/// eight gets the logger, the quads get the master interlock, and neither needs
/// a folder of its own to live in.
fn unit_blocks(root: &Path, itype: &str) -> (Option<Value>, Map<String, Value>) {
    let Some(document) = read_panel(&template(root, itype, "_N")) else {
        return (None, Map::new());
    };
    let Some(outer) = document.as_object().and_then(|o| o.values().next()) else {
        return (None, Map::new());
    };
    let blocks = match outer.get("blocks").and_then(|b| b.as_object()) {
        Some(b) => b.clone(),
        None => Map::new(),
    };
    let unit = blocks
        .iter()
        .find(|(name, _)| name.contains("${n}"))
        .map(|(_, b)| b.clone());
    let decks: Map<String, Value> = blocks
        .into_iter()
        .filter(|(name, _)| !name.contains("${n}"))
        .collect();
    (unit, decks)
}

/// Stamp `<Type>.json` for one device, exploding its top-level keys to tabs.
///
/// The frontend builds tabs from folders (`WindowManager.TabContainer`), so the
/// instrument file's top-level keys carry the sub-tab structure and the author
/// writes one flat file instead of five folders of one panel each:
///
/// ```text
/// {"amplitude": {...}, "bandwidth": {...}}  ->  0_amplitude/, 1_bandwidth/
/// ```
///
/// Key order is tab order, which is why the `<i>_` prefix goes on: TabContainer
/// sorts on it, and OaTopicMaker strips it back off, so the topic a widget
/// publishes on is unchanged by the numbering.
///
/// A key may instead hold a MAP of panels — the Router's `Coax` tab is two cards
/// stacked in one pane — which is the same either-a-node-or-a-map test
/// LoaderOrchestrator already makes on a file's own root. One key and one panel
/// means no sub-tab at all: the file lands straight in the device folder, as the
/// single-panel types (DMM, Load, LCR, …) have always rendered.
fn instantiate(
    root: &Path,
    itype: &str,
    out_directory: &Path,
    device: &Device,
    caps: &HashMap<String, Value>,
) -> (usize, (usize, usize)) {
    let path = template(root, itype, "");
    let Some(document) = read_panel(&path) else {
        println!("[instrument-gui] template missing: {}", path.display());
        return (0, (0, 0));
    };
    let Some(entries) = document.as_object() else {
        return (0, (0, 0));
    };

    let channels = channel_count(caps, &device.model);

    if entries.len() == 1 {
        let (mut bound, counts) = prepare(&document, device, None, caps);
        repeat_channels(&mut bound, &device.model, channels);
        write_panel(&out_directory.join(format!("{itype}.json")), &bound);
        return (1, counts);
    }

    let (mut panels, mut counts) = (0, (0, 0));
    for (i, (tab, node)) in entries.iter().enumerate() {
        // Either the value IS a panel, or it is a map of them.
        let stack: Map<String, Value> = if node.get("type").map(|t| t.is_string()) == Some(true) {
            let mut m = Map::new();
            m.insert(tab.clone(), node.clone());
            m
        } else {
            node.as_object().cloned().unwrap_or_default()
        };
        for (j, (name, panel)) in stack.iter().enumerate() {
            let mut one = Map::new();
            one.insert(name.clone(), panel.clone());
            let (mut bound, n) = prepare(&Value::Object(one), device, None, caps);
            repeat_channels(&mut bound, &device.model, channels);
            write_panel(
                &out_directory.join(format!("{i}_{tab}")).join(format!("{j}_{name}.json")),
                &bound,
            );
            counts = (counts.0 + n.0, counts.1 + n.1);
            panels += 1;
        }
    }
    (panels, counts)
}

/// Where one device says "the link page must not drive me".
///
/// Outside the GUI panel tree on purpose: it belongs to the INSTRUMENT, not to
/// either page that shows it, and both pages are regenerated whenever the bench
/// changes. Nothing subscribes but LinkGang and the toggle itself — this is a
/// UI act that touches no instrument, which is the point of being able to drop
/// a module out of a link without first putting it back where it was.
fn link_veto_topic(itype: &str, device: &Device) -> String {
    format!(
        "APK.audio/Gui/Link/{itype}/{}/exclude",
        device_folder_slug(device)
    )
}

/// What to call each bar in a bank graph.
///
/// A bank graph finds its rows on the bus, so all it can name them after is the
/// reading topic — `66104A/Dev3`, which says the model and a per-model counter
/// and nothing about WHICH MODULE. In a mainframe holding a 66101A, two 66102As
/// and four 66104As that is not an identity anyone at the rack can use.
///
/// The builder knows: the VISA secondary address IS the slot, and the channel
/// the module answers to is slot + 1 — the same number `prepare` stamps into
/// `INST:NSEL`. Keyed the way BankBars keys a row it has parsed off a topic.
///
/// Absent slots stay absent: a chassis with nothing in slot 3 numbers its
/// modules 1,2,3,5,6,7,8, because renumbering them 1-7 would put a name on a
/// bar that no longer matches the label on the hardware.
fn bank_names(members: &[(BTreeMap<String, String>, Device)]) -> Map<String, Value> {
    let mut out = Map::new();
    for (_tokens, device) in members {
        let Some(base) = device.write_topic.strip_suffix("/Write") else { continue };
        let mut segs = base.rsplit('/');
        let (Some(devid), Some(model)) = (segs.next(), segs.next()) else { continue };
        // A MODULE has a slot; a standalone instrument has an address. Naming
        // either one after its position in the discovery list would be a number
        // that looks like the rack's and is not: eight 34401As at GPIB 4, 11,
        // 12, 13 and 1, 2, 3, 5 would come out CH1..CH8 in whatever order the
        // scan happened to sort them, and CH4 would be the meter at gpib7,11.
        let label = match slot_of(&device.resource) {
            Some(slot) => format!("CH{} · {}", slot + 1, device.model),
            None => {
                let host = host_of(&device.resource);
                let tail = host.rsplit('.').next().unwrap_or(&host).to_string();
                // The GPIB designator if there is one, else just the host.
                let address = device
                    .resource
                    .split("::")
                    .find(|s| s.to_lowercase().starts_with("gpib"))
                    .map(|s| s.to_string());
                match address {
                    Some(a) => format!("{tail} · {a}"),
                    None => format!("{tail} · {}", device.model),
                }
            }
        };
        out.insert(format!("{model}/{devid}"), Value::String(label));
    }
    out
}

/// Compose N bound copies of one unit template into a single group panel.
///
/// Each copy is bound to its own device, its own slot and its own model's
/// ranges. A hand-authored group panel cannot be: it carries one set of widgets,
/// and a chassis holds several module models, so the 8V strip and the 60V strip
/// come out identical and neither is right about its limits.
///
/// `members` is `[(tokens, device)]` — the caller decides what repeats: sibling
/// modules across a mainframe, or channels within one instrument.
fn repeat_unit(
    root: &Path,
    itype: &str,
    spec: &Value,
    members: &[(BTreeMap<String, String>, Device)],
    station_id: &str,
    root_key: &str,
    caps: &HashMap<String, Value>,
) -> (Option<Value>, (usize, usize)) {
    let (unit, decks) = unit_blocks(root, itype);
    let Some(unit) = unit else {
        println!(
            "[instrument-gui] {} has no ${{n}} block to repeat",
            template(root, itype, "_N").display()
        );
        return (None, (0, 0));
    };

    let mut fields = Map::new();
    let mut counts = (0usize, 0usize);

    // Which unit stands for which device, as a topic the DEVICE owns.
    //
    // A link page and a module's own page are two files, so a control on one
    // cannot be named by the other — and "this module is excluded from the
    // link" has to be one fact, not two that can disagree. Keyed by the device
    // slug, it is a topic both pages can spell from what they already know: the
    // module page substitutes `${slug}` into its own toggle, and the link page
    // is told the whole table here.
    let veto: Map<String, Value> = members
        .iter()
        .map(|(tokens, device)| {
            let index = tokens.get("n").cloned().unwrap_or_default();
            (
                format!("Unit_{index}"),
                Value::String(link_veto_topic(itype, device)),
            )
        })
        .collect();

    if let Some(wanted_deck) = spec.get("header").and_then(|h| h.as_str()) {
        match decks.get(wanted_deck) {
            None => println!(
                "[instrument-gui] {itype}_N.json has no '{wanted_deck}' deck — {} built without its header",
                spec.get("name").and_then(|n| n.as_str()).unwrap_or("?")
            ),
            Some(block) => {
                // The header commands the whole group (`OUTP:ALL`), so it binds
                // to the first member — any of them reaches the mainframe.
                let (tokens, device) = &members[0];
                let (mut bound, n) = prepare(block, device, Some(tokens), caps);
                // The header is about the whole bank, so it spans every column
                // the units occupy rather than being squeezed into the first.
                if let Some(map) = bound.as_object_mut() {
                    let layout = map
                        .entry("layout".to_string())
                        .or_insert_with(|| json!({}));
                    if let Some(l) = layout.as_object_mut() {
                        l.insert("col_span".to_string(), json!(members.len().max(1)));
                    }
                }
                stamp_link_veto(&mut bound, &veto);
                // A bank graph is about every member, not the one the deck
                // happens to be bound to.
                stamp_bank_names(&mut bound, &bank_names(members));
                counts = (counts.0 + n.0, counts.1 + n.1);
                fields.insert(wanted_deck.to_string(), bound);
            }
        }
    }

    for (tokens, device) in members {
        let (copy, n) = prepare(&unit, device, Some(tokens), caps);
        counts = (counts.0 + n.0, counts.1 + n.1);
        let index = tokens.get("n").cloned().unwrap_or_default();
        fields.insert(format!("Unit_{index}"), copy);
    }

    let name = spec.get("name").and_then(|n| n.as_str()).unwrap_or("");
    let description = spec
        .get("description")
        .cloned()
        .unwrap_or_else(|| json!({ "En": name }));
    // `"columns": "units"` — one column per member, whatever the bench has.
    //
    // A bank of meters reads across: volts, amps and watts stacked in a strip,
    // strips side by side, so the eye compares the same quantity along a row.
    // The count cannot be authored because it is however many modules were
    // found, so the manifest names the RULE and the builder does the counting.
    let columns = match spec.get("columns") {
        Some(Value::String(s)) if s == "units" => json!(members.len().max(1)),
        Some(other) => other.clone(),
        None => json!(std::cmp::min(4, members.len())),
    };

    let station = json!({
        "type": "OcaBlock",
        "description": description,
        "layout_columns": columns,
        "fields": Value::Object(fields),
    });
    let station_key = spec
        .get("station")
        .and_then(|s| s.as_str())
        .unwrap_or("Station");

    let document = json!({
        root_key: {
            "type": "OcaBin",
            "id": station_id,
            "geometry": { "anchor": "NSEW" },
            "behavior": { "overflow_ns": "auto", "overflow_ew": "auto", "fluid_ew": true },
            "blocks": { station_key: station },
        }
    });
    (Some(document), counts)
}

/// Emit the group views declared for one instrument type.
///
/// `over: "devices"` repeats across the instruments sharing a mainframe — the
/// bank of 8, the quads, the pairs. `over: "channels"` repeats within a single
/// instrument, once per channel its model declares, which is the same shape: two
/// 54641Ds and a 4-channel Rigol are three devices whose panels differ only in
/// how many identical channel strips they carry.
fn build_group_panels(
    root: &Path,
    // Written, where `root` is read — see `build_into`.
    into: &Path,
    itype: &str,
    spec: &Value,
    tab: &str,
    devices: &[Device],
    caps: &HashMap<String, Value>,
) -> (usize, usize, BTreeSet<String>) {
    let (mut written, mut built) = (0, 0);
    let mut wanted = BTreeSet::new();

    let groups = spec.get("groups").and_then(|g| g.as_array()).cloned().unwrap_or_default();
    for group in &groups {
        let gname = group.get("name").and_then(|n| n.as_str()).unwrap_or("");
        let mut instances: Vec<(String, Vec<(BTreeMap<String, String>, Device)>)> = Vec::new();

        if group.get("over").and_then(|o| o.as_str()) == Some("channels") {
            for device in devices {
                let channels = caps
                    .get(&device.model)
                    .and_then(|c| c.get("channels"))
                    .and_then(|c| c.as_u64());
                let Some(n) = channels.filter(|n| *n > 0) else {
                    println!(
                        "[instrument-gui] {} declares no channel count in its KOMAND model.json — {gname} skipped",
                        device.model
                    );
                    continue;
                };
                let members = (1..=n).map(|i| (channel_tokens(i), device.clone())).collect();
                instances.push((device_folder_slug(device), members));
            }
        } else {
            let axis = group.get("by").and_then(|b| b.as_str()).unwrap_or("chassis");
            let mut chassis: BTreeMap<String, Vec<Device>> = BTreeMap::new();
            for device in devices {
                chassis
                    .entry(group_key(axis, itype, &device.resource))
                    .or_default()
                    .push(device.clone());
            }
            for (key, mut members) in chassis {
                // Slot order where there are slots, address order otherwise, so
                // a bank reads left-to-right the way the rack is wired rather
                // than in whatever order discovery happened to answer.
                members.sort_by(|a, b| {
                    (slot_of(&a.resource).unwrap_or(0), &a.resource)
                        .cmp(&(slot_of(&b.resource).unwrap_or(0), &b.resource))
                });
                if members.len() < 2 {
                    continue; // a "bank" of one is just the device's own panel
                }
                let size = group.get("size").cloned().unwrap_or_else(|| json!("all"));
                for (index, part) in chunk(&members, &size).into_iter().enumerate() {
                    let tagged = part
                        .into_iter()
                        .enumerate()
                        .map(|(i, d)| {
                            let mut t = BTreeMap::new();
                            t.insert("n".to_string(), (i + 1).to_string());
                            t.insert("label".to_string(), d.model.clone());
                            (t, d)
                        })
                        .collect();
                    let slug = device_slug(gname, &key);
                    let name = if size.as_str() == Some("all") {
                        slug
                    } else {
                        format!("{slug}_{}", index + 1)
                    };
                    instances.push((name, tagged));
                }
            }
        }

        for (slug, members) in instances {
            // Root key carries the slug: four pair-panels off one mainframe are
            // four panels, not one panel claiming to exist four times.
            let root_key = Regex::new(r"[^A-Za-z0-9]+")
                .unwrap()
                .replace_all(&slug, "_")
                .into_owned();
            let station_id = group
                .get("id")
                .and_then(|i| i.as_str())
                .unwrap_or("50.100.0.0");
            let (document, counts) =
                repeat_unit(root, itype, group, &members, station_id, &root_key, caps);
            let Some(document) = document else { continue };

            let out_directory = out_root(into).join(tab).join(gname).join(&slug);
            if out_directory.is_dir() {
                let _ = std::fs::remove_dir_all(&out_directory);
            }
            write_panel(&out_directory.join("group.json"), &document);
            write_stamp(
                &out_directory,
                &json!({ "group": gname, "members": members.len() }),
            );
            wanted.insert(format!("{tab}/{gname}/{slug}"));
            written += 1;
            built += 1;
            println!("[instrument-gui] {tab}/{gname}/{slug} — {} unit(s), {} write \
                      / {} read topic(s)", members.len(), counts.0, counts.1);
        }
    }
    (written, built, wanted)
}

fn write_stamp(directory: &Path, body: &Value) {
    let _ = std::fs::create_dir_all(directory);
    if let Ok(text) = serde_json::to_string_pretty(body) {
        let _ = std::fs::write(directory.join(STAMP), text);
    }
}

/// Every device the console tree already remembers — the inverse of `write_stamp`.
///
/// `write_stamp` records the whole of a `Device` beside the panels it produced,
/// so the console tree IS the device list and no broker is needed to say what
/// was on the bench. This reads it back, which is what makes an offline rebuild
/// possible: `build` is a pure function of its slice, and the slice is on disk.
///
/// `CONSOLE_TREE` and not the instrument tree, because every device is stamped
/// there regardless of the family's declared home — see `build`. The group
/// stamps under `INSTRUMENT_TREE` carry `group`/`members` rather than the four
/// device fields, and would decode to nothing here anyway; reading one tree
/// keeps that from being an accident.
///
/// Sorted by slug so a rebuild is reproducible: `walkdir` yields directory
/// order, and a device list whose order depends on the filesystem would make
/// the `Dev<n>` index a fact about the inode table.
pub fn devices_from_stamps(root: &Path) -> Vec<Device> {
    let out = tree_root(root, CONSOLE_TREE);
    let mut found: BTreeMap<String, Device> = BTreeMap::new();
    for entry in walkdir::WalkDir::new(&out).into_iter().flatten() {
        if !entry.file_type().is_dir() {
            continue;
        }
        let stamp = entry.path().join(STAMP);
        if !stamp.is_file() {
            continue;
        }
        let Some(body) = read_panel(&stamp) else { continue };
        let field = |key: &str| body.get(key).and_then(|v| v.as_str()).map(str::to_string);
        // All four or none. A stamp missing one is a group marker or a hand-made
        // file, and inventing an empty write topic for it would stamp a console
        // bound to nothing — the failure the four-field check exists to refuse.
        let (Some(dtype), Some(model), Some(resource), Some(write_topic)) = (
            field("type"),
            field("model"),
            field("resource"),
            field("write_topic"),
        ) else {
            continue;
        };
        let key = entry
            .path()
            .strip_prefix(&out)
            .map(|r| r.to_string_lossy().replace('\\', "/"))
            .unwrap_or_else(|_| model.clone());
        // A FIFTH FIELD AND NOT A FIFTH REQUIREMENT: stamps written before
        // PLAN-787.01 have no serial, and refusing those would empty the tree.
        let serial = roster::real_serial(&field("serial").unwrap_or_default());
        found.insert(key, Device { dtype, model, resource, write_topic, serial });
    }
    found.into_values().collect()
}

/// Rebuild the console tree from the stamps already on disk, with no bus.
///
/// The tree is tracked generated data, so a template change is only landable
/// alongside a regenerated tree — and until this existed the only writer was
/// `Discovered::build()`, off a settled retained-MQTT mirror. That made a
/// one-line template edit conditional on the rig being up.
///
/// IT REFUSES AN EMPTY LIST, and that refusal is the whole safety of the flag.
/// `build` prunes every stamped folder that this pass did not produce, so a
/// rebuild that recovered nothing would not leave the tree alone — it would
/// delete it. A run against a checkout with no console tree is a mistake, not
/// an instruction to empty one.
pub fn rebuild_from_stamps(root: &Path) -> Result<(usize, usize), String> {
    rebuild_from_stamps_into(root, root)
}

/// The same rebuild, writing somewhere else — `--rebuild-consoles-into <dir>`.
///
/// The stamps and the templates are read from `root`, which is the real
/// checkout; every folder written and every folder PRUNED is under `into`. A
/// rebuild whose only possible output was the tracked tree could not be
/// measured without being believed first, and the empty-walk refusal below
/// catches the total wipe and nothing smaller. PLAN-788.01.
/// WHICH BINARY IS ABOUT TO WRITE THE TREE, and whether it predates the code in
/// the checkout it is reading.
///
/// `apkaudio-orchestrator v0.1.0` is what the rebuild has always announced, and
/// that string has never once changed: the crate version is `0.1.0` and has been
/// since the crate was written, so the one line identifying the writer cannot
/// tell a binary built five minutes ago from one built before `prune_unbindable`
/// existed. That matters because this binary is REBUILT BY HAND — nothing in the
/// rebuild path compiles anything — so a console tree can be regenerated by a
/// build that predates a pruning rule, putting a control back that the census
/// then flags on the next run. PLAN-1029.01.
///
/// THE BINARY'S OWN MTIME IS THE FACT, not a version somebody has to remember to
/// bump and not a git hash this crate would need a `build.rs` to bake in. It is
/// a property of the file that is running, it costs one `stat`, and it is
/// exactly what "is this stale?" means. It is compared against the newest source
/// file in this crate, which is the tree a `cargo build` would have consumed.
///
/// Every part is optional and the line degrades rather than failing: the
/// container carries the binary and no sources, and a `current_exe` that cannot
/// be read is not a reason to refuse to rebuild a console tree.
fn newest_mtime_under(dir: &Path) -> Option<std::time::SystemTime> {
    let mut newest: Option<std::time::SystemTime> = None;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(here) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&here) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if !name.ends_with(".rs") {
                continue;
            }
            // `*_tests.rs` IS NOT A REASON TO CALL A BINARY STALE. This crate
            // keeps its cases in flat `<subject>_tests.rs` files pulled in under
            // `#[cfg(test)]`, so editing one changes nothing a release binary
            // contains — and measured on 2026-09-10, editing one and running
            // `cargo run` left the bin's mtime where it was and this warning
            // firing at 13s on a binary that was completely current. A warning
            // that goes off when nothing is wrong is the one nobody reads.
            if name.ends_with("_tests.rs") {
                continue;
            }
            if let Ok(at) = entry.metadata().and_then(|m| m.modified()) {
                if newest.is_none_or(|best| at > best) {
                    newest = Some(at);
                }
            }
        }
    }
    newest
}

/// The sentence, or None when there is nothing worth saying.
///
/// Pure, so the decision can be tested without a filesystem: a binary at least
/// one second older than the newest source it was supposedly built from is
/// stale and says so. The one-second floor is deliberate — a build and the file
/// it compiled routinely share a timestamp on a coarse filesystem, and a warning
/// that fires on every fresh build is a warning nobody reads.
fn stale_binary_note(
    binary_built: Option<std::time::SystemTime>,
    newest_source: Option<std::time::SystemTime>,
) -> Option<String> {
    let (built, source) = (binary_built?, newest_source?);
    let behind = source.duration_since(built).ok()?;
    if behind.as_secs() < 1 {
        return None;
    }
    Some(format!(
        "⚠️  [CONSOLES] this binary was built {}s BEFORE the newest source in its own crate — \
         it is about to write a console tree from code that is not in it. Rebuild before \
         believing this run (PLAN-1029.01)",
        behind.as_secs()
    ))
}

/// Print who is writing, as concretely as this process can say it.
fn announce_writer() {
    let exe = std::env::current_exe().ok();
    let built = exe
        .as_deref()
        .and_then(|p| std::fs::metadata(p).ok())
        .and_then(|m| m.modified().ok());
    let seconds_old = built
        .and_then(|at| std::time::SystemTime::now().duration_since(at).ok())
        .map(|d| format!("{}s old", d.as_secs()))
        .unwrap_or_else(|| "age unknown".to_string());
    println!(
        "[instrument-gui] writer: {} ({seconds_old})",
        exe.as_deref().map(|p| p.display().to_string()).unwrap_or_else(|| "<unknown>".into())
    );
    // `CARGO_MANIFEST_DIR` is baked at compile time and is absent from the
    // container's filesystem, which is why the comparison is an Option and not
    // an assertion.
    let sources = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    if let Some(note) = stale_binary_note(built, newest_mtime_under(&sources)) {
        println!("{note}");
    }
}

pub fn rebuild_from_stamps_into(root: &Path, into: &Path) -> Result<(usize, usize), String> {
    let devices = devices_from_stamps(root);
    if devices.is_empty() {
        return Err(format!(
            "no {STAMP} stamps under {} — refusing to rebuild, because a rebuild \
             from an empty device list PRUNES the console tree rather than leaving \
             it alone",
            tree_root(root, CONSOLE_TREE).display(),
        ));
    }
    let recovered = devices.len();
    println!(
        "[instrument-gui] apkaudio-orchestrator v{} — rebuilding {recovered} device console(s) from {STAMP} stamps — no broker",
        env!("CARGO_PKG_VERSION")
    );
    announce_writer();
    let (panels, built) = build_into(root, into, &devices);

    // SAY IT WHEN A REBUILD LOST A DEVICE, because losing one is silent
    // otherwise and its consequence is a deletion. A stamped device whose
    // family no longer resolves to a template is skipped, and a skipped device
    // is not in `wanted`, so `prune` takes its folder — the tree loses a
    // console because a manifest moved, not because the device did. That is
    // what a rebuild against the real tree turned up on 2026-09-06: `avb`,
    // `dante` and `ptp` are declared in crates `template_roots` walks one level
    // too high to reach, and five stamped folders were pruned for it —
    // PLAN-649.01 holds that.
    //
    // Measured by walking the stamps AGAIN rather than by comparing counts:
    // `build` merges the bench roster, so `built` legitimately exceeds
    // `recovered` and a count comparison would report nothing. What matters is
    // which stamps stopped existing.
    let survivors: BTreeSet<String> = devices_from_stamps(into)
        .into_iter()
        .map(|d| d.resource)
        .collect();
    let lost: Vec<&Device> = devices
        .iter()
        .filter(|d| !survivors.contains(&d.resource))
        .collect();
    for device in &lost {
        println!(
            "[instrument-gui] ⚠ lost {} ({}) — its console was pruned; the family \
             declares no reachable template",
            device.model, device.dtype,
        );
    }
    if !lost.is_empty() {
        println!(
            "[instrument-gui] ⚠ {} of {recovered} stamped device(s) did not survive the \
             rebuild — do NOT commit this tree until the 'no template for type' lines \
             above are answered",
            lost.len(),
        );
    }
    Ok((panels, built))
}

/// Delete generated folders that no longer match a live device or group.
///
/// `wanted` holds paths relative to the output root. Matching on the stamp file
/// rather than on a fixed depth, because a device panel sits at `<tab>/<slug>`
/// and a group panel one level deeper at `<tab>/<group>/<slug>`. Only stamped
/// directories are removed — see `STAMP`.
fn prune(root: &Path, tree: &str, wanted: &BTreeSet<String>) {
    let out = tree_root(root, tree);
    if !out.is_dir() {
        return;
    }

    let mut stale = Vec::new();
    for entry in walkdir::WalkDir::new(&out).into_iter().flatten() {
        if !entry.file_type().is_dir() || !entry.path().join(STAMP).is_file() {
            continue;
        }
        let Ok(rel) = entry.path().strip_prefix(&out) else {
            continue;
        };
        let rel = rel.to_string_lossy().replace('\\', "/");
        if !wanted.contains(&rel) {
            stale.push((rel, entry.path().to_path_buf()));
        }
    }
    for (rel, path) in stale {
        let _ = std::fs::remove_dir_all(&path);
        println!("[instrument-gui] pruned {rel}");
    }

    // Empty tab/group folders go with them, so a type that vanished from the
    // bench does not leave a dead tab behind. Deepest-first, so a group folder
    // emptied by its own pruning is collected in the same pass.
    let mut dirs: Vec<PathBuf> = walkdir::WalkDir::new(&out)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_dir())
        .map(|e| e.path().to_path_buf())
        .collect();
    dirs.sort_by_key(|p| std::cmp::Reverse(p.components().count()));
    for directory in dirs {
        if directory == out {
            continue;
        }
        if std::fs::read_dir(&directory).map(|mut e| e.next().is_none()).unwrap_or(false) {
            let _ = std::fs::remove_dir(&directory);
        }
    }
}


pub fn build(root: &Path, devices: &[Device]) -> (usize, usize) {
    build_into(root, root, devices)
}

/// The same build, writing somewhere else.
///
/// `root` is READ — the templates, the manifests, the roster, the stamps.
/// `into` is WRITTEN — the frame trees and the prune. They are the same
/// directory in production and the whole point of the split is that they need
/// not be: `--rebuild-consoles` had exactly one possible output, the checkout
/// it was compiled out of, so the one command every console plan names under
/// "how it is known to be done" could not be run by anybody unwilling to bet
/// the tracked tree on it. `prune` DELETES. A rebuild that can be pointed at a
/// scratch directory can be diffed before it is believed. PLAN-788.01.
pub fn build_into(root: &Path, into: &Path, devices: &[Device]) -> (usize, usize) {
    // Build for the BENCH, not for the scan — see merge_roster. Only the VISA
    // half: the roster is a record of instruments, keyed by VISA resource, and
    // a discovered Cast speaker or Apple TV has no place in it. They still get
    // consoles — they simply skip the step that remembers a bench between
    // scans, because there is no bench to remember them on.
    let (visa, others): (Vec<Device>, Vec<Device>) = devices
        .iter()
        .cloned()
        .partition(|d| d.write_topic.starts_with(VISA_TOPIC_ROOT));
    let mut roster = merge_roster(root, &visa);
    roster.extend(others);
    let devices = &roster[..];
    let Some(manifest) = read_manifest(root) else {
        println!("[instrument-gui] no family declared by any manifest.json under {} \
                  or the BareMetal crates", crate::library_root(root).display());
        return (0, 0);
    };
    let caps = load_capabilities(root);

    // `{tree: {tab/slug}}`. Pruning is per tree, because a tree that built
    // nothing this pass says nothing about the others — a bench that answered
    // while the network scan was still filling must not take the Cast consoles
    // down with it, nor the other way round.
    let mut wanted: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let (mut written, mut built) = (0, 0);
    let mut by_type: BTreeMap<String, Vec<Device>> = BTreeMap::new();

    for device in devices {
        by_type.entry(device.dtype.clone()).or_default().push(device.clone());
        let Some(spec) = manifest.get(&device.dtype) else {
            // A discovered type with no authored template (VNA, Counter, DAQ,
            // SMU today). A silent skip would read as a broken build.
            println!(
                "[instrument-gui] no template for type '{}' — {} skipped",
                device.dtype, device.model
            );
            continue;
        };
        let tab = spec.get("tab").and_then(|t| t.as_str()).unwrap_or("");
        let home = spec.get("tree").and_then(|t| t.as_str()).unwrap_or(INSTRUMENT_TREE);
        let slug = device_folder_slug(device);

        // WHERE THIS DEVICE'S PANELS GO — one entry per (tree, path-under-it).
        //
        // Device Consoles always, flat, because tier 1 there is the device
        // itself (see CONSOLE_TREE). A family that named a DIFFERENT home —
        // in practice the nine VISA bench types, which name none and so fall to
        // INSTRUMENT_TREE — is stamped a second time, by type, into that home.
        //
        // Two placements rather than a move: the displays answer different
        // questions. Instruments is the bench filed by type, and its group
        // views (0_Bank_All, 0_LINK) are built against INSTRUMENT_TREE and only
        // mean anything beside the instruments they gang. Device Consoles is
        // the flat roll-call of what the scan found. Relocating the meters
        // would have emptied the first to fill the second.
        let mut targets: Vec<(&str, String)> = vec![(CONSOLE_TREE, slug.clone())];
        if home != CONSOLE_TREE {
            targets.push((home, format!("{tab}/{slug}")));
        }

        let mut any = false;
        for (tree, rel) in &targets {
            let out_directory = tree_root(into, tree).join(rel);
            // Rewrite rather than merge: a stale panel from a previous template
            // is worse than a missing one, and the folder is generated data.
            if out_directory.is_dir() {
                let _ = std::fs::remove_dir_all(&out_directory);
            }
            let (panels, counts) = instantiate(root, &device.dtype, &out_directory, device, &caps);
            if panels == 0 {
                continue;
            }
            write_stamp(
                &out_directory,
                &json!({
                    "type": device.dtype,
                    "model": device.model,
                    "resource": device.resource,
                    "write_topic": device.write_topic,
                    "serial": device.serial,
                }),
            );
            wanted.entry((*tree).to_string()).or_default().insert(rel.clone());
            written += panels;
            any = true;
            println!("[instrument-gui] {tree}/{rel} — {panels} panel(s), {} write / \
                      {} read topic(s)", counts.0, counts.1);
        }
        // Counted once per DEVICE, not once per placement — `built` is how many
        // instruments got a surface, and stamping one twice does not make two.
        if any {
            built += 1;
        }
    }

    // Group views come after the per-device pass because they are about the
    // bench rather than about one instrument — which modules share a mainframe,
    // how many channels a scope has. Nothing to build until every device is in.
    for (dtype, group_devices) in &by_type {
        let Some(spec) = manifest.get(dtype) else { continue };
        if spec.get("groups").and_then(|g| g.as_array()).map(|g| g.is_empty()) != Some(false) {
            continue;
        }
        let tab = spec.get("tab").and_then(|t| t.as_str()).unwrap_or("");
        let (gw, gb, gwanted) =
            build_group_panels(root, into, dtype, spec, tab, group_devices, &caps);
        written += gw;
        built += gb;
        // A group view gathers a BENCH — which modules share a mainframe, which
        // meters link. `build_group_panels` writes it through `out_root`, so it
        // belongs to the instrument tree whatever tree its members chose.
        wanted.entry(INSTRUMENT_TREE.to_string()).or_default().extend(gwanted);
    }

    // KEEP THE OLD STATE when this pass built nothing.
    //
    // An empty `wanted` set does not mean every instrument on the bench
    // vanished — on a fresh boot it means the discovery mirror had not filled
    // yet. Pruning on that reading deleted every device panel and rebuilt it
    // seconds later once the scan landed: churn on every restart, and a window
    // where the operator's panels are simply gone.
    //
    // A device that has genuinely disappeared is pruned by the next pass that
    // builds something — the pass that can actually tell the difference between
    // "gone" and "not known yet".
    if wanted.is_empty() {
        println!("[instrument-gui] nothing discovered yet — keeping the panels already on disk");
    } else {
        for (tree, paths) in &wanted {
            prune(into, tree, paths);
        }
    }
    (written, built)
}

/// First of `keys` this device actually carries, cleaned up for use as an
/// identity — a topic segment, a folder name, a token in a panel.
///
/// The families disagree about what the same fact is called: a meter has a
/// `model`, a Cast speaker a `friendly_name`, an Apple TV a `device`, a printer
/// a `printer`, a RAVENNA node a `stream`. They are all the answer to "what is
/// this thing called", so they are asked for in one place rather than in a
/// dozen `match` arms that would each have to be kept in step with its agent.
fn first_field(fields: &Fields, keys: &[&str]) -> Option<String> {
    for key in keys {
        let Some(raw) = fields.get(*key) else { continue };
        // `addresses` is a LIST — "44.44.44.155, fe80::4ad6:...%enp12s0". The
        // first entry is the routable one the agents put first, and a comma in
        // a folder name helps nobody.
        let one = raw.split(',').next().unwrap_or(raw.as_str()).trim();
        if one.is_empty() || one == "N/A" {
            continue;
        }
        return Some(one.replace(' ', "_"));
    }
    None
}

/// Which authored console template serves each of these categories.
///
/// A VISA category is its own type, so it names its template directly.
/// Everything else is one protocol family spread across several categories —
/// the four `cast_*` tabs are all Google Cast — so the family names the
/// template and one authored console serves the lot. Category is tried FIRST
/// so a single tab can still be specialised without giving every other tab in
/// its family a copy of the panel.
///
/// A CATEGORY ABSENT FROM THE RESULT HAS NO CONSOLE, and that is the ordinary
/// case rather than a fault — most families have none. It is also the whole
/// definition of "controllable" on this bench, which is why the resolution is
/// stated here once and asked for twice: `devices_from_collected` stamps a
/// panel per device from it, and `discovered::build_controllable_rows` lists
/// exactly the devices it stamped. Two copies of this precedence would be two
/// answers to one question the first time either moved, and the table would
/// then promise consoles that were never generated.
///
/// The manifest is read ONCE per call and the callers pass every category they
/// have. It is the disk read in this module that sits on the publish path.
pub fn console_types(
    root: &Path,
    categories: impl Iterator<Item = String>,
) -> BTreeMap<String, String> {
    let manifest = read_manifest(root);
    let authored = |key: &str| manifest.as_ref().and_then(|m| m.get(key)).is_some();

    let mut types = BTreeMap::new();
    for category in categories {
        if authored(&category) {
            types.insert(category.clone(), category);
        } else {
            let family = crate::discovered::family_of(&category);
            if authored(family) {
                types.insert(category, family.to_string());
            }
        }
    }
    types
}

/// Adapt the discovery mirror's `collected` map to `build`'s device list.
///
/// VISA categories ARE the knowledge-base type (DMM, Spectrum, …), so the
/// category name selects the template. `_topic_prefix` is recorded by the
/// collector for every family because the device's Write topic cannot be
/// reconstructed from the row fields alone — the VISA Dev index appears in none
/// of them, and neither does a Cast device's category.
///
/// Every family, not only VISA: a discovered thing that can be addressed can
/// have a console, and after `discovered::ingest` learned to record the topic
/// prefix universally, they all can. What still gates a device is whether
/// anyone has AUTHORED a console for its kind — an unauthored family is
/// reported and skipped, the same way an unauthored instrument type is.
/// Does this VISA row say, in its own fields, that the instrument proved
/// itself within the trust window? `connected` 1 AND a fresh `verified_at`.
fn visa_fields_verified_now(fields: &Fields) -> bool {
    let doc: serde_json::Map<String, Value> = fields
        .iter()
        .map(|(k, v)| (k.clone(), Value::String(v.clone())))
        .collect();
    apkaudio_visa::device_doc::text(&doc, "connected").trim() == "1"
        && apkaudio_visa::device_doc::is_fresh(&doc, apkaudio_visa::device_doc::now_secs())
}

pub fn devices_from_collected(root: &Path, collected: &Collected) -> Vec<Device> {
    let types = console_types(root, collected.keys().cloned());
    let mut devices = Vec::new();

    for (category, blocks) in collected {
        let Some(dtype) = types.get(category) else { continue };

        for (block, fields) in blocks {
            let Some(prefix) = fields.get("_topic_prefix") else {
                continue;
            };
            // A VISA document that is not verified NOW did not answer this
            // pass, whatever it once said. Left out here so the roster reads
            // it as unconfirmed rather than as found; its console still comes
            // from the roster row, keyed by serial. See `device_doc`'s trust
            // window.
            if prefix.starts_with(VISA_TOPIC_ROOT) && !visa_fields_verified_now(fields) {
                continue;
            }
            // The block name is the last resort for both, and a good one: it is
            // what the collector already chose as this device's identity within
            // its category, so it is unique there by construction.
            let fallback = block.replace(' ', "_");
            devices.push(Device {
                dtype: dtype.clone(),
                model: first_field(fields, &["model", "friendly_name", "device", "service",
                                             "printer", "stream", "instance"])
                    .unwrap_or_else(|| fallback.clone()),
                resource: first_field(fields, &["resource", "addresses", "address", "hostname",
                                                 "host", "source", "mac"])
                    .unwrap_or(fallback),
                serial: roster::real_serial(&first_field(fields, &["serial"]).unwrap_or_default()),
                write_topic: format!("{prefix}/Write"),
            });
        }
    }

    // `collected` is a BTreeMap, so its keys are already unique and sorted --
    // the BTreeSet this used to collect into was saying so a second time.
    for category in collected.keys().filter(|c| !types.contains_key(*c)) {
        println!("[instrument-gui] no console authored for '{category}' — its devices are                   listed in Discovered but have no control surface");
    }
    devices
}

#[cfg(test)]
// `../` because this is the only module here that is a DIRECTORY: `#[path]`
// resolves against `src/instruments/`, while every other `_tests.rs` in this
// crate sits flat in `src/` beside a flat subject. Splitting `instruments.rs`
// into `instruments/mod.rs` moved the anchor and left this pointing at a file
// that has never existed, which failed the whole crate to compile under `cfg(test)`.
#[path = "../instruments_tests.rs"]
mod tests;
