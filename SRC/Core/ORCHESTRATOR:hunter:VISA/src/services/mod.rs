// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Long-running background services spawned by `main`.
//!
//! WP-18 / PLAN-45.02: `orchestrator/src` was thirteen flat files with the
//! daemons living inside `main.rs`. A service here owns its own MQTT client
//! and its own task; `main` starts it and does not otherwise talk to it.

pub mod bridges;
pub mod data_migration;
pub mod discovered_panels;
pub mod spog_bridge;
