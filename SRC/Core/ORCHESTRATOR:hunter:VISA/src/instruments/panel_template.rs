// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The panel-template rewriting engine — tokens in, a concrete panel out.
//!
//! Owns the PURE half of building a device console: given a template `Value`
//! tree and a token map, expand the tokens, apply the capability domains, bind
//! every readout/control/state node to its MQTT topic, and repeat the whole
//! thing once per channel. Nothing here reads a file, writes one, or knows what
//! a `Device` is — hand it JSON and a map and it hands JSON back.
//!
//! MUST NOT grow an I/O path or a `Device`. That is the boundary this module
//! exists to draw: `instruments.rs` keeps the filesystem, the roster and the
//! MQTT client and calls in here for the tree work. A `Path` argument added
//! below puts the two halves back in one file, which is the 1,984-line god
//! function WP-18 / PLAN-45.02 is splitting.
//!
//! The dependency surface was derived by the compiler rather than chosen: cut
//! the block, build, and read the E0425s. Twelve of the twenty functions here
//! are called from `instruments.rs` and are `pub(crate)`; the other eight are
//! reached only from inside this module and stay private to it.

// One walk per file; see each child's header.
mod bind_control;
mod bind_node;
mod bind_readout;
mod bind_state;
mod channels;
mod chunk;
mod domains;
mod group_stamps;
mod komand_names;
mod prune;
mod tokens;
mod units;

// The façade: every name a sibling imports resolves unchanged.
#[allow(unused_imports)]
pub(crate) use tokens::{token_re, substitute, expand_tokens};
#[allow(unused_imports)]
pub(crate) use units::unit_ratio;
#[allow(unused_imports)]
pub(crate) use domains::apply_domains;
#[allow(unused_imports)]
pub(crate) use bind_readout::bind_readout;
#[allow(unused_imports)]
pub(crate) use bind_control::bind_control;
#[allow(unused_imports)]
pub(crate) use bind_state::bind_state;
#[allow(unused_imports)]
pub(crate) use bind_node::bind_node;
#[allow(unused_imports)]
pub(crate) use komand_names::with_komand_names;
#[allow(unused_imports)]
pub(crate) use prune::prune_unbindable;
#[allow(unused_imports)]
pub(crate) use group_stamps::{stamp_link_veto, stamp_bank_names};
#[allow(unused_imports)]
pub(crate) use chunk::chunk;
#[allow(unused_imports)]
pub(crate) use channels::{channel_count, channel_tokens, repeat_channels};

#[allow(unused_imports)]
use regex::Regex;
#[allow(unused_imports)]
use serde_json::{Map, Value};
#[allow(unused_imports)]
use std::collections::{BTreeMap, BTreeSet, HashMap};
#[allow(unused_imports)]
use std::path::Path;

#[cfg(test)]
#[path = "panel_template_tests.rs"]
mod panel_template_tests;
