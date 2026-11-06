// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The mirror's data: what one device, one category and the whole discovered
//! world look like, and the `State` the mirror thread keeps from the bus.

use std::collections::{BTreeMap, BTreeSet};

/// `{field: value}` for one device.
pub type Fields = BTreeMap<String, String>;
/// `{block name: fields}` for one category.
pub type Blocks = BTreeMap<String, Fields>;
/// `{category: blocks}` — the whole discovered world.
pub type Collected = BTreeMap<String, Blocks>;

/// `{protocol: what its own agent reports about itself}`.
///
/// A parallel map to `Collected` and deliberately not part of it: one says what
/// is out there, the other says whether anybody was able to look.
pub type Agents = BTreeMap<String, Fields>;

/// Everything the mirror thread maintains from the bus.
#[derive(Default)]
pub struct State {
    pub collected: Collected,
    /// A census of the retained panels while one runs (instruments::orphans).
    pub census: Option<crate::instruments::orphans::Census>,
    /// Latest value of the VISA scan-state topic. While a scan runs every row
    /// is provisional, which changes how rows are coloured.
    pub scanning: bool,
    /// Retained `<category>/config` topics found under our own output prefix,
    /// left by an older `OcaTable` that published its node definition alongside
    /// the rows. Dead weight on the broker, and one keystroke away from
    /// overwriting the row topic.
    pub stale_gui_config: BTreeSet<String>,
    /// `{category: digest of the payload that topic currently holds}`.
    ///
    /// The live tables are RETAINED, so republishing a byte-identical table
    /// tells nobody anything — a late joiner receives the last value from the
    /// broker on subscribe regardless. Republishing every table on every pass
    /// costs ~25 KB/s sustained, ~85% of it byte-for-byte repeats.
    ///
    /// Digested over the SERIALIZED PAYLOAD, not the source state, so what is
    /// compared is exactly what would be sent. A token derived from anything
    /// else can drift from the bytes it gates and pass everything through while
    /// the tables sit still.
    ///
    /// MUST be cleared on reconnect: the broker's retained set does not survive
    /// a broker restart, and a cache that still believes those topics are
    /// populated would suppress the republish that would refill them.
    pub live_table_digests: BTreeMap<String, u64>,
    /// `{protocol: publishes received}`, counted at the socket before parsing.
    pub arrived: BTreeMap<String, usize>,
    /// Retained publishes received. The broker replays the retained tree as one
    /// burst on subscribe; this counter is how the burst is known to be over.
    pub retained_seen: usize,
    /// `{protocol: what its agent says about itself}` — from
    /// `APK.audio/System/Protocols/<proto>/Agent/<key>`.
    ///
    /// Separate from `collected` because it is a different KIND of statement.
    /// `collected` is what the agent found on the network; this is whether the
    /// agent could look at all. Folding them together would put an agent's
    /// health in the device table as if it were a device.
    ///
    /// The distinction is the whole point. A PTP table with no rows means one
    /// of two opposite things — nothing is announcing PTP, or this host could
    /// not open a single socket to hear it with — and until these fields were
    /// carried they rendered identically. The agents have always published
    /// this; nothing downstream was reading it.
    pub agents: Agents,
    /// `{Discovery topic: status}` — the retained presence documents
    /// (PLAN-3318.01). See `presence_status.rs`.
    pub presence: BTreeMap<String, apkaudio_contracts::discovery_presence::DiscoveryPresence>,
    /// `{hunter Device prefix: Discovery topic}` — how a row finds its status.
    pub presence_links: BTreeMap<String, String>,
}
