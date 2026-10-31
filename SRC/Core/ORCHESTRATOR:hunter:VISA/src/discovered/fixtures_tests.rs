// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Shared test helpers for `discovered`: `fields`, `PROTOCOLS_TREE` and `inlined_frame`.

use crate::discovered::Fields;

pub(in crate::discovered) fn fields(pairs: &[(&str, &str)]) -> Fields {
    pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

/// The cold-start copy the shell serves before the bus answers.
///
/// `build_os_manifests.py` inlines every frame's text into a tree snapshot, and
/// its content half is ADVISORY BY DESIGN — some inlines are stale through no
/// pushed commit, and blocking thirteen sessions on that is a check nobody
/// would keep. This one table is held to it anyway, because a stale inline here
/// is what the panel shows for the second before the retained value lands.
///
/// OPT-IN (`--features monorepo-parity`): the file is POD.THIN/OS's, and the
/// default build of this repository reads no other repository's files.
#[cfg(feature = "monorepo-parity")]
pub(in crate::discovered) const PROTOCOLS_TREE: &str =
    include_str!("../../../../../../../POD.THIN/OS/system/trees/Protocols.json");

/// The `content` the frame tree inlined for one frame, found by the path it
/// filed it under rather than by position — the tree is regenerated from a walk
/// and its ordering is not a contract.
#[cfg(feature = "monorepo-parity")]
pub(in crate::discovered) fn inlined_frame<'a>(node: &'a serde_json::Value, path: &str) -> Option<&'a serde_json::Value> {
    if node["path"] == path {
        return node.get("content");
    }
    node["children"]
        .as_array()?
        .iter()
        .find_map(|child| inlined_frame(child, path))
}
