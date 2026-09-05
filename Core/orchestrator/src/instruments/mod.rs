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
//! gitignored: 132 files under `7_Device_Consoles` alone are tracked. So a
//! layout change here lands as a diff of hundreds of generated files, and the
//! tree on disk must be rebuilt in the same commit as the code that changes its
//! shape — the display reads `APK:OS/system/trees/<display>.json`, written by
//! `.apk.scripts/build_os_manifests.py` and not by a scan.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use regex::Regex;
use serde_json::{json, Map, Value};

use crate::discovered::{Collected, Fields};
mod panel_template;

use panel_template::{
    apply_domains, bind_control, bind_node, bind_readout, bind_state, channel_count,
    channel_tokens, chunk, repeat_channels, stamp_bank_names, stamp_link_veto, substitute,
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
}

/// Every root a family's authored files may live under, VISA bench first.
///
/// A family is declared and drawn by the crate that speaks its protocol:
/// `Audio:Dante/gui/dante/dante.json` beside `Audio:Dante/src/`. The VISA bench
/// is the one root holding many families, because one crate drives all thirteen
/// of them over one transport. So this is a stack rather than a path, and the
/// order is precedence: a name that exists in two roots resolves to the bench.
///
/// Rebuilt per call rather than cached. It is two `read_dir`s against a tree of
/// forty entries, run a handful of times per build pass, and a cache here would
/// mean a crate added mid-session draws nothing until a restart — the exact
/// failure mode `library_root` was written to end.
fn template_roots(root: &Path) -> Vec<PathBuf> {
    let mut roots = vec![crate::library_root(root)];
    let baremetal = crate::baremetal_root(root);
    // `<crate>/gui` and `Vendors/<vendor>/<crate>/gui` — two depths, because the
    // eight third-party folders keep their own crates one level further down.
    let mut crates: Vec<PathBuf> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&baremetal) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() { continue }
            if path.file_name().is_some_and(|n| n == "Vendors") {
                if let Ok(vendors) = std::fs::read_dir(&path) {
                    for vendor in vendors.flatten() {
                        if let Ok(inner) = std::fs::read_dir(vendor.path()) {
                            crates.extend(inner.flatten().map(|e| e.path()).filter(|p| p.is_dir()));
                        }
                    }
                }
            } else {
                crates.push(path);
            }
        }
    }
    crates.sort();
    roots.extend(crates.into_iter().map(|c| c.join("gui")).filter(|g| g.is_dir()));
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
                    caps.entry(key).or_insert(value);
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
        .or_insert_with(|| device_slug(&device.model, &device.resource));
    marks
        .entry("slot".into())
        .or_insert_with(|| slot.map(|s| s.to_string()).unwrap_or_else(|| "-".into()));

    let mut document = substitute(document, &marks);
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
        // `<base>/Control/<Verb>` for what the operator asks of it, `<base>/<field>`
        // for what its discovery agent already says about it.
        writes += bind_control(&mut document, base);
        reads += bind_state(&mut document, base);
    }
    (document, (writes, reads))
}


// ── Files ────────────────────────────────────────────────────────────────────

/// Path of one of an instrument's two authored files.
fn template(root: &Path, itype: &str, suffix: &str) -> PathBuf {
    let leaf = |base: PathBuf| base.join(itype).join(format!("{itype}{suffix}.json"));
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
        device_slug(&device.model, &device.resource)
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
                instances.push((device_slug(&device.model, &device.resource), members));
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

            let out_directory = out_root(root).join(tab).join(gname).join(&slug);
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

/// One panel set per device. Returns `(panels_written, devices_built)`.
/// The bench roster: what is INSTALLED, as opposed to what answered today.
const ROSTER: &str = "Core/Database/bench.json";

// Under the node, not the repository root: the two are a stack apart since the
// `APK:DOCKERS/` reorg, and only `node_directory` knows how to cross that. It was
// `backend_dir(root).join(ROSTER)` until 2026-09-05, which named a `backend/`
// level that dissolved on 2026-09-04 -- so the roster read as absent and the
// bench looked like it owned nothing.
fn roster_path(root: &Path) -> PathBuf {
    crate::broker::node_directory(root).join(ROSTER)
}

/// Everything the bench has, whether or not this scan found it.
///
/// A SCAN THAT MISSES A DEVICE IS A FACT ABOUT THE SCAN.
///
/// The builder used to take the scan as the whole truth, and `prune` deleted
/// every folder not in it — so one pass where a GPIB gateway did not enumerate
/// took out eight multimeters, seven supply modules and two loads, panels and
/// all. Instruments are switched off, gateways answer slowly, and a bench does
/// not stop owning a meter because it was asleep at 3pm.
///
/// The roster also PINS the device index. `Dev<n>` is otherwise a per-model
/// counter over discovery order, so a scan that misses the meter at gpib7,4
/// renumbers every meter behind it: panels keep their topics and start reading
/// a different instrument. An index that moves is worse than one that is
/// occasionally absent.
///
/// A device found but not listed is APPENDED rather than argued with — the
/// record should learn from the bench, not need hand-editing every time
/// something new is plugged in. Existing rows are never rewritten, so aliases
/// and hand-set flags survive.
fn merge_roster(root: &Path, found: &[Device]) -> Vec<Device> {
    let path = roster_path(root);
    let mut document = read_panel(&path).unwrap_or_else(|| json!({
        "schemaVersion": 1,
        "devices": [],
    }));

    let rows: Vec<Value> = document
        .get("devices")
        .and_then(|d| d.as_array())
        .cloned()
        .unwrap_or_default();

    let by_resource: HashMap<String, Device> = found
        .iter()
        .map(|d| (d.resource.clone(), d.clone()))
        .collect();

    let mut out: Vec<Device> = Vec::new();
    let mut listed: BTreeSet<String> = BTreeSet::new();

    for row in &rows {
        let (Some(resource), Some(dtype), Some(model)) = (
            row.get("resource").and_then(|v| v.as_str()),
            row.get("type").and_then(|v| v.as_str()),
            row.get("model").and_then(|v| v.as_str()),
        ) else {
            println!("[instrument-gui] roster row without resource/type/model — skipped");
            continue;
        };
        listed.insert(resource.to_string());
        let device = row.get("dev").and_then(|v| v.as_u64()).unwrap_or(0);

        // The instrument is the authority on what it IS; the roster is the
        // authority on where it sits and what to call its topic.
        let (dtype, model) = match by_resource.get(resource) {
            Some(live) if live.model != model => {
                println!("[instrument-gui] {resource} is listed as {model} but answered \
                          {} — using the instrument's answer", live.model);
                (live.dtype.clone(), live.model.clone())
            }
            Some(live) => (live.dtype.clone(), live.model.clone()),
            None => (dtype.to_string(), model.to_string()),
        };

        out.push(Device {
            dtype: dtype.replace(' ', "_"),
            model: model.replace(' ', "_"),
            resource: resource.to_string(),
            write_topic: format!(
                "APK.audio/System/Protocols/visa/Device/{}/{}/Dev{device}/Write",
                dtype.replace(' ', "_"),
                model.replace(' ', "_")
            ),
        });
    }

    // Anything the scan turned up that the record has never seen.
    let mut appended = Vec::new();
    for d in found {
        if listed.contains(&d.resource) {
            continue;
        }
        out.push(d.clone());
        let device = d
            .write_topic
            .rsplit('/')
            .nth(1)
            .and_then(|s| s.strip_prefix("Dev"))
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
        appended.push(json!({
            "resource": d.resource,
            "type": d.dtype,
            "model": d.model,
            "dev": device,
            "host": d.resource.split("::").nth(1).unwrap_or(""),
        }));
        println!("[instrument-gui] {} {} at {} is new — added to the bench roster",
                 d.dtype, d.model, d.resource);
    }

    if !appended.is_empty() {
        let mut all = rows;
        all.extend(appended);
        document["devices"] = Value::Array(all);
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        match serde_json::to_string_pretty(&document) {
            Ok(text) => {
                let _ = std::fs::write(&path, text + "\n");
            }
            Err(e) => println!("[instrument-gui] could not write the roster: {e}"),
        }
    }

    if out.is_empty() {
        return found.to_vec();
    }
    println!("[instrument-gui] roster: {} instrument(s) known, {} answered this scan",
             out.len(), found.len());
    out
}

pub fn build(root: &Path, devices: &[Device]) -> (usize, usize) {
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
        let slug = device_slug(&device.model, &device.resource);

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
            let out_directory = tree_root(root, tree).join(rel);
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
        let (gw, gb, gwanted) = build_group_panels(root, dtype, spec, tab, group_devices, &caps);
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
            prune(root, tree, paths);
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
pub fn devices_from_collected(root: &Path, collected: &Collected) -> Vec<Device> {
    let manifest = read_manifest(root);
    let authored = |key: &str| manifest.as_ref().and_then(|m| m.get(key)).is_some();
    let mut devices = Vec::new();
    let mut unauthored: BTreeSet<String> = BTreeSet::new();

    for (category, blocks) in collected {
        // A VISA category is its own type, so it names its template directly.
        // Everything else is one protocol family spread across several
        // categories — the four `cast_*` tabs are all Google Cast — so the
        // family names the template and one authored console serves the lot.
        // Category is tried FIRST so a single tab can still be specialised
        // without giving every other tab in the family a copy of the panel.
        let dtype = if authored(category) {
            category.clone()
        } else {
            let family = crate::discovered::family_of(category);
            if authored(family) {
                family.to_string()
            } else {
                unauthored.insert(category.clone());
                continue;
            }
        };

        for (block, fields) in blocks {
            let Some(prefix) = fields.get("_topic_prefix") else {
                continue;
            };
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
                write_topic: format!("{prefix}/Write"),
            });
        }
    }

    for category in unauthored {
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
