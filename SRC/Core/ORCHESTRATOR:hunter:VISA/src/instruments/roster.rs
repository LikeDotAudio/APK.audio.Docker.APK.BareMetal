// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The bench roster — what is INSTALLED, as against what answered today.
//!
//! Carved out of `instruments/mod.rs` under PLAN-343.01, which holds the seven
//! files the god-function work is breaking up. A CHILD module attached with
//! `#[path]` rather than a sibling, the same choice `discovered_publishing.rs`
//! made and for the same reason: `use super::*` reaches `Device`, `read_panel`
//! and the rest without a single `pub(crate)`, so the move widened no
//! visibility. A sibling would have needed five, which is a redesign wearing a
//! move's clothes.
//!
//! `pub(super)` on the two entry points and NOT wider. Private in a child is
//! reachable by the child alone; `pub(super)` restores exactly the reach these
//! had as private items of `mod.rs` -- that file and its descendants, which
//! includes `instruments_tests.rs` -- and adds nothing. The move is a move.
//!
//! A SCAN THAT MISSES A DEVICE IS A FACT ABOUT THE SCAN. The builder once took
//! the scan as the whole truth and deleted every folder not in it, so one pass
//! where a GPIB gateway did not enumerate took out eight multimeters, seven
//! supply modules and two loads, panels and all.
//!
//! Owns: where `bench.json` lives, the merge of a scan into it, the rule for
//! what counts as an instrument's serial, and the allocation of `Dev<n>` to a
//! device the record has never seen.
//! Must not: delete a row, or renumber one that is already listed.

use super::*;

/// The bench roster: what is INSTALLED, as opposed to what answered today.
const ROSTER: &str = "Core/Database/bench.json";

// Under the node, not the repository root: the two are a stack apart since the
// `APK:DOCKERS/` reorg, and only `node_directory` knows how to cross that. It was
// `backend_dir(root).join(ROSTER)` until 2026-09-05, which named a `backend/`
// level that dissolved on 2026-09-04 -- so the roster read as absent and the
// bench looked like it owned nothing.
pub(super) fn roster_path(root: &Path) -> PathBuf {
    crate::broker::node_directory(root).join(ROSTER)
}

/// Liveness, generated beside the roster it was merged against — PLAN-947.01.
///
/// `bench.json`'s own `_comment` names this file and, until this plan, nothing
/// wrote it: the roster is curated by hand, so live status has nowhere else to
/// go without burying an edit on the next scan. Not tracked — see `.gitignore`
/// and the note this plan added to `bench.json`'s `_comment` — because it is
/// overwritten on every merge, and a file that churns every pass is a merge
/// conflict waiting to happen in a checkout thirteen sessions share.
const STATE: &str = "Core/Database/state.json";

pub(super) fn state_path(root: &Path) -> PathBuf {
    crate::broker::node_directory(root).join(STATE)
}

/// The read-only probe that can tell a switched-off box from a missing one.
///
/// Not a lane and never will be — its own header rules that out, and the rule
/// is about GATING. This is not a gate: `state.json` is reported and never
/// asserted, exactly the posture the probe already holds, so its verdict is
/// allowed here where it is not allowed in `check.sh`.
const PROBE: &str = ".apk.scripts/probe_bench_addresses.py";

/// `resource -> verdict` from the probe, or empty when it cannot be run.
///
/// Empty is the ordinary answer, not the failure: the orchestrator usually runs
/// in a container with no checkout mounted and no ARP visibility, and a merge
/// there must cost nothing and say nothing extra. So every step is a graceful
/// absence — no script, not executable, no interpreter, a non-zero exit, output
/// that is not the JSON expected — and each one returns the empty map rather
/// than logging a complaint on a path that is normal.
///
/// Run under `timeout` when the coreutil is there, because this sits on the
/// merge and a probe that pings waits as long as the network does. Measured
/// 2026-09-10 against the 39 frames this tree draws: 12s wall.
fn probe_detail(root: &Path) -> HashMap<String, String> {
    let mut detail = HashMap::new();
    let script = root.join(PROBE);
    let Ok(metadata) = std::fs::metadata(&script) else {
        return detail;
    };
    if !metadata.is_file() {
        return detail;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o111 == 0 {
            return detail;
        }
    }
    let run = std::process::Command::new("timeout")
        .arg("120")
        .arg(&script)
        .arg("--json")
        .output()
        .or_else(|_| std::process::Command::new(&script).arg("--json").output());
    let Ok(output) = run else {
        return detail;
    };
    if !output.status.success() {
        return detail;
    }
    let Ok(report) = serde_json::from_slice::<Value>(&output.stdout) else {
        return detail;
    };
    let Some(rows) = report["instruments"].as_array() else {
        return detail;
    };
    for row in rows {
        if let (Some(resource), Some(verdict)) =
            (row["resource"].as_str(), row["verdict"].as_str())
        {
            detail.insert(resource.to_string(), verdict.to_string());
        }
    }
    detail
}

/// One row per resource this merge knows about, `status` drawn from
/// `contracts/tokens/state.json`'s vocabulary and nothing else.
///
/// `identified` (good) when the VISA sweep behind this merge answered the
/// resource THIS pass; `unknown` (kinda) otherwise. Not `offline`/`unresponsive`
/// (dead): `ROSTER`'s own doc comment rules that a scan that misses a device is
/// a fact about the scan, not a tested absence, and this merge is exactly that
/// scan.
///
/// EXCEPT FOR A ROW WITH NO ADDRESS AT ALL, which is `declared` (kinda) and is
/// PLAN-2080.01. Eight rows of `bench.json` name a resource no transport claims
/// -- two tape machines, a meter, the frame it sits in and four power resistors.
/// Nothing can be ARPed, no port opened, no `*IDN?` sent, so the sweep will miss
/// them on every pass for ever and `unknown` on them was permanent. That is the
/// wrong word twice over: in this file `unknown` means GO AND LOOK, something
/// changed, and beside a resistor it means nothing is wrong and nothing ever
/// could be. Two rows one word apart meaning opposite things is what a column of
/// nine identical `unknown`s cost an operator who had to know which eight to
/// ignore. `declared` is state.json's existing amber for a claim nobody has
/// checked, which is exactly what these are and all they will ever be, so no
/// fourth word was minted and the vocabulary is asked nothing new.
///
/// THE ROSTER DECLARES IT; THIS READER ONLY OBEYS. `addressable: false` is a
/// column of `bench.json`, not a prefix match on `ANALOG::`/`PASSIVE::` here --
/// a rule hidden in a reader is not a record, and the prefix is not the rule
/// anyway: `NMOS::WBS::32ME-N::DEV1` is no more VISA than these are and it is
/// reachable at 44.44.44.164. Absent means addressable, so the other forty rows
/// say nothing new. A row the SCAN appended cannot carry it: something answered
/// to get there. A TESTED absence is `probe_bench_addresses.py`'s to state, and since
/// PLAN-1025.01 its verdict rides along in `detail` where it can be had — but
/// in the probe's vocabulary, in an advisory field, never promoted into
/// `status`. The probe stays read-only and stays out of `check.sh`.
///
/// `checked` is an ISO-8601 stamp taken NOW, every call, so a consumer can tell
/// a live answer from one this merge is just carrying forward — PLAN-803.01
/// measured what reading state with no age costs.
///
/// `detail` is the one thing here that is NOT from the token — PLAN-1025.01.
/// `unknown` was five situations wearing one word: this scan missed a box that
/// answered a minute ago; the gateway in front of fifteen of them is down; the
/// box is off; the box is gone; the address is on a segment nothing here is
/// attached to. Each wants a different next action and the file could not tell
/// them apart. `probe_bench_addresses.py` already can, so its verdict is
/// carried verbatim in its own six-word vocabulary — `answers`, `gateway-only`,
/// `silent`, `absent`, `off-network`, `no-transport` — rather than a fourth
/// vocabulary being minted to hold it.
///
/// It is advisory and it is OPTIONAL: absent whenever the probe could not run,
/// which is every container. `status` stays the load-bearing column and stays
/// the token's two words, so `check.sh statewords` is asked nothing new.
///
/// Only an `unknown` row gets one. An `identified` row was answered by a VISA
/// transaction this pass, which is a stronger statement than any ARP result,
/// and pinning a second verdict beside it could only ever disagree with it --
/// and a `declared` row has no address for the probe to have had an opinion
/// about, so the probe's own vocabulary has no word for it either.
///
/// NOTHING IN THE BROWSER CAN READ THIS FILE, AND THE BUS IS THE ONLY ROUTE TO
/// IT. Written here it lands under `Core/Database/` inside the BareMetal
/// container, and the front end is served by a different container entirely.
/// Measured on this bench 2026-09-10, `docker inspect` on every running
/// container:
///
///   · `Node-BareMetal` mounts exactly two volumes -- `baremetal-state` at
///     `/var/lib/apkaudio` and `gui-frames` at `/app/FrontEnd/Gui_Frames` --
///     and `Core/Database/` is in NEITHER.
///   · No other running container mounts either volume, and `Storage-Portal`,
///     which serves the front end, has NO MOUNTS AT ALL.
///   · The one thing the two share is the broker: `Storage-Broker` is the only
///     one of the four on this bench bound to all interfaces (`0.0.0.0:1883`
///     and `0.0.0.0:9001`; the other three are loopback-only on 1884/1885 and
///     9002/9003), so this process reaches it at `127.0.0.1:1883` on the host
///     network and a browser reaches the same broker over websockets on 9001.
///
/// So a future bridge to the instrument strip is a RETAINED PUBLICATION of these
/// rows, not a fetch: the HTTP direction PLAN-1076.01 offered as its other
/// option asked `build_capture_points.py` to fold `status`/`checked` into
/// `interfaces.index.json`, and that generator went with `.apk.scripts/` in
/// `2240c51e5` while the index it built is not on disk under any name. That
/// direction is gone; this one is the one that exists.
///
/// WHAT IT WOULD STILL COST, so nobody starts it thinking it is free: a topic
/// family declared in `contracts/src/topics/tree.ts` (publishing one that is not
/// declared there is the whole of PLAN-133.01), and a rule for joining the RAW
/// VISA resource string this file writes -- `TCPIP::44.44.44.111::gpib7,11::INSTR`
/// -- to the slugged `44-44-44-111-gpib7-11` the front end has always seen. The
/// `resource_key()` that used to own that normalisation is deleted too, so the
/// rule has to be written down somewhere rather than reused.
fn write_state(
    root: &Path,
    out: &[Device],
    by_resource: &HashMap<String, Device>,
    unaddressable: &BTreeSet<String>,
) {
    let detail = probe_detail(root);
    let devices: Vec<Value> = out
        .iter()
        .map(|d| {
            // Something answering at the address is not enough: it has to be
            // THIS row's instrument. A roster row with a serial is identified
            // only by a live answer carrying that serial.
            let identified = by_resource
                .get(&d.resource)
                .is_some_and(|live| d.serial.is_empty() || real_serial(&live.serial) == d.serial);
            let status = if identified {
                "identified"
            } else if unaddressable.contains(&d.resource) {
                "declared"
            } else {
                "unknown"
            };
            // `resource` is where the instrument ANSWERED this pass only when
            // it did; otherwise it is the last address it was seen at, and the
            // row says so rather than presenting it as current.
            let mut row = json!({
                "resource": d.resource,
                "status": status,
                "checked": chrono::Utc::now().to_rfc3339(),
                "resource_is_current": identified,
            });
            if !d.serial.is_empty() {
                row["serial"] = json!(d.serial);
            }
            if status == "unknown" {
                if let Some(verdict) = detail.get(&d.resource) {
                    row["detail"] = json!(verdict);
                }
            }
            row
        })
        .collect();
    let document = json!({
        "_comment": "GENERATED on every merge — not hand-edited, not tracked. \
                     `status` is contracts/tokens/state.json's vocabulary and \
                     nothing else. `detail`, when present, is \
                     probe_bench_addresses.py's own verdict for an `unknown` \
                     row -- advisory, absent whenever the probe could not run. \
                     `declared` is a row bench.json marks `addressable: false`: \
                     no transport claims its resource, so no sweep can ever \
                     answer for it and `unknown` there would be permanent. \
                     See bench.json's _comment, PLAN-947.01, PLAN-1025.01 and \
                     PLAN-2080.01.",
        "devices": devices,
    });
    let path = state_path(root);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    match serde_json::to_string_pretty(&document) {
        Ok(text) => {
            let _ = std::fs::write(&path, text + "\n");
        }
        Err(e) => println!("[instrument-gui] could not write state.json: {e}"),
    }
}

/// What an instrument answers when it has no serial to give.
///
/// `*IDN?` on a 34401A behind a GPIB gateway returns `0` in the serial field,
/// and `0` is the query failing politely, not a serial. This bench has eight of
/// them, so trusting the field blindly would merge eight meters into one
/// instrument and give seven of them no topic at all.
///
/// The same list as `build_capture_points.py`'s `PLACEHOLDER_SERIALS` and
/// `services/visa_scan.rs`'s `serial_is_usable`, which is three copies of one
/// rule; they agree today and PLAN-788.01 holds putting them in one place.
const PLACEHOLDER_SERIALS: [&str; 9] = [
    "", "0", "00", "000000", "0000000000", "none", "n/a", "unknown", "null",
];

/// The instrument's own serial, or `""` when what it gave back is a placeholder.
///
/// A NON-EMPTY ANSWER IS AN IDENTITY CLAIM and is treated as one everywhere
/// below: two rows agreeing here are one box at two addresses, holding one
/// `Dev<n>` between them. An empty one falls back to the VISA resource, which
/// is unique by construction and joins nothing.
pub(super) fn real_serial(raw: &str) -> String {
    let trimmed = raw.trim();
    if PLACEHOLDER_SERIALS.iter().any(|p| trimmed.eq_ignore_ascii_case(p)) {
        return String::new();
    }
    trimmed.to_string()
}

/// What this device IS, for the purpose of holding a `Dev<n>`.
///
/// Its serial when it gave a real one, its VISA resource otherwise. See
/// `real_serial` for why the fallback is not optional.
fn identity_of(serial: &str, resource: &str) -> String {
    let serial = real_serial(serial);
    if serial.is_empty() { resource.to_string() } else { serial }
}

/// Everything the bench has, whether or not this scan found it — see the module
/// header for what that cost when it was not so.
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
///
/// AN APPENDED ROW TAKES A FREE INDEX, NEVER THE ONE IT ARRIVED WITH.
/// `Dev<n>` reaches here already stamped, by `Protocol-visa`'s
/// `resource_manager.rs`, as a per-`(category, model)` counter over ONE sweep's
/// enumeration order. Two sweeps therefore both start at zero: the meter behind
/// the GPIB gateway and the meter on the local card are both `DMM/34401A/Dev0`,
/// and appending that verbatim pinned one Write topic onto two boxes. Measured
/// 2026-09-07: **14 of the 30 `(type, model, dev)` keys in `bench.json` were
/// claimed by more than one row**, and **8 of the 28 Write topics in
/// `7_Device_Consoles` were claimed by two or three consoles** — every button
/// on the losing panel driving the winning instrument. PLAN-519.01.
///
/// So the index the scan supplies is a SUGGESTION, honoured only when it is
/// free. This is not renumbering: a listed row keeps its index for ever, and
/// only a device the record has never seen is given one.
///
/// TWO ADDRESSES INTO ONE BOX MUST STILL LAND ON ONE TOPIC. The 33210A answers
/// at `.160`, `.162` and `.171` and is one instrument, so its three rows share
/// `Dev0` on purpose — `Capture Points/…/Generator` files all three under
/// serial `MY48000299`. The roster records that with a `serial` column, and
/// rows agreeing on a serial are ONE identity here: they neither collide nor
/// consume two indices.
///
/// AND A FOUND DEVICE NOW CARRIES ITS SERIAL, so that join happens with no hand
/// edit. `Device` gained the field under PLAN-787.01 and the stamp carries it,
/// so a fourth address for the 33210A is filed under `MY48000299`'s existing
/// index instead of being appended as a fifth generator the operator then has
/// to marry up by typing the serial into two rows. `real_serial` is what keeps
/// that safe: eight 34401As on this bench all answer serial `0`, and joining on
/// that would have made them one meter with seven silent panels behind it.
// ---------------------------------------------------------------------------
// Which network a found instrument sits on
// ---------------------------------------------------------------------------

/// The kernel's own routing table. THE SOURCE IS A FILE AND NEVER A PROBE.
///
/// `bench.json` asks every addressed row to declare the CIDR its `host` sits
/// inside, and until PLAN-815.01 an appended row could not: it wrote an address
/// and no network, which is precisely the thing that column exists to surface.
/// The answer is already on this host — the sweep reached the instrument over
/// one of its own interfaces — so it is read out of `/proc/net/route` rather
/// than asked for over the wire. No packet, no DNS, no `ping`, and nothing that
/// waits: a merge runs on every scan and must cost nothing on a host that
/// happens to be far from the bench.
const ROUTES: &str = "/proc/net/route";

/// This host's directly-connected IPv4 networks as `(base, mask)`, or none at
/// all. An empty answer is ordinary rather than a failure — the orchestrator
/// usually runs in a container — and it lands as an absent `network` column,
/// which is the honest thing to write when nothing here knows.
pub(super) fn local_networks() -> Vec<(u32, u32)> {
    std::fs::read_to_string(ROUTES)
        .map(|table| parse_routes(&table))
        .unwrap_or_default()
}

/// Split out from the read so the parsing can be tested against a fixture
/// table: `/proc/net/route` on a build host says nothing about the bench.
pub(super) fn parse_routes(table: &str) -> Vec<(u32, u32)> {
    let mut networks: Vec<(u32, u32)> = Vec::new();
    for line in table.lines().skip(1) {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() < 8 {
            continue;
        }
        let (Some(destination), Ok(flags), Some(mask)) = (
            route_hex(fields[1]),
            u32::from_str_radix(fields[3], 16),
            route_hex(fields[7]),
        ) else {
            continue;
        };
        // RTF_UP and NOT RTF_GATEWAY: a network this host is ON, as against one
        // it merely knows a way to. An instrument behind a gateway is reached
        // over a route, and this host cannot name the network at the far end of
        // it -- which is why step 2 of PLAN-815.01 writes nothing there.
        if flags & 0x1 == 0 || flags & 0x2 != 0 {
            continue;
        }
        // The default route has a zero mask and is not a network.
        if mask == 0 {
            continue;
        }
        let entry = (destination & mask, mask);
        if !networks.contains(&entry) {
            networks.push(entry);
        }
    }
    networks
}

/// One `/proc/net/route` address field. The kernel prints the address as it
/// holds it -- network byte order reinterpreted as a native word -- so on a
/// little-endian host the four bytes come out of `%08X` reversed.
fn route_hex(field: &str) -> Option<u32> {
    let raw = u32::from_str_radix(field, 16).ok()?;
    Some(if cfg!(target_endian = "little") { raw.swap_bytes() } else { raw })
}

/// A dotted quad as a `u32`, or `None` for anything that is not one.
///
/// `None` is a real answer here and not an error: the second `::` field of a
/// VISA resource is a hostname as often as an address, and `GPIB0` is neither.
pub(super) fn parse_ipv4(text: &str) -> Option<u32> {
    let mut octets = [0u32; 4];
    let mut parts = text.split('.');
    for slot in octets.iter_mut() {
        let part = parts.next()?;
        if part.is_empty() || part.len() > 3 || !part.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        let value: u32 = part.parse().ok()?;
        if value > 255 {
            return None;
        }
        *slot = value;
    }
    if parts.next().is_some() {
        return None;
    }
    Some((octets[0] << 24) | (octets[1] << 16) | (octets[2] << 8) | octets[3])
}

/// The CIDR from `networks` that contains `host`, or `None`.
///
/// LONGEST PREFIX WINS, the same rule the kernel routes by: a host inside both
/// a /16 and a /24 belongs to the /24, and answering with the /16 would be a
/// CIDR that is true and not the one a person would have written.
pub(super) fn network_for(host: &str, networks: &[(u32, u32)]) -> Option<String> {
    let address = parse_ipv4(host)?;
    networks
        .iter()
        .filter(|(base, mask)| (address & mask) == *base)
        .max_by_key(|(_, mask)| mask.count_ones())
        .map(|(base, mask)| {
            format!(
                "{}.{}.{}.{}/{}",
                base >> 24 & 255,
                base >> 16 & 255,
                base >> 8 & 255,
                base & 255,
                mask.count_ones()
            )
        })
}

/// Where the instrument a roster row names is NOW, when this scan found it.
///
/// IDENTITY IS THE SERIAL, NOT THE ADDRESS. A DHCP reshuffle moved the 33210A
/// from .155 to .152 and put a Chromecast on .155; a roster keyed by address
/// went on saying ".155 is the generator". So a row with a real serial follows
/// the box: `Some(resource)` is the address the same serial (and model)
/// answered at this pass. `None` when it did not answer anywhere — the row's own
/// address is then only the LAST KNOWN one.
///
/// A row with no serial keeps its address as its identity, as before: there is
/// nothing to follow.
pub(super) fn current_resource_for(
    serial: &str,
    model: &str,
    found: &[Device],
) -> Option<String> {
    let serial = real_serial(serial);
    if serial.is_empty() {
        return None;
    }
    found
        .iter()
        .filter(|d| real_serial(&d.serial).eq_ignore_ascii_case(&serial))
        .find(|d| d.model.replace(' ', "_").eq_ignore_ascii_case(&model.replace(' ', "_")))
        .map(|d| d.resource.clone())
}

pub(super) fn merge_roster(root: &Path, found: &[Device]) -> Vec<Device> {
    let path = roster_path(root);
    let mut document = read_panel(&path).unwrap_or_else(|| json!({
        "schemaVersion": 1,
        "devices": [],
    }));

    let mut rows: Vec<Value> = document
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

    // `(type, model)` -> the indices already spoken for, and by which identity.
    // Identity is the serial where the row declares one and the VISA resource
    // otherwise, so three addresses on one serial hold ONE index between them
    // and two boxes can never hold the same one.
    let mut claimed: HashMap<(String, String), BTreeMap<u64, String>> = HashMap::new();
    // The inverse, and the thing that makes a second address free: identity ->
    // the index that identity already holds. A found device whose serial is
    // already on the bench takes THAT index rather than a fresh one.
    let mut held: HashMap<(String, String, String), u64> = HashMap::new();
    // Resources `bench.json` says have no address at all. Filled from the roster
    // rows below and read only by `write_state`.
    let mut unaddressable: BTreeSet<String> = BTreeSet::new();
    // Serials already given a Device this merge. A second row carrying the same
    // serial is an older address of the same box (the 33210A has three), and
    // it is one instrument: one Device, one folder, one Write topic.
    let mut emitted: BTreeSet<String> = BTreeSet::new();
    // Every resource a roster row names, BEFORE any relocation, so relocating
    // onto one of them is recognised as "it came back to a known address".
    let row_resources: BTreeSet<String> = rows
        .iter()
        .filter_map(|r| r.get("resource").and_then(|v| v.as_str()).map(str::to_string))
        .collect();
    let mut rows_changed = false;
    let networks = local_networks();
    // resource -> the serial the row at that address declares ("" for none).
    let mut row_serial_at: HashMap<String, String> = HashMap::new();

    for row in rows.iter_mut() {
        let (Some(resource), Some(dtype), Some(model)) = (
            row.get("resource").and_then(|v| v.as_str()).map(str::to_string),
            row.get("type").and_then(|v| v.as_str()).map(str::to_string),
            row.get("model").and_then(|v| v.as_str()).map(str::to_string),
        ) else {
            println!("[instrument-gui] roster row without resource/type/model — skipped");
            continue;
        };
        let (resource, dtype, model) = (resource.as_str(), dtype.as_str(), model.as_str());
        // AN EMPTY RESOURCE IS ITS OWN FAULT, and it used to be invisible.
        // A missing `resource` key is caught above; `"resource": ""` is not --
        // it is a `&str`, so it passed, and `bench.json` carried
        // `{"resource": "", "type": "Spectrum", "model": "unknown", "host": ""}`
        // for long enough to grow a console: a tab for a spectrum analyser, at
        // no address, with a Write topic nothing can be listening on because
        // there is no instrument for an agent to bind. It is not an
        // `addressable: false` row either -- that says "the record knows where
        // this is and knows you cannot reach it", and this says nothing at all.
        // `bench.json`'s own header rules it out: *the instruments this bench
        // HAS*. PLAN-879.01.
        //
        // SKIPPED RATHER THAN REPAIRED, like every other bad row here: the
        // roster is curated, and inventing an address for a row is how a
        // console gets bound to the wrong box. The line says what to do.
        if resource.is_empty() {
            println!("[instrument-gui] roster row {dtype}/{model} names no resource at all — \
                      skipped. A row with no address reaches nothing and its console's Write \
                      topic has no listener; give it a VISA resource in bench.json or delete \
                      the row. `addressable: false` is for a row whose address IS known.");
            continue;
        }
        listed.insert(resource.to_string());
        // Declared UNREACHABLE by the record — PLAN-2080.01, and see
        // `write_state`. Only `false` counts: a missing column and a `true` both
        // mean an ordinary addressable row, so the forty that say nothing keep
        // the behaviour they had.
        if row.get("addressable").and_then(|v| v.as_bool()) == Some(false) {
            unaddressable.insert(resource.to_string());
        }
        let device = row.get("dev").and_then(|v| v.as_u64()).unwrap_or(0);

        // The instrument is the authority on what it IS; the roster is the
        // authority on where it sits and what to call its topic.
        // Only the box that IS this row's instrument may speak for it: with a
        // serial on the row, a different serial at the same address is another
        // instrument that took the address, and it relabels nothing here.
        let row_serial = real_serial(row.get("serial").and_then(|v| v.as_str()).unwrap_or(""));
        row_serial_at.insert(resource.to_string(), row_serial.clone());
        let live_here = by_resource.get(resource).filter(|live| {
            row_serial.is_empty() || real_serial(&live.serial).eq_ignore_ascii_case(&row_serial)
        });
        let (dtype, model) = match live_here {
            Some(live) if live.model != model => {
                println!("[instrument-gui] {resource} is listed as {model} but answered \
                          {} — using the instrument's answer", live.model);
                (live.dtype.clone(), live.model.clone())
            }
            Some(live) => (live.dtype.clone(), live.model.clone()),
            None => (dtype.to_string(), model.to_string()),
        };

        // A row's identity: its serial if it declared a real one, else its
        // resource. `real_serial` and not a bare emptiness test — a row hand-
        // copied from a `*IDN?` answer can carry `0`, and joining eight meters
        // on that is the failure this rule exists to refuse.
        let mut serial = real_serial(row.get("serial").and_then(|v| v.as_str()).unwrap_or(""));
        // A row that never recorded a serial LEARNS it from the box answering
        // at its address, and from then on follows the serial, not the address.
        if serial.is_empty() {
            if let Some(live) = by_resource.get(resource) {
                let learned = real_serial(&live.serial);
                if !learned.is_empty() && live.model.replace(' ', "_") == model.replace(' ', "_") {
                    println!("[instrument-gui] {resource} {model} answered with serial {learned} — \
                              recorded in the roster; the row follows that serial from now on");
                    row["serial"] = json!(learned);
                    rows_changed = true;
                    serial = learned;
                }
            }
        }
        let identity = identity_of(&serial, resource);
        let key = (dtype.replace(' ', "_"), model.replace(' ', "_"));
        held.entry((key.0.clone(), key.1.clone(), identity.clone())).or_insert(device);
        match claimed.entry(key.clone()).or_default().entry(device) {
            std::collections::btree_map::Entry::Vacant(slot) => {
                slot.insert(identity);
            }
            std::collections::btree_map::Entry::Occupied(slot) if *slot.get() != identity => {
                // Never repaired here — the roster is curated and renumbering a
                // listed row moves a panel's topic under it. Reported, because
                // the alternative is two consoles quietly driving one box.
                println!("[instrument-gui] roster: {}/{} Dev{device} is claimed by both \
                          '{}' and '{identity}' — both consoles will drive one instrument; \
                          give one of them a free index in bench.json",
                         key.0, key.1, slot.get());
            }
            _ => {}
        }

        // ONE BOX, ONE DEVICE. A further row on a serial already emitted is an
        // older address of the same instrument; it stays in the file (rows are
        // never deleted) and is not a second console.
        if !serial.is_empty() && !emitted.insert(serial.to_ascii_uppercase()) {
            continue;
        }

        // WHERE IT IS NOW. The same serial answering elsewhere moves the row:
        // the file learns the new address, and the old one is not presented as
        // current anywhere. Only rewritten when the new address is not already
        // another row of the roster — returning to a known address needs no edit.
        let current = current_resource_for(&serial, &model, found);
        let resource_now = match current {
            Some(now) if now != resource => {
                if !row_resources.contains(&now) {
                    let host = now.split("::").nth(1).unwrap_or("").to_string();
                    println!("[instrument-gui] {model} serial {serial} moved {resource} -> {now} — \
                              roster row updated");
                    row["resource"] = json!(now);
                    row["host"] = json!(host);
                    match network_for(&host, &networks) {
                        Some(cidr) => row["network"] = json!(cidr),
                        None => {
                            if let Some(map) = row.as_object_mut() {
                                map.remove("network");
                            }
                        }
                    }
                    rows_changed = true;
                }
                listed.insert(now.clone());
                now
            }
            _ => resource.to_string(),
        };

        out.push(Device {
            dtype: dtype.replace(' ', "_"),
            model: model.replace(' ', "_"),
            resource: resource_now,
            serial: serial.clone(),
            write_topic: format!(
                "APK.audio/System/Protocols/visa/Device/{}/{}/Dev{device}/Write",
                dtype.replace(' ', "_"),
                model.replace(' ', "_")
            ),
        });
    }

    // Anything the scan turned up that the record has never seen.
    //
    // ONE RESOURCE IS ONE ROW, AND `listed` HAS TO GROW AS THIS LOOP RUNS.
    // It was only ever filled from the rows already on disk, so a resource the
    // record had never seen but that appeared TWICE in one sweep was appended
    // twice — and, since PLAN-519.01 gave each append a free index, twice under
    // two different `Dev<n>`, which is two consoles for one box. `by_resource`
    // above is a HashMap and had already collapsed the repeat for the type
    // lookup; this loop walks `found` itself and did not. Measured 2026-09-07:
    // 14 of the 52 rows in `bench.json` were the interface address
    // `TCPIP::44.44.44.222::gpib7` written over and over under four models.
    // PLAN-650.01.
    let mut appended = Vec::new();
    // Read once for the whole merge rather than per appended row: it is a file
    // read either way, and a sweep that finds nine new instruments should not
    // open `/proc/net/route` nine times.
    for d in found {
        let serial = real_serial(&d.serial);
        // Already on the bench under its serial (wherever the row said it was):
        // not new, whatever address it answered at.
        if !serial.is_empty() && emitted.contains(&serial.to_ascii_uppercase()) {
            continue;
        }
        // A listed address answering with a DIFFERENT serial than its row is a
        // different box that took the address — new, not the row's instrument.
        let listed_here = listed.contains(&d.resource);
        // ...unless the row there declares no serial: then the address is its
        // identity and this is that row's instrument (it learned the serial
        // above), exactly as before.
        if listed_here
            && (serial.is_empty() || row_serial_at.get(&d.resource).is_none_or(|s| s.is_empty()))
        {
            continue;
        }
        if !listed.insert(d.resource.clone()) && !listed_here {
            continue;
        }
        if !serial.is_empty() {
            emitted.insert(serial.to_ascii_uppercase());
        }
        let key = (d.dtype.clone(), d.model.clone());
        let identity = identity_of(&serial, &d.resource);
        let suggested = d
            .write_topic
            .rsplit('/')
            .nth(1)
            .and_then(|s| s.strip_prefix("Dev"))
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
        // THE SERIAL IS ASKED FIRST, and it is the only question that can hand
        // back an index that is already taken. A box the record knows under one
        // address answering at a second is not a new instrument, so it joins
        // rather than allocates — one identity, one `Dev<n>`, one Write topic,
        // with nobody typing a serial into two rows to make it so.
        let joined = held.get(&(key.0.clone(), key.1.clone(), identity.clone())).copied();
        let taken = claimed.entry(key.clone()).or_default();
        // The scan's index if it is free, else the lowest that is. See the
        // header: the sweep counts from zero per model and two sweeps collide.
        let device = match joined {
            Some(n) => {
                println!("[instrument-gui] {} {} at {} is serial {serial}, already on the \
                          bench as Dev{n} — filed as a second address for it, not a second box",
                         d.dtype, d.model, d.resource);
                n
            }
            None if taken.contains_key(&suggested) => {
                let mut n = 0;
                while taken.contains_key(&n) {
                    n += 1;
                }
                println!("[instrument-gui] {} {} at {} arrived as Dev{suggested}, which \
                          {} already holds — filed as Dev{n}",
                         d.dtype, d.model, d.resource, taken[&suggested]);
                n
            }
            None => suggested,
        };
        taken.insert(device, identity.clone());
        held.entry((key.0, key.1, identity)).or_insert(device);

        let mut placed = d.clone();
        placed.serial = serial.clone();
        placed.write_topic = format!(
            "APK.audio/System/Protocols/visa/Device/{}/{}/Dev{device}/Write",
            d.dtype, d.model
        );
        out.push(placed);
        let host = d.resource.split("::").nth(1).unwrap_or("");
        let mut row = json!({
            "resource": d.resource,
            "type": d.dtype,
            "model": d.model,
            "dev": device,
            "host": host,
        });
        // NO `network` RATHER THAN A GUESSED ONE. A wrong CIDR is a row that
        // passes "an addressed row declares a network" and fails "the network
        // contains the host", which is louder than the absence and harder to
        // read. So the absence is written, and said out loud, and a person
        // fills it in -- PLAN-815.01 step 2.
        match network_for(host, &networks) {
            Some(cidr) => {
                row["network"] = json!(cidr);
            }
            None => println!(
                "[instrument-gui] {} {} at {} — no interface on this host contains \
                 '{host}', so its new roster row carries no `network`; add the CIDR \
                 to bench.json by hand",
                d.dtype, d.model, d.resource
            ),
        }
        // Written down only when it is real: a `serial: ""` column on 38 rows
        // reads as "asked and answered nothing", which is the opposite of what
        // an absent column says, and `real_serial` would drop it on read anyway.
        if !serial.is_empty() {
            row["serial"] = json!(serial);
        }
        appended.push(row);
        println!("[instrument-gui] {} {} at {} is new — added to the bench roster",
                 d.dtype, d.model, d.resource);
    }

    if !appended.is_empty() || rows_changed {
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
        let fallback = found.to_vec();
        write_state(root, &fallback, &by_resource, &unaddressable);
        return fallback;
    }
    write_state(root, &out, &by_resource, &unaddressable);
    println!("[instrument-gui] roster: {} instrument(s) known, {} answered this scan",
             out.len(), found.len());
    out
}
