# `Vendors/` — what may live here, and how it leaves

Vendor research: the work of finding out how somebody else's device or format
actually behaves, before that knowledge is a product.

Eight things live here today. Three of them are still research; four have
already met the exit condition below and are here only because nobody has moved
them; one is an empty directory. What they have in common, and when one stops
belonging, is the rest of this file.

## Entry condition

A folder belongs here when **all** of these are true:

- it targets a third party's device, protocol or file format;
- what it does is still being established, rather than relied on;
- nothing in the shipping tree depends on it.

## Exit condition — and it is the point of this file

**The moment a vendor experiment gains a lane and a caller, it is a crate and it
moves.** Research and product look identical from the outside; the only reliable
difference is whether anything is holding on to it. So the test is not maturity
or line count or test count, it is:

| Signal | Meaning |
|---|---|
| A `check.sh` lane runs it | Something now depends on it being correct. **Move it.** |
| Another crate imports it | Same. **Move it.** |
| It publishes on the bus in a shipping path | Same. **Move it.** |
| None of the above | It is still research. It stays. |

Rust crates leave to `backend/ComProtocols/` and become workspace members, which
is what puts them inside the `comprotocols` lane.

## Where the eight stand

Measured 2026-09-04 against the signals above. **A named `check.sh` lane is the
first signal, and four of the eight now trip it.**

| Folder | Lane / caller | Verdict |
|---|---|---|
| `ESP32/` | `check.sh esp32-tree` | **Move it.** 124 manifests over 13 domains, gated by `check_esp32_implements.py`, and snapshotted into `APK:OS/system/trees/` so the published site draws it. This is not research; it is the ESP32 module taxonomy, and until 2026-09-04 `Node:BareMetal/README.md` drew it as a top-level directory beside `PI/` — which is where it behaves as though it lives. |
| `Visa Instruments/` | `check.sh binding` | **Move it.** `manifest.json` is read by `check_instrument_manifest.py`, which hard-exits when the directory is absent. Thirteen instrument classes, all symlinks into `APK:Libraries/Instruments/`. |
| `SpaceNavigator/` | `check.sh hid-declaration` | **Move it.** One `SpaceNavigator.json`, but the lane asserts it against `Monitor Probes/SpaceNavigator` and two `APK:OS` surfaces — three places hold one statement of which way is push. |
| `kiCad/Research/spice_engine` | `spice-io`, `spice-kicad`, `spice-ngspice` | **Move it.** Meets every exit signal and is the most rigorously gated code in the tree. Here for historical reasons only, and `Research/` is a straightforwardly wrong word for it. PLAN-142.03. |
| `Google/Chromecast` | none | **Stays.** 2,055 lines and 16 tests, but no lane, no workspace membership, no caller — research by the rule above. See the note below and PLAN-142.02. |
| `Apple/Discovery:AppleTV` | none | **Stays.** A five-file Rust crate with a `Cargo.toml` and a `config.ini`, not a workspace member. Same shape as the Chromecast case: there is also a shipping `Protocol-AppleTV` crate under `backend/ComProtocols/`. |
| `NDI/` | none | **Stays.** A ten-file Rust crate — `discovery.rs`, `access.rs`, `validate.rs` — with its own `Cargo.lock`, so it is built alone rather than as a workspace member. Newest arrival. |
| `Bimstore.com/` | none | **Empty.** Zero files. It is not research, it is a directory nobody deleted. |

Four folders owing a move is not four separate oversights — it is the exit
condition having no enforcement. Nothing measures this table; it was measured by
hand, and it will drift again. A lane that fails when a `Vendors/` child is named
by another lane is the fix, and it does not exist yet.

## Two Chromecast implementations, on two different topic roots

`backend/ComProtocols/apkaudio-ChromeCast` (1,174 lines, workspace member, in
the `comprotocols` lane) publishes under:

    APK.audio/System/Protocols/chromecast/Device/…

`Vendors/Google/Chromecast` (2,055 lines, 16 tests, no lane) publishes under:

    APK.audio/System/Vendors/Google/Chromecast/…

They do not collide on the wire, which is why nothing has failed. They are
nonetheless **two contracts for one device class**, and choosing between them is
a topic-table decision that `PLAN-133.01` owns and that is currently blocked on
contention. Until it is settled, neither is canonical and neither should gain a
caller. Do not resolve this by moving a folder.
