# `Vendors/` — what may live here, and how it leaves

Vendor research: the work of finding out how somebody else's device or format
actually behaves, before that knowledge is a product.

**How many things live here is not written down in this file, and must not be.**
The opening sentence said "three" when there were eight and "eight" when a ninth
had arrived; a hand-counted inventory is stale the moment somebody runs `mkdir`.
`check.sh vendors-exit` holds the count now. What these folders have in common,
and when one stops belonging, is the rest of this file.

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

## The lane that enforces this

`check.sh vendors-exit` reads the lane table in `check.sh`, intersects every
lane's trigger paths with the children of this folder, and **fails when a child
that no lane named starts being named by one**. Nothing here is judged on
maturity, line count or test count: the rule is about who is holding on to the
folder, so the lane table is the whole input.

It is seeded at **4**, not at 0. The four below have already met the exit
condition; moving them is separate work, one commit each, and a ratchet that
demanded them all first would gate every session's push on somebody else's
refactor. What the lane refuses from day one is the fifth. Lower the baseline as
each folder leaves:

    python3 ".apk.scripts/check_vendors_exit.py" --set-baseline

## Where they stand

The verdicts below are read by a person; the count is read by the lane. Measured
2026-09-04, re-measured 2026-09-05 when the lane was written.

**Two have left since, and the table is shorter rather than annotated.** A folder
that moved out is not a row here — it is not in this directory, and a verdict
table that keeps its own history is the hand-maintained inventory this file just
stopped carrying. `SpaceNavigator/` went to `Monitor Probes/SpaceNavigator/`, beside
the probe that reads it, which also took `hid-declaration` from two declared paths to
one. `kiCad/Research/spice_engine` became the node-root `Simulation:SPICE`, where
`Research/` stops being a straightforwardly wrong word for the most rigorously gated
code in the tree. PLAN-336.01; two of four remain, held at 2 by the lane.

| Folder | Lane / caller | Verdict |
|---|---|---|
| `ESP32/` | `check.sh esp32-tree` | **Move it.** 124 manifests over 13 domains, gated by `check_esp32_implements.py`, and snapshotted into `APK:OS/system/trees/` so the published site draws it. This is not research; it is the ESP32 module taxonomy, and until 2026-09-04 `APK:BareMetal/README.md` drew it as a top-level directory beside `PI/` — which is where it behaves as though it lives. |
| `Visa Instruments/` | `check.sh binding` | **Move it.** `manifest.json` is read by `check_instrument_manifest.py`, which hard-exits when the directory is absent. Thirteen instrument classes, all symlinks into `APK:Libraries/Instruments/`. |
| `kiCad/` | none, **now** | **Stays.** `Research/Node rendering - ki cad/` is what is left after `spice_engine` moved out on 2026-09-05, and it is research by the rule: `.cir` netlists, saved `.htm` pages and a scratch `generate_matrix.js`. Nothing names it. |
| `Google/Chromecast` | none | **Stays.** 2,055 lines and 16 tests, but no lane, no workspace membership, no caller — research by the rule above. See the note below and PLAN-142.02. |
| `Apple/Discovery:AppleTV` | none | **Stays.** A five-file Rust crate with a `Cargo.toml` and a `config.ini`, not a workspace member. Same shape as the Chromecast case: there is also a shipping `Protocol-AppleTV` crate under `backend/ComProtocols/`. |
| `NDI/` | none | **Stays.** A ten-file Rust crate — `discovery.rs`, `access.rs`, `validate.rs` — with its own `Cargo.lock`, so it is built alone rather than as a workspace member. Newest arrival. |
| `PI/` | none | **Stays.** Not in this table until 2026-09-05 — it arrived while the count above said eight, which is the drift this file no longer tries to track by hand. |

`Bimstore.com/` was here and is gone. It held zero files and git had never
tracked it, so there was nothing to lose from history: an empty directory is not
research, it is a directory nobody deleted. Removed 2026-09-05 with the owner's
agreement; this paragraph is the record that the research happened.

Four folders owing a move is not four separate oversights — it was the exit
condition having no enforcement. `check.sh vendors-exit` is that enforcement.
The lane counts; this table only explains.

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
