# `Vendors/` — what may live here, and how it leaves

Vendor research: the work of finding out how somebody else's device or format
actually behaves, before that knowledge is a product.

**How many things live here is not written down in this file, and must not be.**
The opening sentence said "three" when there were eight and "eight" when a ninth
had arrived; a hand-counted inventory is stale the moment somebody runs `mkdir`.
`check.sh vendors-exit` held the count, and it was deleted with the rest of
`.apk.scripts/` on 2026-09-10; `ls` holds it now, and the exit signals below are
checked by running the commands they name. What these folders have in common, and
when one stops belonging, is the rest of this file.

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
| ~~A `check.sh` lane runs it~~ — **retired 2026-09-10, see below** | — |
| Another crate imports it | Something now depends on it being correct. **Move it.** |
| It publishes on the bus in a shipping path | Same. **Move it.** |
| Neither of the above | It is still research. It stays. |

**The first signal is gone and nothing replaced it, because nothing needed to.**
It named `check.sh`, which was deleted on purpose on 2026-09-10, so the row was a
test nobody could run. `PLAN-1042.01` is the ruling and its measurement is the
reason it costs nothing: on this tree the six crates a lane would have caught are
*exactly* the six an importer catches, so the retired row was never deciding
anything the second row was not already deciding. The section below has the
numbers.

**Workspace membership is not the exit signal, and reading it as one is how this
file went wrong.** Six of the eight Rust crates under this folder are members of
the `APK:BareMetal` workspace *while still living here* — `Cargo.toml`'s
`members` list is the record, and `cargo metadata --no-deps` is how to read it
without trusting a line number. Membership decides which crates the
`comprotocols` lane compiles; it does not decide which folder a crate lives in.
A crate that leaves goes to a family folder at the node root — `Protocol/`,
`AUDIO/`, `CLOCK/` or a `Discovery:` sibling — and it leaves because something
took hold of it, which is the table above, not because it gained a `members` row.

## The lane that enforced this, and no longer exists

**`check.sh` and everything under `.apk.scripts/` were deleted on purpose on
2026-09-10, `check_vendors_exit.py` among them.** Nothing in this section runs any
more, and it is kept because it is the record of what the count meant and why the
baseline was seeded where it was. Read it as history; read *The second signal is
enforced as written* below for how a signal is checked today, which is by hand.

`check.sh vendors-exit` read the lane table in `check.sh`, intersected every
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
pre-flatten `backend/`-rooted spelling of the protocol crates' directory, and
`SERIAL.py`'s catalogue root counted three `..` where the flatten had left one — resolving outside the checkout entirely,
which is the failure its own comment had predicted in writing and nothing had noticed.

Every row's **member?** cell is read off `APK:BareMetal/Cargo.toml`'s `members`
list, confirmed with `cargo metadata --no-deps` rather than off a line number,
and every row is a child of this folder — all nine of them, including the four
that were absent from this table entirely while being workspace members.

| Folder | Crate | Member? | Lane naming it | Verdict |
|---|---|---|---|---|
| `Apple/Discovery:AppleTV` | `apkaudio-appletv` | **yes** | none | **Owes a move.** A five-file Rust crate with a `Cargo.toml` and a `config.ini`. It *is* the shipping AppleTV crate. No lane's trigger path named it — but the orchestrator path-depends on it and `workers/discovery.rs` launches both its agents, which is the second exit signal, not the first. Measured 2026-09-09 under `PLAN-1041.01`, ruled 2026-09-10 under `PLAN-1123.01`. |
| `Google/Chromecast` | `apkaudio-google-cast` | **no** — own `[workspace]` | none | **Stays.** The larger of the two by some way (3,144 Rust lines and 31 `#[test]`s on 2026-09-09 — `cargo test` is the current number, this one is not), and still no member row and **no importer** — `cargo metadata` at the orchestrator's root does not name it — so it is research by the rule above, and it is half the evidence that the rule is right. `PLAN-661.01` settled which of the two Chromecast crates owns Cast control; see *Two Chromecast implementations* below. |
| `Google/Discovery:ChromeCast` | `apkaudio-chromecast` | **yes** | none | **Owes a move.** It has a caller — the orchestrator path-depends on it and spawns it — which is the second exit signal, so it owes a move to a `Discovery:` sibling at the node root. The destination is still not decided here; that it owes the move is, as of `PLAN-1123.01`. |
| `kiCad/` | — not a crate | n/a | none, **now** | **Stays.** `Research/Node rendering - ki cad/` is what is left after `spice_engine` moved out on 2026-09-05, and it is research by the rule: `.cir` netlists, saved `.htm` pages and a scratch `generate_matrix.js`. Nothing names it. |
| `NDI/` | `apkaudio-ndi` | **no** — own `[workspace]` and own `Cargo.lock` | none | **Stays.** A ten-file Rust crate — `discovery.rs`, `access.rs`, `validate.rs` — built alone, and nothing imports it. The other half of that evidence: enforcing the second signal as written leaves this folder with crates in it, rather than emptying it. |
| `Netbox/apkaudio-netbox` | `apkaudio-netbox` | **yes** | **`netbox`** | **Owes a move.** A lane names `src/api.rs` directly, which is the first exit signal, unambiguously. |
| `Netgear/apkaudio-netgear` | `apkaudio-netgear` | **yes** | **`netgear`, `switch-assumed`** | **Owes a move.** Two lanes, one of them naming three source files by path. |
| `PI/` | — not a crate | n/a | none | **Stays.** Not in this table until 2026-09-05 — it arrived while the count above said eight, which is the drift this file no longer tries to track by hand. |
| `Sony/Discovery:PlayStation` | `apkaudio-playstation` | **yes** | none | **Owes a move.** Member, compiled by `comprotocols`, and no lane trigger path — but the orchestrator path-depends on it and `self_test.rs` calls into it, so "no importer" was false when it was written. Ruled on the second signal, `PLAN-1123.01`. |
| `TRENDnet/apkaudio-trendnet` | `apkaudio-trendnet` | **yes** | none | **Owes a move.** Same shape as PlayStation, including the same error: the orchestrator path-depends on it and `self_test.rs` calls into it. No lane ever *named* this folder — but a lane naming it was never the only signal. Ruled on the second signal, `PLAN-1123.01`. |

**`Netbox` and `Netgear` make `check.sh vendors-exit` RED, and it was red before
this table was rewritten.** The baseline is `{"owing": {}, "total": 0}` and the
lane finds two, so the folder that was declared clean on 2026-09-05 has since
had two lanes written against it. Lowering nothing and moving nothing here: the
move is `PLAN-1041.01`, and the baseline must not be re-seeded to hide it.

**And the lane could not see the six members at all.** `check_vendors_exit.py`
read `check.sh`'s lane *trigger paths*; `comprotocols`' trigger was the whole
node, `APK:DOCKERS/APK:BareMetal`, so no vendor child was ever named by it even
though that lane compiled and tested six of them on every run. The first exit
signal — *"a `check.sh` lane runs it"* — was therefore enforced as *"a lane names
its path"*, which is a strictly narrower question, and its `-- still research`
line was a claim about membership it had never checked.

### `PLAN-1042.01`, ruled 2026-09-10: membership is NOT an exit signal

**And the ruling is free, which is why it can be taken confidently.** The plan
offered two answers: (a) workspace membership is a fourth exit signal and six
folders owe a move on it, or (b) it is not, and the first row is narrowed in
writing to what the code always meant. **(b)**, and the reason is a measurement
rather than a preference — the two sets are the SAME SIX. Both halves, run
2026-09-10:

    # importers — see "Read the importers with `cargo metadata`" below
    apkaudio-appletv  apkaudio-chromecast  apkaudio-netbox
    apkaudio-netgear  apkaudio-playstation apkaudio-trendnet

    # members — `APK:BareMetal/Cargo.toml`'s `members`, the six under this folder
    Vendors/Apple/Discovery:AppleTV      Vendors/Google/Discovery:ChromeCast
    Vendors/Netbox/apkaudio-netbox       Vendors/Netgear/apkaudio-netgear
    Vendors/Sony/Discovery:PlayStation   Vendors/TRENDnet/apkaudio-trendnet

So making membership a signal would move exactly the folders `PLAN-1123.01`
already moved on the second signal, and refusing it as a signal loses nothing.
The distinction is not idle even so, and it is kept for the case where the two
sets come apart: a crate can be a member because somebody added a row so it gets
compiled in CI, with nothing importing it and nothing calling it. That is a build
convenience, not a dependency, and a folder does not owe a move for it. An import
is a `path` row **and** a `use`; a member is neither.

**Membership is REPORTED and not gated, which is step 3 of that plan.** The
`Member?` column of the verdict table is that report, and it is read off
`cargo metadata --no-deps` rather than off a line number. A number the file prints
and does not decide on is what stops the next session re-deriving this from
scratch. No baseline was re-seeded: step 4 said to do that only under (a).

### The second signal is enforced as written, and six folders owe a move

`PLAN-1123.01` ruled it: *"Another crate imports it → Move it"* means what it
says. It was offered a narrowing — call an orchestrator `path` row something
weaker than holding on to a folder — and the narrowing does not survive its own
consequence. Enforcing the signal as written does **not** empty this folder of
crates: `apkaudio-google-cast` and `apkaudio-ndi` stay, and they are exactly the
two Rust crates here that nothing imports. That is the rule agreeing with itself,
which is the strongest evidence available that the rule is the right one. The six
that go are the six something is holding.

**Read the importers with `cargo metadata`, and run it once per workspace root.**
Not a grep of a manifest, and never a line number. The first attempt at this
measurement returned *zero* importers and was wrong, for a reason worth writing
down: `Core/orchestrator` is **its own workspace**, so `cargo metadata` run at
`APK:BareMetal/SRC` reports thirty packages and none of these six edges. The
answer comes from the orchestrator's own root:

    cd "APK:DOCKERS/APK:BareMetal/SRC/Core/orchestrator"
    cargo metadata --no-deps --format-version 1 --offline \
      | python3 -c 'import json,sys; [print(d["name"], d["path"].split("/Vendors/")[1]) \
          for p in json.load(sys.stdin)["packages"] for d in p["dependencies"] \
          if d.get("path") and "/Vendors/" in d["path"]]'

which on 2026-09-10 prints these six and nothing else:

    apkaudio-appletv       Apple/Discovery:AppleTV
    apkaudio-chromecast    Google/Discovery:ChromeCast
    apkaudio-netbox        Netbox/apkaudio-netbox
    apkaudio-netgear       Netgear/apkaudio-netgear
    apkaudio-playstation   Sony/Discovery:PlayStation
    apkaudio-trendnet      TRENDnet/apkaudio-trendnet

A `path` row alone would be a weak claim; all six are also *called*.
`Core/orchestrator/src/self_test.rs`'s `REGISTRY` names all six, and
`workers/discovery.rs` additionally launches AppleTV and ChromeCast.

**Nothing enforces this automatically, and saying so is the point.** The signal is
checked by running the command above and comparing it to the verdict table — by a
person, on purpose. It is **not** the membership question `PLAN-1042.01` ruled on
above: an import is a `path` row and a `use`, not a `members` row — and on this
tree the two sets happen to name the same six, which is why refusing membership
as a signal costs nothing. Three rows of the verdict
table above once asserted "nothing imports it" against a manifest that does; they
were corrected in place on 2026-09-09 and carry the verdict from 2026-09-10.

`Bimstore.com/` was here and is gone. It held zero files and git had never
tracked it, so there was nothing to lose from history: an empty directory is not
research, it is a directory nobody deleted. Removed 2026-09-05 with the owner's
agreement; this paragraph is the record that the research happened.

Four folders owing a move was not four separate oversights — it was the exit
condition having no enforcement. `check.sh vendors-exit` is that enforcement, and
on 2026-09-05 it could truthfully say everything left was research. **It cannot
say that today**: two lanes have since been written against `Netbox` and
`Netgear`, so the debt register the baseline was cleared to zero is at two again.
The lane counted; this table only explains — and with the lane gone there is no
second opinion, so the table is checked by running the two measurements the exit
signals name and comparing them to these rows.

## Two Chromecast implementations, on two different topic roots

`Google/Discovery:ChromeCast` (crate `apkaudio-chromecast`, workspace member,
in the `comprotocols` lane, 1,578 Rust lines on 2026-09-09) publishes under:

    APK.audio/System/Protocols/chromecast/Device/…

`Vendors/Google/Chromecast` (crate `apkaudio-google-cast`, no lane, 3,144 Rust
lines and 31 tests on the same day) publishes under:

    APK.audio/System/Vendors/Google/Chromecast/…

They do not collide on the wire, which is why nothing has failed.

**`PLAN-661.01` settled it: `apkaudio-chromecast` owns Cast control.** The
sentence that stood here until 2026-09-07 — *"neither is canonical and neither
should gain a caller"* — was already false when it was written. One of them had
a caller:

| | `Google/Chromecast` | `Google/Discovery:ChromeCast` |
|---|---|---|
| launched by | **nothing** — `cast-agent` has no caller in this repository | `Core/orchestrator/src/workers/discovery.rs:12,17` |
| workspace | its own island — declares `[workspace]` | member: `"Vendors/Google/Discovery:ChromeCast"` in `APK:BareMetal/Cargo.toml`'s `members` |
| consoles publishing to its tree | **0** | 13 |
| anything else reading its tree | **nothing** | `control.rs` |
| declared by the contract | no — `Vendors` is not in `contracts/src/` | yes — `topics::protocols`, `tree.ts:369` |

The decision was deferred to `PLAN-133.01` and `PLAN-142.02`; **both have since
been closed and swept off disk**, so the contention said to block it had already
dissolved and nothing repointed the deferral. Each crate's module header now
carries the ruling, so it cannot be lost again by pruning a plan.

`Google/Chromecast` stays as research, and still should not gain a caller.
`LOAD` and `chime` were the two verbs the owner was missing, and **the two plans
this paragraph used to hand them to both closed without doing the port** —
`PLAN-658.01` (swept off disk) went to the host firewall instead, and
`DONE-PLAN-659.01` found there was no chime on the bench to ring. `PLAN-1043.01`
did it: both are now `CastSession::load` and `CastSession::chime` in
`Discovery:ChromeCast/src/cast_v2.rs`, written onto that crate's own hand-rolled
Cast V2 path rather than moved across, because the owner does not depend on
`rust_cast` and must not start. What is still only in `Google/Chromecast` is the
measurement around those verbs — the bounded status, the reading of a LOAD reply
that looks like success, the chime verdict. Do not resolve the split by moving a
folder.
