// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The CLOSED LISTS the module walk runs by: how deep a module may sit, which
//! kind prefixes and stack planes name one, which folders group stacks and which
//! are never descended into.
//!
//! `protocol_census.py` (`Baremetal:Manager/`) reads `MAX_MODULE_DEPTH`,
//! `KIND_PREFIXES` and `STACK_PLANES` out of THIS FILE at run time, by path, so the
//! census and the orchestrator walk one tree by one set of rules. Keep the three
//! together here, in their `const NAME: … = …;` shapes, or move the census's
//! `BROKER_RS_CANDIDATES` in the same commit.

/// The pod every plugin, library and data stack sat in under the old split:
/// `<root>/APK:PODS/POD:APK/APK:plugin:DANTE/SRC`. Today's is `crate::NODE_POD`.
pub(crate) const PLUGIN_POD: &str = "POD:APK";

/// Folders inside a pod that GROUP stacks rather than being one: today's
/// `PODS/POD.THICK/PLUGINS/PLUGIN.DANTE/SRC` and `PODS/POD.THICK/LIBRARY/LIB.MQTT/SRC`.
/// Closed, like `STACK_PLANES`: the pod also holds `AUDIO.komand` and
/// `CLOCK.Heartbeat`, whose names read as `<Kind>:<token>` and which carry a
/// `config.ini`, and neither is a module.
pub(in crate::broker) const POD_GROUPS: [&str; 3] = ["PLUGINS", "plugin", "LIBRARY"];

/// Never descended into by the module walk. None of these can be a module
/// folder or contain one, so skipping them changes only how long the answer
/// takes — which matters now the walk starts at a pod holding every stack's
/// build output. `protocol_census.NEVER_A_GROUP` is the same list.
pub(in crate::broker) const NEVER_A_GROUP: [&str; 3] = ["target", "node_modules", "__pycache__"];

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
pub(in crate::broker) const MAX_MODULE_DEPTH: usize = 5;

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
pub(in crate::broker) const KIND_PREFIXES: [&str; 6] = ["Protocol", "Discovery", "Audio", "CLOCK", "apkaudio", "oaCom"];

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
pub(in crate::broker) const STACK_PLANES: [&str; 2] = ["plugin", "lib"];
