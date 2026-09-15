// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The bench's NetBox, as a library, so the three binaries beside it cannot
//! drift into three ideas of what the inventory says.
//!
//! WHAT THIS OWNS. One read-only HTTP session (`api`), the set of collections
//! worth asking for and what their answers mean (`dcim`), one topic grammar
//! plus payload envelope (`publish`), and the mapping from a discovered
//! instrument onto a NetBox device (`sync`). Nothing else: no credentials, no
//! scheduling, no inventory of its own. Those belong to whoever launched a
//! process.
//!
//! WHY A LIBRARY AT ALL. `netbox-cli` answers one question and exits;
//! `netbox-agent` holds a broker connection and puts what it learns on the
//! DataBus; `netbox-sync` writes discovered instruments back. All three must
//! reach the wire through the SAME `api::Client`, because a second place to
//! build the `Authorization` header is a second place to get it wrong — and
//! NetBox answers a bad header with **403**, which reads as a permissions
//! problem rather than as the malformed request it is.
//!
//! ## The two halves, and the two keys
//!
//! `api`, `dcim` and `publish` READ. `sync` WRITES. They are separate modules
//! because they are separate credentials: this bench mints a pair under the
//! `apkaudio` superuser — one read-only, one write-enabled — mirrored into the
//! repository's GitHub secrets as `NETBOX_API_TOKEN_READ` and
//! `NETBOX_API_TOKEN_WRITE`. The read key answers **403 to a POST**, measured
//! rather than assumed, so `netbox-agent` cannot write however its code
//! changes. That is the guarantee being true from NetBox's side.
//!
//! ## What is upstream of this crate
//!
//! The stack is `APK:PODS/DATABASE:server:NETBOX/Docker/docker-compose.yml` — five upstream
//! containers on `127.0.0.1:8081`, started by the container manager with the
//! rest of the bench. `Server:Netbox/netbox_probe.py` asks the same first
//! question this crate's `alive()` asks, and is the right tool when the
//! question is only "is it up".

pub mod api;
pub mod dcim;
pub mod publish;
pub mod sync;

/// This crate's own self test — what it can prove about itself with nothing
/// running. Reached from the bus through `outgoing/selftest_run`; see
/// `apkaudio_contracts::self_test` for the two inputs and the withdrawal the
/// first of them performs. PLAN-459.01.
pub mod self_test;
