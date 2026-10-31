// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Folder name → token: the name a module folder is known by, the token a
//! stack name carries after its plane, and the protocol token of any module.

use std::path::Path;

use super::rules::{KIND_PREFIXES, STACK_PLANES};

/// The name a module folder is known by: its own, or — for a stack's `SRC/` —
/// the stack's. `APK:plugin:DANTE/SRC` is named `APK:plugin:DANTE`.
pub fn module_name(path: &Path) -> Option<&str> {
    let own = path.file_name()?.to_str()?;
    if own == crate::STACK_SOURCE {
        return path.parent()?.file_name()?.to_str();
    }
    Some(own)
}

/// `PLUGIN.DANTE` (or the older `PLUGIN:DANTE` / `APK:plugin:DANTE`) -> `DANTE`,
/// or `None` when the name is not a module stack.
///
/// The `APK:` in front is optional since the stacks dropped it (`PLUGIN.DANTE`,
/// `LIB.MQTT`); the plane list is what keeps `AUDIO.komand` out either way.
pub(in crate::broker) fn stack_token(dir_name: &str) -> Option<&str> {
    let (plane, token) = dir_name.strip_prefix("APK:").unwrap_or(dir_name).split_once(['.', ':'])?;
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
    let cut = dir_name.find(['-', ':', '.'])?;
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

#[cfg(test)]
#[path = "names_tests.rs"]
mod tests;
