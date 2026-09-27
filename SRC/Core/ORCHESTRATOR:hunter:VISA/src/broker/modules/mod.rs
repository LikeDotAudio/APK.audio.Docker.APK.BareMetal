// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The module-tree walk: which folders are module crates and what token names
//! each. Not the broker choice — `select` asks it for the mqtt crate's ini, and
//! `mqtt.rs`, `api.rs` and `instruments/roster.rs` ask it the rest.

mod names;
mod node;
mod rules;
mod walk;

pub use names::{module_name, protocol_token};
pub use node::node_directory;
pub use walk::{module_dirs, protocol_crate_dir};
#[cfg(test)]
pub(in crate::broker) use {node::holds_a_module, rules::PLUGIN_POD, walk::module_roots};
