// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! WHERE THIS RUN PUBLISHES — the public broker first, the local one behind it.
//!
//! The bench has two brokers and has never had a policy about them. It had a
//! default (`--mqtt-host`, loopback since PLAN-35.03), a config file that named
//! a different one, and a shell watching a third — and the way you found out
//! which had won was by reading the log after the fact. This module is the one
//! place that decides, once, before anything is published, and says so out loud.
//!
//! THE ORDER, and it is deliberate:
//!
//!   1. THE OPERATOR. `--mqtt-host` / `MQTT_HOST` given on the command line is
//!      somebody saying where the data goes. It is not probed, not second
//!      guessed, and nothing below can overrule it. That property is what
//!      PLAN-35.03 was about and it survives intact.
//!
//!   2. THE PUBLIC BROKER, when the bench declares one (`public_host` in
//!      Protocol-mqtt/config.ini) and it answers a TCP connect inside
//!      PUBLIC_PROBE_TIMEOUT. This is the bench choosing to be visible from
//!      outside the building: the DataBus window's PUBLIC pane watches
//!      `APK.audio/#` on exactly this broker, and an agent that never publishes
//!      there is an agent that pane can never show as running.
//!
//!   3. THE LOCAL BROKER, when the public one does not answer. An outage
//!      becomes loopback traffic rather than no traffic.
//!
//! WHAT THIS COSTS, because it is the reverse of what Protocol-mqtt/config.ini
//! said until today and the reason it said it has not gone away. Publishing to
//! a public unauthenticated broker is a DISCLOSURE: the protocol configs carry
//! this shop's hostnames, addresses and ports, and retained means they persist
//! up there with no process keeping them alive. That is now an operator
//! decision rather than an accident — it happens because `public_host` is
//! declared in the ini, it is announced on every boot, and `--local-only` turns
//! it off. Host telemetry (this machine's hostname, CPU, RAM, load) is still
//! held back unless `--public-telemetry` says otherwise: see main.rs.
//!
//! The probe is a plain TCP connect and NOT an MQTT session. "Can I open a
//! socket to it" is the whole question at this point — a broker that accepts
//! the connection and then refuses CONNACK is a different failure, and rumqttc
//! reconnects on its own once the agents are up.

use std::fs;
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::time::Duration;

use apkaudio_contracts::topics::{MQTT_DEFAULT_PORT, MQTT_LOOPBACK_HOST};
use ini::Ini;

/// How long the public broker gets to answer before this run falls back.
///
/// Short on purpose: this runs before the agents start, so every millisecond
/// here is a millisecond the bench is not discovering anything. A broker across
/// the internet that cannot complete a handshake in two and a half seconds is
/// not one this run should wait on.
pub const PUBLIC_PROBE_TIMEOUT: Duration = Duration::from_millis(2500);

/// One broker address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    pub host: String,
    pub port: u16,
}

impl Endpoint {
    pub fn new(host: impl Into<String>, port: u16) -> Self {
        Self { host: host.into(), port }
    }
}

impl std::fmt::Display for Endpoint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}", self.host, self.port)
    }
}

/// How the address below came to be the address. On screen at boot, because a
/// broker chosen by policy and a broker chosen by an operator are not the same
/// kind of fact.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Chosen {
    /// `--mqtt-host` / `MQTT_HOST`. Nothing else was consulted.
    Operator,
    /// The declared public broker answered.
    Public,
    /// The declared public broker did not answer.
    LocalFallback,
    /// `--local-only`. The public broker was not probed.
    LocalOnly,
    /// No public broker is declared, so there was nothing to prefer.
    LocalUndeclared,
}

/// The decision, whole: where this run publishes and how it got there.
#[derive(Debug, Clone)]
pub struct Broker {
    pub at: Endpoint,
    pub how: Chosen,
    /// What the bench declares as its public broker, whether or not it answered.
    pub public: Option<Endpoint>,
    /// The broker on this box, which is where a fallback lands.
    pub local: Endpoint,
}

impl Broker {
    pub fn host(&self) -> &str {
        &self.at.host
    }

    pub fn port(&self) -> u16 {
        self.at.port
    }

    /// Is this run publishing somewhere anyone can subscribe to?
    ///
    /// `Chosen::Operator` is included when the address is not one this bench
    /// owns: an operator who points `--mqtt-host` at a public broker has made
    /// the same disclosure by hand, and the banner should say so either way.
    pub fn is_public(&self) -> bool {
        match self.how {
            Chosen::Public => true,
            Chosen::Operator => !crate::mqtt::broker_is_local(&self.at.host),
            _ => false,
        }
    }

    /// Said at boot, before a single publish. The one line that answers "where
    /// did this run's data actually go".
    pub fn announce(&self) {
        match self.how {
            Chosen::Operator => println!(
                "📡 [BROKER] {} — named by --mqtt-host/MQTT_HOST; no probe, no fallback.",
                self.at
            ),
            Chosen::Public => println!(
                "📡 [BROKER] {} — the declared PUBLIC broker answered; publishing there first. \
The bench's own broker {} is the fallback and is not published to on this run.",
                self.at, self.local
            ),
            Chosen::LocalFallback => println!(
                "📡 [BROKER] {} — the public broker {} did not answer in {}ms; fell back to local.",
                self.at,
                self.public.as_ref().map(|e| e.to_string()).unwrap_or_default(),
                PUBLIC_PROBE_TIMEOUT.as_millis()
            ),
            Chosen::LocalOnly => println!(
                "📡 [BROKER] {} — --local-only; the public broker was not contacted.",
                self.at
            ),
            Chosen::LocalUndeclared => println!(
                "📡 [BROKER] {} — no public_host declared in Protocol-mqtt/config.ini.",
                self.at
            ),
        }

        if self.is_public() {
            println!(
                "🌍 [BROKER] {} is PUBLIC and unauthenticated. Agent heartbeats, protocol \
configs (hostnames, addresses, ports) and discovered-device tables published by this run \
are readable by anyone and RETAINED. Host telemetry is held back unless --public-telemetry \
is given. --local-only keeps the whole run on the bench.",
                self.at.host
            );
        }
    }
}

/// The node this run belongs to — the directory `Core/`, `contracts/` and every
/// module crate are siblings under.
///
/// THIS WAS `backend_dir`, AND THE NAME WAS THE DEFECT. It resolved
/// `<stack>/backend`, a level that dissolved on 2026-09-04 when 6,505 files rose
/// one directory. Neither spelling it tried could reach the node anyway:
/// `tree_in_root` crosses `APK:PODS/` (or the image's `APK:DOCKERS/`) to a tree filed INSIDE a stack, and
/// `APK:BareMetal` IS the stack, so both candidates joined the name to itself and
/// the `unwrap_or_else` fallback answered on every bench. Every reader below it
/// then failed the way this module's comments say readers here always fail —
/// quietly, and in the boot log for a day:
///
///     ℹ️  [BROKER] no mqtt crate under ComProtocols; using the loopback.
///     🛑 [MQTT] /app/APK:BareMetal/backend/ComProtocols is not a directory
///
/// Zero protocol configs, zero statuses, and `select` reaching the loopback by
/// accident rather than by decision — which is the one property PLAN-35.03
/// exists to protect.
///
/// RESOLVED BY WHAT IT HOLDS, NOT BY WHERE IT SITS. Every earlier version named
/// a path and hoped. This one accepts a candidate only when it actually carries
/// a module folder — the same "holds any, not exists" rule
/// `protocol_census.read_tree` applies, and the reason the census could read the
/// tree on a bench where the publisher could not. A directory that kept the name
/// and lost the crates therefore loses to one that has them.
///
/// THE TWO UNDERSCORE-SPELLED CANDIDATES BELOW ARE DELIBERATE AND STAY COUNTED.
/// They are the pre-rename directory name, tried on purpose so a bench still
/// holding the old checkout resolves instead of falling through to the loopback.
/// They are also the ONLY two mentions of that name left in this tree, and
/// `check_baremetal_stale_paths.py` counts them: that ratchet must not judge
/// whether a mention is a defect (its own contract says so), so a mention kept
/// on purpose is declared HERE, beside the code, and never exempted in
/// `baremetal_module_facts.py:STALE_PATHS`. Delete these two lines when no bench
/// carries the old name, and lower the baseline in the same act. This comment
/// deliberately does not SPELL the name -- a note explaining two mentions must
/// not become a third one. PLAN-861.01.
pub fn node_directory(root: &Path) -> PathBuf {
    [
        root.to_path_buf(),
        root.join("APK:BareMetal"),
        root.join("APK_BareMetal"),
        // A source checkout: `<root>/APK:PODS/APK:BareMetal/SRC`. The
        // `CONTAINER_SPLIT` candidates below are the image's staged layout.
        // Today's checkout: `<root>/PODS/POD:THICK/BareMetal/SRC`.
        root.join(crate::CHECKOUT_SPLIT).join(crate::NODE_POD).join("BareMetal").join(crate::STACK_SOURCE),
        root.join(crate::LEGACY_CHECKOUT_SPLIT).join("APK:BareMetal").join(crate::STACK_SOURCE),
        // The same node one pod down, where a checkout keeps it since every
        // stack became its own repository: `<root>/APK:PODS/POD:APK_THICK/APK:BareMetal/SRC`.
        root.join(crate::LEGACY_CHECKOUT_SPLIT).join(PLUGIN_POD).join("APK:BareMetal").join(crate::STACK_SOURCE),
        root.join(crate::CONTAINER_SPLIT).join("APK:BareMetal"),
        // AND THE HALF OF THE STACK THE CRATES ARE IN. Every stack was cut into
        // `SRC/` and `Docker/` on 2026-09-10 and the module crates went with the
        // sources, so the candidate above kept its name and lost the crates —
        // which is exactly the case the header says loses to one that has them.
        // Tried after it, so a pre-split checkout still answers first. There is
        // no underscore-spelled twin of this line on purpose: a bench still
        // holding the old NAME predates the split and cannot hold this SHAPE.
        // PLAN-788.01.
        root.join(crate::CONTAINER_SPLIT).join("APK:BareMetal").join(crate::STACK_SOURCE),
        root.join(crate::CONTAINER_SPLIT).join("APK_BareMetal"),
    ]
    .into_iter()
    // A NODE THAT HOLDS NO MODULE IS STILL THE NODE. The plugin crates left it
    // for their own repositories (see `PLUGIN_POD`), so on a checkout the
    // BareMetal sources carry `Core/` and the roster's `Core/Database/` and not
    // one module folder — and "holds a module" alone rejected every candidate
    // and answered the image's path on a checkout. A `Core` workspace beside it
    // is the other thing only the node has.
    .find(|candidate| holds_a_module(candidate) || candidate.join("Core").join("Cargo.toml").is_file())
    .unwrap_or_else(|| root.join(crate::CONTAINER_SPLIT).join("APK:BareMetal"))
}

/// The pod every plugin, library and data stack sat in under the old split:
/// `<root>/APK:PODS/POD:APK/APK:plugin:DANTE/SRC`. Today's is `crate::NODE_POD`.
pub(crate) const PLUGIN_POD: &str = "POD:APK";

/// Folders inside a pod that GROUP stacks rather than being one: today's
/// `PODS/POD:THICK/plugin/PLUGIN:DANTE/SRC` and `PODS/POD:THICK/LIBRARY/lib:MQTT/SRC`.
/// Closed, like `STACK_PLANES`: the pod also holds `audio:komand` and
/// `clock:Heartbeat`, whose names read as `<Kind>:<token>` and which carry a
/// `config.ini`, and neither is a module.
const POD_GROUPS: [&str; 2] = ["plugin", "LIBRARY"];

/// Whether a pod carries a module in one of its stacks or stack groups.
fn pod_holds_a_module(pod: &Path) -> bool {
    holds_a_module(pod) || POD_GROUPS.iter().any(|group| holds_a_module(&pod.join(group)))
}

/// Every directory a module walk starts from: the node, then the plugin pod when
/// it holds a module and is not the node.
///
/// TWO ROOTS SINCE EVERY STACK BECAME ITS OWN REPOSITORY. The module crates moved
/// out of `APK:BareMetal/` to `APK:PODS/POD:APK/APK:{plugin,lib}:<NAME>/SRC`, a
/// sibling of the node rather than anything under it, so a walk from the node
/// alone found zero modules — the quiet failure this file has now explained four
/// times. The node stays first: the image stages its `config.ini`s under
/// `APK:DOCKERS/APK:BareMetal`, and that is still where it reads them.
pub fn module_roots(root: &Path) -> Vec<PathBuf> {
    let mut roots = vec![node_directory(root)];
    for split in crate::SPLITS {
        for pod_name in [crate::NODE_POD, PLUGIN_POD] {
            let pod = root.join(split).join(pod_name);
            if !roots.contains(&pod) && pod_holds_a_module(&pod) {
                roots.push(pod);
            }
        }
    }
    roots
}

/// The name a module folder is known by: its own, or — for a stack's `SRC/` —
/// the stack's. `APK:plugin:DANTE/SRC` is named `APK:plugin:DANTE`.
pub fn module_name(path: &Path) -> Option<&str> {
    let own = path.file_name()?.to_str()?;
    if own == crate::STACK_SOURCE {
        return path.parent()?.file_name()?.to_str();
    }
    Some(own)
}

/// A module folder: a name the taxonomy recognises and a `config.ini` in it.
fn is_module(path: &Path) -> bool {
    module_name(path).and_then(protocol_token).is_some() && path.join("config.ini").is_file()
}

/// Whether `directory` carries at least one `<Kind><sep><token>/config.ini` —
/// directly, or as a stack's `<stack>/SRC/config.ini`.
fn holds_a_module(directory: &Path) -> bool {
    let Ok(entries) = fs::read_dir(directory) else {
        return false;
    };
    entries.flatten().any(|entry| {
        let path = entry.path();
        is_module(&path) || is_module(&path.join(crate::STACK_SOURCE))
    })
}

/// Never descended into by the module walk. None of these can be a module
/// folder or contain one, so skipping them changes only how long the answer
/// takes — which matters now the walk starts at a pod holding every stack's
/// build output. `protocol_census.NEVER_A_GROUP` is the same list.
const NEVER_A_GROUP: [&str; 3] = ["target", "node_modules", "__pycache__"];

/// How far below the node a module crate is allowed to sit.
///
/// Three, and each level was learned rather than chosen. The node root is 1;
/// a GROUP folder — `Protocol/`, `AUDIO/`, `CLOCK/` — puts its crates at 2;
/// `Vendors/<vendor>/` puts its crates at 3. Measured on 2026-09-07, depth 4
/// holds no module and never has.
///
/// `Vendors/Google/Discovery:ChromeCast` is the single busiest module on this
/// bus — 150 retained topics — and until 2026-09-05 neither the publisher nor
/// the census could see it, because both walked exactly one level under the
/// node. The census reported it, and `appletv` beside it, as
/// `on-the-bus-not-in-the-tree`: a module publishing from a folder that was
/// there all along. That was repaired by hard-coding `Vendors` as a second
/// depth, and the hard-coding is what failed next.
const MAX_MODULE_DEPTH: usize = 5;

/// Every module folder this node carries, in a stable order.
///
/// A DEPTH, NOT A LIST OF NAMED TREES. A module is a crate directory holding a
/// `config.ini` whose name the taxonomy recognises. Everything else that is a
/// directory is a GROUP, and this walk descends through groups to
/// `MAX_MODULE_DEPTH` rather than naming them.
///
/// It was `node root, plus the one folder called Vendors` until 2026-09-07, and
/// that spelling went quiet twice in three days for the same reason
/// `protocol_token` above went quiet three times. `Audio:*` and `CLOCK:PTP`
/// moved into `AUDIO/` and `CLOCK/` on 2026-09-04 and `Protocol-*` into
/// `Protocol/` on 2026-09-07; each move dropped its crates out of this walk
/// with no error anywhere, because a directory whose modules have gone one
/// level down reads exactly like a directory that never had any. Measured at
/// the moment of repair: this function returned **5** module folders — the
/// five `Discovery:*` crates that had not moved yet — where the tree holds
/// **23**. Eighteen crates' `config.ini` stopped being published to
/// `<topic>/config`, and the shell's Listening column stopped having anything
/// to read.
///
/// A group folder is not a module and cannot become one by accident: it needs
/// a name the closed taxonomy in `KIND_PREFIXES` recognises AND a `config.ini`
/// beside it. `Modules:ESP32/` and `Instruments:VISA/` are groups today for
/// the second reason and would still be groups under a kind prefix.
///
/// Sorted at every level, and modules ahead of the groups beside them, so two
/// benches serving the same commit publish the same list in the same order —
/// `read_dir` order is a fact about a filesystem, not about this repository.
pub fn module_dirs(root: &Path) -> Vec<PathBuf> {
    fn modules_in(directory: &Path, depth: usize, out: &mut Vec<PathBuf>) {
        let Ok(entries) = fs::read_dir(directory) else {
            return;
        };
        let mut children: Vec<PathBuf> = entries
            .flatten()
            .filter(|entry| {
                entry.file_name().to_str().is_some_and(|name| {
                    !name.starts_with('.') && !NEVER_A_GROUP.contains(&name)
                })
            })
            .map(|entry| entry.path())
            .filter(|path| path.is_dir())
            .collect();
        children.sort();

        let (modules, groups): (Vec<PathBuf>, Vec<PathBuf>) =
            children.into_iter().partition(|path| is_module(path));
        // IN A POD, ONLY A STACK IS A MODULE. `PODS/POD:THICK/audio:komand` has a
        // `config.ini` beside it and a name `protocol_token` reads as the kind
        // `Audio` — it is the definition plane, which the old `APK:audio:komand`
        // spelling kept out by its prefix alone.
        let pod_level = directory
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("POD:"));
        out.extend(modules.into_iter().filter(|path| {
            !pod_level || module_name(path).and_then(stack_token).is_some()
        }));

        if depth + 1 >= MAX_MODULE_DEPTH {
            return;
        }
        // A POD IS DESCENDED ONLY THROUGH ITS MODULE STACKS. It also holds the
        // static site, whose `APK:OS/Footer/clock-faces` and
        // `APK:OS/Header/audio-toggle` are kind-prefixed names inside the depth
        // bound — groups today only because neither carries a `config.ini`.
        // `protocol_census.scan_root` applies the same filter.
        let in_pod = directory
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("POD:"));
        for group in groups {
            let name = group.file_name().and_then(|n| n.to_str()).unwrap_or_default();
            if in_pod && stack_token(name).is_none() && !POD_GROUPS.contains(&name) {
                continue;
            }
            modules_in(&group, depth + 1, out);
        }
    }

    let mut modules = Vec::new();
    for start in module_roots(root) {
        modules_in(&start, 0, &mut modules);
    }
    modules
}

/// The kind prefixes a module folder may carry, and the taxonomy is CLOSED.
///
/// THE ONE COPY. `protocol_census.module_walk_rules()` READS THIS LINE and
/// `MAX_MODULE_DEPTH` above it out of this file at run time rather than holding
/// a second copy, and hard-fails if either stops parsing — so this declaration
/// and that walk cannot drift apart the way they did between 2026-09-07 and
/// 2026-09-10, when the census saw 11 of 29 crates and reported six of the
/// missing eighteen as strangers on the bus (PLAN-951.01). The census keeps its
/// own prefix -> kind MAPPING, which this list does not carry, and writes the
/// difference into its document when the two sets stop matching.
///
/// The two instruments are read against each other on every bench, so a prefix
/// in one and not the other is a module that one of them can see and the other
/// reports as missing — which is exactly how `Discover:printers` came to publish
/// 18 topics from a folder the census said did not exist. A new kind added here
/// reaches the census on its next run; a new kind that needs a KIND rather than
/// just a prefix is still an edit in both files.
const KIND_PREFIXES: [&str; 6] = ["Protocol", "Discovery", "Audio", "CLOCK", "apkaudio", "oaCom"];

/// The planes a STACK name may carry and still be a module: `APK:<plane>:<NAME>`.
///
/// A stack is its own repository — `APK:plugin:DANTE/SRC/config.ini` — and its
/// name is not `<Kind><sep><token>`: the first separator leaves `APK` as the
/// prefix, which no kind names, so every plugin read as a stranger. The token is
/// what follows the SECOND colon. Closed like `KIND_PREFIXES` and for the same
/// reason: `APK:audio:komand` is the definition plane, `APK:data:*` carries data
/// and no config contract, and `APK:plugins:Build` is the builder; none of them
/// may be published as a module. `protocol_census.module_walk_rules()` reads this
/// line too.
const STACK_PLANES: [&str; 2] = ["plugin", "lib"];

/// `APK:plugin:DANTE` -> `DANTE`, or `None` when the name is not a module stack.
///
/// The `APK:` in front is optional since the stacks dropped it (`PLUGIN:DANTE`,
/// `lib:MQTT`); the plane list is what keeps `audio:komand` out either way.
fn stack_token(dir_name: &str) -> Option<&str> {
    let (plane, token) = dir_name.strip_prefix("APK:").unwrap_or(dir_name).split_once(':')?;
    if token.is_empty() {
        return None;
    }
    STACK_PLANES
        .iter()
        .any(|known| known.eq_ignore_ascii_case(plane))
        .then_some(token)
}

/// The protocol a module folder is for, or `None` if it is not a module at all.
///
/// THE PREFIX IS NOT THE IDENTITY, and matching it literally has now failed
/// three times. The folders were `oaCom*`, then `apkaudio-*`, then `Protocol-*`
/// (091bcc9f, 2026-09-02), then `Audio:`/`CLOCK:`/`Discovery:` (2026-09-04) --
/// and on each rename every reader that tested the old spelling went QUIET
/// rather than loud: `publish_protocol_configs` published zero configs to a bus
/// the shell reads its Listening column off, `/api/config` answered 404 for all
/// 22 crates that have a config.ini, `endpoints_from_ini` silently fell back to
/// the loopback, and the SQL capture read no ini. Nothing logged a path that had
/// moved, because a loop that matches nothing looks exactly like a directory
/// with nothing in it.
///
/// So the token AFTER the first separator is what identifies a crate here. It is
/// the half that has never changed, it is what the panel sends and what the
/// topic is addressed by, and it survives the next rename of the half in front
/// of it.
///
/// BOTH SEPARATORS, AND THE FIRST ONE WINS. The 2026-09-04 flatten moved four
/// prefixes onto `:` and left the rest on `-`, so a reader that knew only one of
/// them saw half the tree. The FIRST separator, because `Protocol-AVB-Milan` is
/// one module named `AVB-Milan` and not a module named `Milan` filed under a
/// prefix of `Protocol-AVB`.
pub fn protocol_token(dir_name: &str) -> Option<&str> {
    if let Some(token) = stack_token(dir_name) {
        return Some(token);
    }
    let cut = dir_name.find(['-', ':'])?;
    let (prefix, proto) = (&dir_name[..cut], &dir_name[cut + 1..]);
    if proto.is_empty() {
        return None;
    }
    // Named rather than open-ended: an arbitrary `<word><sep><word>` folder
    // dropped in here is not a module crate, and guessing that it is would
    // publish a config for something that has none. Case-folded because the
    // taxonomy itself is not consistently cased -- `CLOCK:PTP` beside
    // `Audio:Dante` -- and a shift key is not a kind.
    KIND_PREFIXES
        .iter()
        .any(|kind| kind.eq_ignore_ascii_case(prefix))
        .then_some(proto)
}

/// The module crate folder for `proto`, whatever the folders happen to be
/// called today.
///
/// Case-folded on both sides because the panel's token is lower case (`dnssd`,
/// `smpte2138`) and several folders are not (`Audio:Dante`, `CLOCK:PTP`,
/// `Discovery:ChromeCast`). Current spellings win over legacy ones, and that
/// tie-break is DEFENSIVE RATHER THAN LOAD-BEARING as of PLAN-267.01:
/// `apkaudio-MacLookup/` is gone from disk, but the mechanism that put it there
/// can put it back. `apkaudio-maclookup`'s cache path is `env!(
/// "CARGO_MANIFEST_DIR")` — baked at compile time — and `persist()` calls
/// `create_dir_all` on it, so any binary linked against a pre-091bcc9f rlib
/// RECREATES the legacy folder the next time it writes a vendor. That is how the
/// folder came back on 2026-09-02, four days after a clean `R100` rename. A
/// legacy directory here is therefore a live process's droppings, never the
/// crate, and must never win the lookup.
pub fn protocol_crate_dir(root: &Path, proto: &str) -> Option<PathBuf> {
    let wanted = proto.to_lowercase();

    let mut legacy = None;
    for path in module_dirs(root) {
        let Some(name) = module_name(&path) else {
            continue;
        };
        let Some(token) = protocol_token(name) else {
            continue;
        };
        if token.to_lowercase() != wanted {
            continue;
        }
        // `apkaudio-` and `oaCom` are the two dead prefixes the taxonomy still
        // accepts; everything else on it is current.
        if !(name.starts_with("apkaudio-") || name.starts_with("oaCom")) {
            return Some(path);
        }
        legacy.get_or_insert(path);
    }
    legacy
}

/// What the bench's own ini says about its two brokers.
///
/// Returns the LOCAL endpoint and, if one is declared, the PUBLIC one.
///
/// A non-local `host` is NOT adopted. That line is the bench describing the
/// broker it owns; when it names somewhere else it is either a mistake or the
/// PLAN-35.03 defect coming back, and adopting it silently is exactly how a run
/// told to stay on the bench ended up on a public server. Saying "my public
/// broker is X" is what `public_host` is for, and it is a different sentence.
pub fn endpoints_from_ini(root: &Path) -> (Endpoint, Option<Endpoint>) {
    let mut local = Endpoint::new(MQTT_LOOPBACK_HOST, MQTT_DEFAULT_PORT);
    let mut public = None;

    let Some(path) = protocol_crate_dir(root, "mqtt").map(|d| d.join("config.ini")) else {
        println!("\u{2139}\u{fe0f}  [BROKER] no mqtt module crate under {}; using the loopback.", node_directory(root).display());
        return (local, public);
    };

    let Ok(conf) = Ini::load_from_file(&path) else {
        println!("ℹ️  [BROKER] {} not readable; using the loopback.", path.display());
        return (local, public);
    };
    let Some(section) = conf.section(Some("mqtt")) else {
        return (local, public);
    };

    if let Some(port) = section.get("tcp_port").and_then(|p| p.parse::<u16>().ok()) {
        local.port = port;
    }
    if let Some(host) = section.get("host").map(str::trim).filter(|h| !h.is_empty()) {
        if crate::mqtt::broker_is_local(host) {
            local.host = host.to_string();
        } else {
            println!(
                "🛑 [BROKER] {} names host {host} under [mqtt], which is not a broker this \
bench owns. That key is the LOCAL broker; ignoring it and using {}. Declare a public \
broker as `public_host` if that is what was meant.",
                path.display(),
                local.host
            );
        }
    }

    if let Some(host) = section.get("public_host").map(str::trim).filter(|h| !h.is_empty()) {
        let port = section
            .get("public_tcp_port")
            .and_then(|p| p.parse::<u16>().ok())
            .unwrap_or(MQTT_DEFAULT_PORT);
        public = Some(Endpoint::new(host, port));
    }

    (local, public)
}

/// Can a socket be opened to this address inside the timeout?
///
/// Resolution is part of the answer and part of the cost: a name that does not
/// resolve is a broker that cannot be reached, and the resolver's own timeout
/// bounds the wait before `connect_timeout` ever runs.
pub fn reachable(endpoint: &Endpoint, timeout: Duration) -> bool {
    let Ok(addrs) = (endpoint.host.as_str(), endpoint.port).to_socket_addrs() else {
        return false;
    };
    for addr in addrs {
        if TcpStream::connect_timeout(&addr, timeout).is_ok() {
            return true;
        }
    }
    false
}

/// The decision itself, with the network held at arm's length so it can be
/// tested without one.
pub fn decide(
    operator: Option<Endpoint>,
    public: Option<Endpoint>,
    local: Endpoint,
    local_only: bool,
    probe: impl Fn(&Endpoint) -> bool,
) -> Broker {
    if let Some(at) = operator {
        return Broker { at, how: Chosen::Operator, public, local };
    }

    if local_only {
        return Broker { at: local.clone(), how: Chosen::LocalOnly, public, local };
    }

    match public.clone() {
        None => Broker { at: local.clone(), how: Chosen::LocalUndeclared, public, local },
        Some(candidate) => {
            if probe(&candidate) {
                Broker { at: candidate, how: Chosen::Public, public, local }
            } else {
                Broker { at: local.clone(), how: Chosen::LocalFallback, public, local }
            }
        }
    }
}

/// The decision as this run makes it: the ini for the two addresses, the flags
/// for the operator's word, and a real socket for the probe.
pub fn select(root: &Path, args: &crate::cli::Args, host_from_operator: bool) -> Broker {
    let (mut local, public) = endpoints_from_ini(root);

    // A port given on the command line applies to the local broker too — the
    // operator naming 1884 means 1884, wherever this ends up pointing.
    if args.mqtt_port != MQTT_DEFAULT_PORT {
        local.port = args.mqtt_port;
    }

    let operator = host_from_operator
        .then(|| Endpoint::new(args.mqtt_host.trim(), args.mqtt_port));

    let public = args
        .public_host
        .as_deref()
        .map(str::trim)
        .filter(|h| !h.is_empty())
        .map(|h| Endpoint::new(h, args.public_port))
        .or(public);

    decide(operator, public, local, args.local_only, |endpoint| {
        println!("🔎 [BROKER] probing the public broker {endpoint} …");
        reachable(endpoint, PUBLIC_PROBE_TIMEOUT)
    })
}

#[cfg(test)]
mod broker_choice_tests {
    use super::*;

    fn local() -> Endpoint {
        Endpoint::new("127.0.0.1", 1883)
    }

    fn public() -> Endpoint {
        Endpoint::new("test.mosquitto.org", 1883)
    }

    /// The whole point of the change: reachable public wins, every time.
    #[test]
    fn the_public_broker_is_preferred_when_it_answers() {
        let choice = decide(None, Some(public()), local(), false, |_| true);
        assert_eq!(choice.how, Chosen::Public);
        assert_eq!(choice.at, public());
        assert!(choice.is_public());
    }

    /// And the other half of it: an outage is loopback traffic, not silence.
    #[test]
    fn an_unreachable_public_broker_falls_back_to_local() {
        let choice = decide(None, Some(public()), local(), false, |_| false);
        assert_eq!(choice.how, Chosen::LocalFallback);
        assert_eq!(choice.at, local());
        assert!(!choice.is_public());
    }

    /// PLAN-35.03's property, unchanged: an explicit host is not a preference
    /// to be weighed against a policy. It is the answer.
    #[test]
    fn an_explicit_operator_host_is_never_probed_or_overruled() {
        let probed = std::cell::Cell::new(false);
        let choice = decide(
            Some(Endpoint::new("10.0.0.9", 1883)),
            Some(public()),
            local(),
            false,
            |_| {
                probed.set(true);
                true
            },
        );
        assert_eq!(choice.how, Chosen::Operator);
        assert_eq!(choice.at.host, "10.0.0.9");
        assert!(!probed.get(), "the public broker must not be probed when the operator has said");
        assert!(!choice.is_public(), "10.0.0.9 is a broker the bench owns");
    }

    #[test]
    fn local_only_does_not_touch_the_public_broker() {
        let probed = std::cell::Cell::new(false);
        let choice = decide(None, Some(public()), local(), true, |_| {
            probed.set(true);
            true
        });
        assert_eq!(choice.how, Chosen::LocalOnly);
        assert_eq!(choice.at, local());
        assert!(!probed.get(), "--local-only must not open a socket to a public broker");
    }

    #[test]
    fn a_bench_that_declares_no_public_broker_stays_home() {
        let choice = decide(None, None, local(), false, |_| true);
        assert_eq!(choice.how, Chosen::LocalUndeclared);
        assert_eq!(choice.at, local());
    }

    /// An operator who points --mqtt-host at a public broker has disclosed by
    /// hand, and the banner must still say so.
    #[test]
    fn an_operator_named_public_host_still_reads_as_public() {
        let choice = decide(Some(public()), None, local(), false, |_| false);
        assert!(choice.is_public());
    }
}

#[cfg(test)]
mod ini_reading_tests {
    use super::*;

    fn write_ini(dir: &Path, body: &str) {
        let path = dir.join("APK:BareMetal/Protocol-mqtt");
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(path.join("config.ini"), body).unwrap();
    }

    /// The repository this crate is compiled out of — now the program's own
    /// answer rather than a second copy of it. `cargo test` runs with `cwd` set
    /// to the crate directory, which is exactly the launch these tests are
    /// about, so reading it through `crate::repository_root` is also the proof.
    use crate::repository_root;

    fn scratch(name: &str) -> PathBuf {
        let directory = std::env::temp_dir().join(format!("apk-broker-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).unwrap();
        directory
    }

    #[test]
    fn a_declared_public_broker_is_read() {
        let directory = scratch("declared");
        write_ini(&directory, "[mqtt]\nhost = 127.0.0.1\ntcp_port = 1883\npublic_host = test.mosquitto.org\npublic_tcp_port = 1883\n");
        let (local, public) = endpoints_from_ini(&directory);
        assert_eq!(local, Endpoint::new("127.0.0.1", 1883));
        assert_eq!(public, Some(Endpoint::new("test.mosquitto.org", 1883)));
        let _ = std::fs::remove_dir_all(&directory);
    }

    /// The PLAN-35.03 defect, tested where it now lives: `host` naming a public
    /// broker is a mistake, not a declaration, and must not be adopted.
    #[test]
    fn a_public_host_under_the_local_key_is_refused() {
        let directory = scratch("misplaced");
        write_ini(&directory, "[mqtt]\nhost = test.mosquitto.org\ntcp_port = 1883\n");
        let (local, public) = endpoints_from_ini(&directory);
        assert_eq!(local.host, MQTT_LOOPBACK_HOST);
        assert_eq!(public, None);
        let _ = std::fs::remove_dir_all(&directory);
    }

    /// THE TEST THAT WOULD HAVE CAUGHT 091bcc9f, and the reason the two above
    /// it did not: they write the ini themselves, so they only ever prove the
    /// reader agrees with the test about where the file is. Both were green
    /// through the whole window in which `endpoints_from_ini` read nothing at
    /// all. This one asks the REPOSITORY instead, and a folder rename moves the
    /// answer under it.
    #[test]
    fn every_protocol_crate_in_this_repository_resolves_by_its_token() {
        let root = repository_root();
        let modules = module_dirs(&root);
        assert!(
            !modules.is_empty(),
            "{} holds no module crate -- this test is asserting against the real tree",
            node_directory(&root).display()
        );

        let mut found = 0usize;
        for path in &modules {
            let name = module_name(path).unwrap();
            let token = protocol_token(name)
                .unwrap_or_else(|| panic!("{name} was walked as a module and carries no token"));
            found += 1;
            let resolved = protocol_crate_dir(&root, token)
                .unwrap_or_else(|| panic!("{name} declares token `{token}` and did not resolve"));
            assert!(resolved.is_dir(), "{} is not a directory", resolved.display());
        }

        // A floor, not an equality: crates get added. Zero is the failure this
        // exists to name -- a loop that matches nothing reads as an empty tree.
        assert!(found >= 20, "only {found} protocol crates matched; the folder naming has moved again");
    }

    /// The mqtt crate specifically, because `endpoints_from_ini` is the one
    /// reader that names a single crate rather than sweeping the folder.
    #[test]
    fn the_mqtt_crate_resolves_and_carries_the_ini_the_broker_reads() {
        let ini = protocol_crate_dir(&repository_root(), "mqtt")
            .expect("no mqtt module crate at the node root")
            .join("config.ini");
        assert!(ini.is_file(), "{} is missing", ini.display());
    }

    /// THE DEFECT ITSELF, and `cargo test` reproduces the launch for free:
    /// a test binary runs with `cwd` set to the crate directory, which is
    /// exactly how `rust.py` starts the orchestrator. A root read from there
    /// built `<crate>/APK:BareMetal/backend/ComProtocols`, a path that has
    /// never existed, and every reader below it failed quietly (PLAN-285.01).
    #[test]
    fn the_root_is_the_repository_and_not_the_directory_this_was_started_in() {
        let working = std::env::current_dir().unwrap();
        // The module WALK, not the node alone: the crates are in the plugin pod
        // beside the node since every stack became a repository, and the node
        // on a checkout holds none of them.
        if !module_dirs(&working).is_empty() {
            // Started from the repository root, so both answers agree and there
            // is nothing here to tell apart. Not a failure -- the launcher is
            // simply not the one this test is about.
            return;
        }
        let root = repository_root();
        assert_ne!(root, working);
        assert!(
            !module_dirs(&root).is_empty(),
            "{:?} hold no module crate; the root did not survive the launch",
            module_roots(&root)
        );
    }

    /// Both spellings of MacLookup are on disk after 091bcc9f. The live one wins.
    #[test]
    fn a_current_folder_outranks_a_legacy_one_of_the_same_token() {
        let directory = scratch("both-spellings");
        let node = directory.join("APK:BareMetal");
        for folder in ["apkaudio-fake", "Protocol-fake"] {
            std::fs::create_dir_all(node.join(folder)).unwrap();
            std::fs::write(node.join(folder).join("config.ini"), "[fake]\n").unwrap();
        }
        assert_eq!(protocol_crate_dir(&directory, "fake"), Some(node.join("Protocol-fake")));
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn a_folder_that_is_not_a_protocol_crate_yields_no_token() {
        assert_eq!(protocol_token("Protocol-mqtt"), Some("mqtt"));
        assert_eq!(protocol_token("Protocol-AVB-Milan"), Some("AVB-Milan"));
        assert_eq!(protocol_token("apkaudio-MacLookup"), Some("MacLookup"));
        assert_eq!(protocol_token("target"), None);
        assert_eq!(protocol_token("Cargo.lock"), None);
        assert_eq!(protocol_token("Protocol-"), None);
        // Not open-ended: an arbitrary hyphenated folder is not a protocol.
        assert_eq!(protocol_token("some-other-thing"), None);
    }

    /// The 2026-09-04 flatten, which moved four kinds onto `:` and left the rest
    /// on `-`. A reader that knew one separator saw half the tree, and the half
    /// it could not see published 493 retained topics.
    #[test]
    fn a_colon_is_as_good_a_separator_as_a_hyphen() {
        assert_eq!(protocol_token("Audio:AES70"), Some("AES70"));
        assert_eq!(protocol_token("CLOCK:PTP"), Some("PTP"));
        assert_eq!(protocol_token("Discovery:dnssd"), Some("dnssd"));
        assert_eq!(protocol_token("Discovery:ChromeCast"), Some("ChromeCast"));
        // The kind is case-folded; the token is not, because it is a topic.
        assert_eq!(protocol_token("clock:PTP"), Some("PTP"));
        // The taxonomy stays closed. `APK:audio:komand` is the definition plane
        // and not a wire protocol, `Storage:MQTT` is a Python agent, and
        // `Baremetal:Manager` is this node's supervisor -- none of them has a
        // module's config.ini contract and none may be published as one.
        assert_eq!(protocol_token("APK:audio:komand"), None);
        assert_eq!(protocol_token("Storage:MQTT"), None);
        assert_eq!(protocol_token("Baremetal:Manager"), None);
        assert_eq!(protocol_token("Audio:"), None);
    }

    /// THE NODE IS THE DIRECTORY THAT HOLDS THE CRATES, and a directory that
    /// kept the name and lost them is not it. Both halves are asserted here,
    /// because the old `backend_dir` passed the first and there was no second:
    /// it returned a path whose only qualification was its spelling, and that
    /// path had been empty since the flatten.
    #[test]
    fn the_node_is_the_directory_that_holds_the_crates() {
        let directory = scratch("node-dir");
        let node = directory.join("APK:BareMetal");
        std::fs::create_dir_all(node.join("Protocol-mqtt")).unwrap();
        std::fs::write(node.join("Protocol-mqtt/config.ini"), "[mqtt]\n").unwrap();
        assert_eq!(node_directory(&directory), node);

        // The same tree one stack across AND one level down, which is where a
        // checkout keeps it since the stacks were cut into `SRC/` and `Docker/`.
        // The fixture builds the shape the expectation names: it used to write
        // the crate at the pre-split level and then assert the post-split
        // answer, so it asked `node_directory` for a directory that holds no
        // crates -- which is the one thing this test exists to refuse.
        // PLAN-788.01.
        let split = scratch("node-dir-split");
        let across = split.join("APK:PODS/APK:BareMetal/SRC/Protocol-mqtt");
        std::fs::create_dir_all(&across).unwrap();
        std::fs::write(across.join("config.ini"), "[mqtt]\n").unwrap();
        assert_eq!(node_directory(&split), split.join("APK:PODS/APK:BareMetal/SRC"));

        // A folder with the right name and no crates in it loses to nothing --
        // there is no better candidate -- but it must not read as populated.
        //
        // THE PATH THE NEXT LINE BUILDS IS DEAD ON PURPOSE AND STAYS COUNTED.
        // It is the dissolved level, constructed as a NEGATIVE FIXTURE: this
        // assertion is the proof that a directory carrying the old shape and no
        // crates does not satisfy `holds_a_module`. Repointing it at a live path
        // would delete the test. `check_baremetal_stale_paths.py` counts it and is
        // right to -- that ratchet must not judge whether a mention is a defect, so
        // a mention kept on purpose is declared HERE, beside the code, and never
        // exempted in `baremetal_module_facts.py:STALE_PATHS`. PLAN-861.02.
        let empty = scratch("node-dir-empty");
        std::fs::create_dir_all(empty.join("APK:BareMetal/backend/ComProtocols")).unwrap();
        assert!(!holds_a_module(&node_directory(&empty)));

        for directory in [directory, split, empty] {
            let _ = std::fs::remove_dir_all(&directory);
        }
    }

    /// The vendor crates are one level further down, and until 2026-09-05
    /// nothing that walked this tree went there: `chromecast` published 150
    /// retained topics from a folder both the publisher and the census reported
    /// as not existing.
    #[test]
    fn a_vendor_crate_is_a_module_too() {
        let directory = scratch("vendor-depth");
        let node = directory.join("APK:BareMetal");
        std::fs::create_dir_all(node.join("Protocol-mqtt")).unwrap();
        std::fs::write(node.join("Protocol-mqtt/config.ini"), "[mqtt]\n").unwrap();
        let vendor = node.join("Vendors/Google/Discovery:ChromeCast");
        std::fs::create_dir_all(&vendor).unwrap();
        std::fs::write(vendor.join("config.ini"), "[chromecast]\n").unwrap();

        assert_eq!(module_dirs(&directory), vec![node.join("Protocol-mqtt"), vendor.clone()]);
        assert_eq!(protocol_crate_dir(&directory, "chromecast"), Some(vendor));
        let _ = std::fs::remove_dir_all(&directory);
    }

    /// A stack's name carries its token after the SECOND colon, and only the
    /// planes that hold modules count.
    #[test]
    fn a_stack_name_yields_the_token_after_its_plane() {
        assert_eq!(protocol_token("APK:plugin:DANTE"), Some("DANTE"));
        assert_eq!(protocol_token("APK:lib:MQTT"), Some("MQTT"));
        assert_eq!(protocol_token("APK:plugins:Build"), None);
        assert_eq!(protocol_token("APK:data:INSTRUMENTS"), None);
        assert_eq!(protocol_token("APK:web:Frontend-Assets"), None);
        assert_eq!(protocol_token("APK:plugin:"), None);
        // Without the prefix, as today's stacks are named.
        assert_eq!(protocol_token("PLUGIN:DANTE"), Some("DANTE"));
        assert_eq!(protocol_token("lib:MQTT"), Some("MQTT"));
        assert_eq!(protocol_token("plugins:Build"), None);
    }

    /// EVERY STACK ITS OWN REPOSITORY: the crates are `<pod>/APK:plugin:<NAME>/SRC`
    /// beside the node, not under it, and a vendor crate is one level further
    /// down in its stack's `SRC/`. The node still resolves — it holds `Core/` and
    /// no module — and the walk reaches the pod from it.
    #[test]
    fn the_plugin_pod_beside_the_node_is_walked_too() {
        let directory = scratch("pod-stacks");
        let pod = directory.join("APK:PODS").join(PLUGIN_POD);
        let node = pod.join("APK:BareMetal/SRC");
        std::fs::create_dir_all(node.join("Core")).unwrap();
        std::fs::write(node.join("Core/Cargo.toml"), "[workspace]\n").unwrap();
        let mqtt = pod.join("APK:lib:MQTT/SRC");
        std::fs::create_dir_all(&mqtt).unwrap();
        std::fs::write(mqtt.join("config.ini"), "[mqtt]\n").unwrap();
        let vendor = pod.join("APK:plugin:CHROMECAST/SRC/Discovery:ChromeCast");
        std::fs::create_dir_all(&vendor).unwrap();
        std::fs::write(vendor.join("config.ini"), "[chromecast]\n").unwrap();
        // Not a module: the builder's plane is not one, and a target dir is skipped.
        let builder = pod.join("APK:plugins:Build/SRC");
        std::fs::create_dir_all(&builder).unwrap();
        std::fs::write(builder.join("config.ini"), "[build]\n").unwrap();

        assert_eq!(node_directory(&directory), node);
        assert_eq!(module_dirs(&directory), vec![mqtt.clone(), vendor.clone()]);
        assert_eq!(module_name(&mqtt), Some("APK:lib:MQTT"));
        assert_eq!(protocol_crate_dir(&directory, "mqtt"), Some(mqtt));
        assert_eq!(protocol_crate_dir(&directory, "chromecast"), Some(vendor));
        let _ = std::fs::remove_dir_all(&directory);
    }
}
