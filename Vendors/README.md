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

Rust crates leave to a family folder at the node root — `Protocol/`, `AUDIO/`,
`CLOCK/` or a `Discovery:` sibling — and become workspace members, which is what
puts them inside the `comprotocols` lane. Six vendor crates are members without
leaving; `Cargo.toml`'s `members` list is the record, not this sentence.

## The lane that enforces this

`check.sh vendors-exit` reads the lane table in `check.sh`, intersects every
lane's trigger paths with the children of this folder, and **fails when a child
that no lane named starts being named by one**. Nothing here is judged on
maturity, line count or test count: the rule is about who is holding on to the
folder, so the lane table is the whole input.

It was seeded at **4** rather than 0, so that four pending moves could not gate
every session's push on somebody else's refactor while the lane refused a fifth
from day one. **All four have now left, and the baseline is 0.** From here the
lane is not a debt register: the next folder to gain a lane fails it outright.
Re-seed only after a move, never to make a failure go away:

    python3 ".apk.scripts/check_vendors_exit.py" --set-baseline

## Where they stand

The verdicts below are read by a person; the count is read by the lane. Measured
2026-09-04, re-measured 2026-09-05 when the lane was written.

**All four have left, and the table is shorter rather than annotated.** A folder
that moved out is not a row here — it is not in this directory, and a verdict
table that keeps its own history is the hand-maintained inventory this file just
stopped carrying. `SpaceNavigator/` went to `Monitor Probes/SpaceNavigator/`, beside
the probe that reads it, which also took `hid-declaration` from two declared paths to
one. `kiCad/Research/spice_engine` became the node-root `Simulation:SPICE`, where
`Research/` stops being a straightforwardly wrong word for the most rigorously gated
code in the tree. On 2026-09-05 `ESP32/` became `Modules:ESP32` — the name the
read-path already used, since `APK:OS/Bare Metal Modules/ESP32` is a tracked symlink
at it — and `Visa Instruments/` became `Instruments:VISA`, which distinguishes the
instrument set from `Protocol-visa/`, the driver that reaches it. PLAN-336.01, closed.

**Each move broke something a `git mv` cannot see, and the lanes caught all of it.**
`Modules:ESP32` left a tracked symlink dangling, exactly as `SpaceNavigator/` had.
`Instruments:VISA` is a symlink farm pointing *outward*, so all seventeen of its links
were one hop too deep the moment it moved. And two paths were already broken before
either move and had never been read aloud: `check_rs232_known_devices.py` named a
pre-flatten `backend/ComProtocols/` spelling, and `SERIAL.py`'s catalogue root counted
three `..` where the flatten had left one — resolving outside the checkout entirely,
which is the failure its own comment had predicted in writing and nothing had noticed.

| Folder | Lane / caller | Verdict |
|---|---|---|
| `kiCad/` | none, **now** | **Stays.** `Research/Node rendering - ki cad/` is what is left after `spice_engine` moved out on 2026-09-05, and it is research by the rule: `.cir` netlists, saved `.htm` pages and a scratch `generate_matrix.js`. Nothing names it. |
| `Google/Chromecast` | none | **Stays.** 2,055 lines and 16 tests, but no lane, no workspace membership, no caller — research by the rule above. See the note below and PLAN-142.02. |
| `Apple/Discovery:AppleTV` | none | **Stays.** A five-file Rust crate with a `Cargo.toml` and a `config.ini`, not a workspace member. Same shape as the Chromecast case: the shipping crate is `apkaudio-appletv`, and it is this directory. |
| `NDI/` | none | **Stays.** A ten-file Rust crate — `discovery.rs`, `access.rs`, `validate.rs` — with its own `Cargo.lock`, so it is built alone rather than as a workspace member. Newest arrival. |
| `PI/` | none | **Stays.** Not in this table until 2026-09-05 — it arrived while the count above said eight, which is the drift this file no longer tries to track by hand. |

`Bimstore.com/` was here and is gone. It held zero files and git had never
tracked it, so there was nothing to lose from history: an empty directory is not
research, it is a directory nobody deleted. Removed 2026-09-05 with the owner's
agreement; this paragraph is the record that the research happened.

Four folders owing a move was not four separate oversights — it was the exit
condition having no enforcement. `check.sh vendors-exit` is that enforcement, and
with the last two gone the folder finally means what this file says it means:
everything left is research, and nothing is holding on to any of it.
The lane counts; this table only explains.

## Two Chromecast implementations, on two different topic roots

`Google/Discovery:ChromeCast` (crate `apkaudio-chromecast`, 1,174 lines,
workspace member, in the `comprotocols` lane) publishes under:

    APK.audio/System/Protocols/chromecast/Device/…

`Vendors/Google/Chromecast` (2,055 lines, 16 tests, no lane) publishes under:

    APK.audio/System/Vendors/Google/Chromecast/…

They do not collide on the wire, which is why nothing has failed.

**`PLAN-661.01` settled it: `apkaudio-chromecast` owns Cast control.** The
sentence that stood here until 2026-09-07 — *"neither is canonical and neither
should gain a caller"* — was already false when it was written. One of them had
a caller:

| | `Google/Chromecast` | `Google/Discovery:ChromeCast` |
|---|---|---|
| launched by | **nothing** — `cast-agent` has no caller in this repository | `Core/orchestrator/src/workers/discovery.rs:12,17` |
| workspace | its own island | member, `APK:BareMetal/Cargo.toml:149` |
| consoles publishing to its tree | **0** | 13 |
| anything else reading its tree | **nothing** | `control.rs` |
| declared by the contract | no — `Vendors` is not in `contracts/src/` | yes — `topics::protocols`, `tree.ts:369` |

The decision was deferred to `PLAN-133.01` and `PLAN-142.02`; **both have since
been closed and swept off disk**, so the contention said to block it had already
dissolved and nothing repointed the deferral. Each crate's module header now
carries the ruling, so it cannot be lost again by pruning a plan.

`Google/Chromecast` stays as research, and still should not gain a caller. Its
`LOAD` and `chime` are the two verbs the owner is missing; moving them is
`PLAN-658.01` and `PLAN-659.01`, not this row. Do not resolve the split by
moving a folder.
