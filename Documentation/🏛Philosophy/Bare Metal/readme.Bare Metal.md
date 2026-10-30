# Bare Metal — the philosophy

A **bare-metal module** is a thing that touches hardware, or that speaks to something that
does. A protocol crate, a firmware target, a probe, a schema, a spec. It is Rings 1 and 2
of `ARCHITECTURE.md` — the half of the system where a
mistake is a soldering iron and a drive to site, not a page refresh.

There are eighteen top-level entries under `APK:BareMetal/`, twenty-three protocol crates
inside one of them, and two hundred and sixty-one module manifests inside two more. They
were written years apart, in four languages, and **two complete generations of the same
idea sit side by side with nothing in the tree naming the boundary between them.** This
document is the boundary marker.

**Every law below is already obeyed somewhere in this folder.** None is aspirational and
none is imported from someone else's handbook. Each cites the file that already does it,
and — because a law without a counter-example is a preference — each cites the file in the
same folder that does the opposite, with the measurement behind it from
`20_Audits/BareMetal-Audits/` (`BareMetal-Audits_20260829_BAREMETAL_CONSISTENCY_AUDIT.md`).

The laws are ordered. The first four are what turn twenty-three crates into one system.
The rest are what make one crate good.

---

## 1. A declaration is a declaration only if something reads it

> **The law.** Before you write a manifest, name the code that will read it. A manifest
> with no reader is not documentation and it is not configuration — it is a cost with no
> counterparty, and it is paid on every edit forever.

This is the most expensive mistake in the folder and it was made at scale. `ESP32/` and
`PI/` hold **261 manifests declaring 441 MQTT topics**, wired into `APK:OS/` by two tracked
symlinks. Because a display folder with `.json` under it gets snapshotted,
`build_os_manifests.py` writes **696 KB** of inlined manifest into
`APK:DOCKERS/APK:audio:WebPortal/SRC/APK:OS/system/trees/Bare Metal.json`, tracked and served to the browser.

And the display it is served for opens by saying:

> *"Nothing here is declared in a manifest and nothing is read off the bus — the machine is
> asked what is physically attached to it, and then the answer is opened to prove it."*
> — `APK:DOCKERS/APK:audio:WebPortal/SRC/APK:OS/Bare Metal/mount-bare-metal/mount-bare-metal.js`

Across all 653 lines of that display: **zero** `fetch(` calls, **zero** references to
`.json`, **zero** references to `ESP32` or `PI`. The generator works, the symlinks work, the
topics are 441-for-441 in sync. It is pointed at a consumer that does not exist.

**The counter-example is the same repository doing it right.** `APK:DOCKERS/APK:audio:WebPortal/SRC/APK:OS/server.py:1499` states
the rule that made `APK:OS/` work: *"A folder says what it is by dropping a display.json in."*
Sixty-eight folders do, and the reader is one function. That is a declaration. Adding a
display is `mkdir` plus a file, and no code changes.

> Write the reader first, or write the manifest and a failing test that reads it. Never the
> manifest alone.

## 2. Every topic belongs to a declared family

> **The law.** A topic string is not free text. Before anything publishes to it, its
> family goes in `contracts/src/topics/tree.ts` with a pattern, a retain class, a payload
> and a producer.

`tree.ts` is the best file in this folder and it says so in its own header:

```ts
/**
 * The declared v41 topic tree (guidelines T1): every family as data —
 * pattern, retain class, payload, roles. This table IS the namespace
 * documentation, and T5 hangs off it: retain policy belongs to the family,
 * never to the publish call-site.
 */
```

**Retain policy belongs to the family, never to the publish call-site.** That single
sentence prevents a whole class of outage, and the table proves it by writing the reasoning
down where the exception lives:

```ts
tests: {
  // live-event, not retained: the family mixes setpoints with one-shot
  // commands (JumpCommand, RunSequence, TriggerSweep), and a retained command
  // re-fires the test on every reconnect.
  pattern: 'APK.audio/Tests/{suite}/{...path}',
  retain: 'live-event',
  …
}
```

Eighteen families are declared. **`BareMetal` appears zero times in that file** — so the 441
manifest topics, plus the two topics a SpaceNavigator probe is publishing on right now,
parse as `{ kind: 'unknown' }`, have no declared retain class, and have no payload schema.

That is not a filing complaint. `egress.test.ts` iterates `TOPIC_FAMILIES` to prove nothing
leaves the building:

```ts
it('refuses every declared topic family', () => {
  for (const family of Object.values(TOPIC_FAMILIES)) { … }
})
```

**A family that is not in the table is not in that test.** The undeclared topic is the one
the egress guard cannot see.

## 3. Say which generation you are

> **The law.** When a folder holds two eras of the same idea, one file names which era is
> the house style and which is legacy. Not in a changelog — in the manifest a new author
> opens first.

The 23 crates in `backend/ComProtocols/` split cleanly in two, and **six independent signals
agree on the same partition**:

| | Generation A — 2021 | Generation B — 2024 |
|---|---|---|
| Edition | `2021` | `2024` |
| `config.ini` | four-topic quad nothing reads | no topic keys; the agent owns its topic in code |
| `apkaudio-contracts` | not a dependency | a dependency |
| Module layout | `src/oa_<thing>_rs/mod.rs` | flat `src/<thing>.rs` |
| Header | `Purpose: lib.rs implementation.` | prose answering a question |
| `#[test]` | typically **0** | 4 – 44 |

Nine crates are pure A. Eight are pure B. Four are mid-conversion and carry both halves —
`apkaudio-ptp` has 44 tests and the shared contracts *and* two `oa_*_rs/` modules *and* the
dead topic quad.

Nothing in the workspace `Cargo.toml`, the README, or any lane says which one to copy. So
the next crate is written by copying whichever neighbour the author opened first, and the
folder gets a twenty-fourth opinion.

**One file already writes the boundary down**, and it is a `config.ini`:

```ini
# NOTE: no topic/topic_listen/topic_publish/topic_ignore keys here.
# This agent takes its broker address as a parameter and owns its topic in
# code; a declared triple that nothing reads is dead config, which the
# validator flags. Only add these keys if the agent actually reads them.
```
— `apkaudio-printers/config.ini`

One file out of twenty-three. Promote it to the workspace manifest and the drift stops.

## 4. Config declares only what the code reads

> **The law.** A key in a config file is a promise that something loads it. Fourteen of
> twenty-three crates declare `topic`, `topic_listen`, `topic_publish` and `topic_ignore`.
> Delete every one the crate does not read.

Dead config is worse than missing config, because it reads as a control. Somebody will edit
`topic_publish` to redirect a stream, watch nothing change, and go looking for the bug in
the broker. The counter-example above is the fix, and it is one comment long.

## 5. Declare that you are not done — in code, where a test can see it

> **The law.** A stub says so in a constant, not in prose, and a test asserts the constant.
> An unimplemented crate that compiles is a crate that will be believed.

`apkaudio-mdns`, `apkaudio-rest` and `apkaudio-websocket` are the best-written unimplemented
code in the repository:

```rust
//! # ⚠️ STUB — not implemented
//!
//! The agent that would run it reports `status = stub` on the bus, so the system
//! does not claim health it does not have.
//!
//! The `cargo new` template `add()` that used to live here has been removed: a
//! function asserting 2 + 2 as a crate's public entry point reads as "someone
//! started this," which is a stronger claim than the truth.

pub const STATUS: &str = "stub";

#[cfg(test)]
mod tests {
    #[test]
    fn crate_is_declared_a_stub() {
        // Guards against this crate quietly appearing implemented. If you
        // implement it, change STATUS and update the README's protocol list in
        // the same commit.
        assert_eq!(super::STATUS, "stub");
    }
}
```

Three things make it work, and all three are worth copying. The status is **greppable**. The
test **fails when someone half-implements it**, which is the moment the lie starts. And the
comment names the *other* file that has to change in the same commit.

> *"a function asserting 2 + 2 as a crate's public entry point reads as 'someone started
> this,' which is a stronger claim than the truth."* — this is the whole ethic of the folder
> in one sentence.

## 6. The header states the contract, and "Purpose: X implementation" is not one

> **The law.** 5–15 lines answering what this module owns, what it must not do, and the
> non-obvious constraint someone would otherwise violate. Undated, present tense. If you
> cannot write a line that is not a restatement of the filename, write no line.

CLAUDE.md §7 already says this. The measurement says how it is going: **122 of 195 backend
source files** open with this, verbatim:

```rust
/**
 * Header: lib.rs
 * Purpose: lib.rs implementation.
 * Description: Logic and implementation for lib.rs implementation.
 *
 * Version: 26.07.05.1
 * Change Log:
 * - 2026-07-05: Initial annotation and documentation added.
 */
```

Nine lines. One tautology stated twice. A dated entry recording that the block was added.
**125 files carry a dated diary line** — the thing §7 names explicitly and `check_prologue.py`
Rule 3 exists to stop. The rule does not reach them because its baseline freezes files
individually only at **20** leading comment lines and this template is nine.

**The counter-example is in the same folder and is three sentences long:**

```rust
// A clock identity is a MAC with FF:FE inserted, so the OUI in it names the
// manufacturer. Non-blocking by contract — see the crate docs; this agent
// resolves from a capture thread.
apkaudio-maclookup = { path = "../apkaudio-MacLookup" }
```
— `apkaudio-ptp/Cargo.toml`

A reader who skips that line does not know why a PTP crate depends on a MAC vendor lookup,
and deletes it. A reader who reads it cannot.

**Do not write dated changelog entries into source.** Git has them, undated prose survives a
rename, and a dated line rots the day after it is written. If an entry records a
*constraint* rather than an *event*, promote that one sentence into the contract and drop
the rest.

## 7. One list, not three

> **The law.** A constant that appears in more than one file is a constant that has already
> drifted. Move it beside the files that need it and delete the copies.

`mqtt_broker_discovery.py` exists because the broker candidate list lived in three chains:

> *"`rust.py` listed the loopback FOURTH of four, behind three public brokers, and
> `find_working_broker()` returns the first socket that answers — so on any bench with an
> internet route it published to test.mosquitto.org and never reached the mosquitto
> listening on that very machine."*

Three copies, already drifted, and the drift was a **disclosure**: an outage failing over to
a public unauthenticated broker, retained, at the exact moment nobody is watching. The fix
is one module, and the header names all three callers and which one was wrong.

The same reasoning is in `APK: Bare-Metal-rust.py`:

> *"One list is the fix for the class, not just for this file."*

**The counter-example is the manifests.** 606 copies of one colour triple
(`{"primary": "#FF9900", "secondary": "#444444", "background": "#2b2b2b"}`) across 261 files,
in a repository where `oneScope/frontend/src/shared/theme.ts` resolves tokens to live CSS
variables. Changing the Bare Metal accent colour is a 606-file edit.

And 951 four-language label blocks — `En`, `Fr`, `De`, `Es` — of which **951 are identical
English**. Four times the bytes and four times the edit cost on every label, for zero
translation. **Do not build a layer you are not using.** Ship `En`, and add the second
language on the day there is a second language.

## 8. The dependency explains itself

> **The law.** A non-obvious dependency carries the sentence that stops the next person
> swapping it for the obvious one.

```toml
# The only crate here that talks to the public internet, and it does so under a
# hard budget: macvendors.com allows 1000 requests a day at 1 per second with no
# key. ureq rather than reqwest because every caller is a blocking discovery
# thread — there is no runtime to borrow, and one GET does not justify pulling
# tokio into an agent that captures raw Ethernet.
[dependencies]
ureq = "2.12"
```
— `apkaudio-MacLookup/Cargo.toml`

That comment survives a dependency-update PR. A bare `ureq = "2.12"` does not.

## 9. A secret is untracked, templated, and honest about its own compromise

> **The law.** The real file is gitignored. A `.example` beside it is tracked. And when a
> secret is burned, the file says so at the top rather than in someone's memory.

```c
#pragma once
// ⚠️ BURNED — this PSK was public on GitHub. Rotate the AP key, then update here.
#define WIFI_SSID     "TP-LINK_GUEST_3F18"
```
— `firmware/ESP32_Beskar2d2/include/secrets.h` — untracked; `secrets.h.example` is tracked

Two things are right here at once. The mechanism (ignored file, tracked template) and the
disclosure (the file names its own exposure where the next person to open it will read it,
instead of in a changelog nobody greps).

## 10. Credentials go through the environment, never through argv

> **The law.** Arguments are visible in `ps` to every user on the box. Environment or a
> mode-600 option file, and the same variable names locally and in CI.

```bash
# Reads its connection from the environment, using the SAME names as the GitHub
# repository secrets, so the identical command works on your machine and in a
# workflow with nothing changed:
#
#   APK_SQL_VENDOR    mariadb | postgres | mssql   (default: mariadb)
#   …
# The password is never passed as a command-line argument -- it goes through the
# environment or a mode-600 option file, because arguments are visible in `ps`
# to every user on the box.
```
— `SQL/apply-schema.sh`

Note the second virtue riding along: **the same names locally and in CI**, so the command
you debug is the command that runs. The header is longer than most of the script and it is
the reason the script is safe.

## 11. Ship the gate with the workspace, and gate the workspace, not one member

> **The law.** A crate nobody builds is a crate that does not compile. If a workspace exists,
> the lane runs `--workspace`.

`backend/ComProtocols/` is its own Cargo workspace — for a good, documented reason:

> *"Cargo requires members to live below their root, so the protocol crates now form their
> own sibling workspace here."*

(A record of the old check.sh, retired in 2240c51e5. No root lane builds either workspace with
`--workspace` today — `./.apk.scripts/check.sh --list` names what is live.)

The consequence was not noticed. `check.sh`'s `apkaudio-core` lane builds `backend/Core`;
`ComProtocols` is a different workspace, so it is never reached. The only crate in it that
any lane touches is named explicitly:

```bash
run_sql_engine() { cd …/ComProtocols || return 1; cargo test -p apkaudio-sql && cargo build -p apkaudio-sql --bins ; }
```

**One of twenty-three.** `apkaudio-ptp` is 3,334 lines and 44 tests. `apkaudio-AVB-Milan` is
2,216 lines and 22. Nothing compiles either, nothing runs the 168 `#[test]` functions in the
workspace, and CI reads a single boolean out of `validated.json`.

**The lane that gets it right is in the same file**, and its comment is why:

```bash
# `cargo test` compiles the bin as a test target but does NOT refresh
# target/debug/sql-capture, so a green test here once left a stale binary on the
# bench that silently ran the previous build. The explicit --bins build is what
# proves the thing actually launched by the orchestrator still compiles.
```

**Ship the gate with the hazard, and write the incident into the gate.** Three lines that
mean nobody ever removes the `--bins`.

## 12. A spec names its implementation, or names that it has none

> **The law.** `ARCHITECTURE.md` already says *"a module gets a spec at L1 before it gets an
> implementation at L2/L4."* The second half has to be recorded, or the first half becomes a
> wishlist nobody can audit.

No manifest in `ESP32/` or `PI/` has a key naming the code that implements it. No `source`,
no `implements`, no `status`. So the only measurement available is a generous substring
search, which puts the ceiling at **15 of 105** ESP32 leaves and **12 of 120** PI leaves.

The gap is visible from the other side too. The spec tree declares **441 MQTT topics for
ESP32 nodes to publish on**. The one real ESP32 firmware in the repository —
`firmware/ESP32_Beskar2d2/` — matches `mqtt` **zero** times. It serves a web page.

Neither half is wrong on its own. What is missing is the field that would have made the
distance between them a number somebody sees every day instead of a discovery.

## 13. The rename is not done until the prose moves

> **The law.** A directory rename that leaves the old name in comments, headers and
> instructions has not finished. Sweep the prose in the same commit, and put a ratchet on
> the count.

`APK_BareMetal/` → `APK:BareMetal/` happened. **145 files still carry 723 mentions of the
old name**, 90 of them inside `APK:BareMetal/` itself — including both `Cargo.toml` headers
that explain the workspace layout, using a path that has not existed for two renames.

Most are harmless prose. Two are not, and they show the two failure shapes:

- `README.md` §"Common Commands" tells you to run `./rust.py`. The file is
  `APK: Bare-Metal-rust.py`. The instruction is wrong for every reader.
- `MQTT Data base/rust.py` is a deprecation shim that `execv`s the canonical copy at a path
  the rename moved. It raises `FileNotFoundError` on every invocation. A shim that cannot
  forward is worse than a deleted file, because it prints a helpful message and then fails.

**And the README describes a tree that is being deleted as it is read**: it says every leaf
of `ESP32/` and `PI/` is a `README.md`, which was true at `HEAD` and is false in the working
tree — and committed gone at `21110b75`, with a `.json` in each place. The August structural audit
(then at `APK:Documentation/003_📖🔧🧩 Manual and Artifacts/APK:BareMetal/MANUAL PROCESSED - AUDIT.md`, now in the manual lane) recorded the same class of defect
as its F2 — *"both README.md and ARCHITECTURE.md document a directory tree that does not
exist"* — fixed it, and it came back within days.

> A README is the only file in a repository that can be wrong without failing. That is
> exactly why it needs a gate rather than a habit.

## 14. Explain the deviation where it is noticed, not where it was decided

> **The law.** When you do the unusual thing, the reason lives in the file where its absence
> looks like a mistake — not in a plan, not in a changelog, not in the commit message.

Every good comment quoted above obeys this and it is worth naming as its own law, because it
is the habit that generates all the others:

- The missing topic keys are explained **in the config file that lacks them** (§4).
- The strange HTTP client is explained **in the `Cargo.toml` line that picks it** (§8).
- The `--bins` build is explained **in the lane that runs it** (§11).
- The capability requirement is explained **in the script that grants it** —
  `grant-net-caps.sh` names each capability, and then the two error messages you will
  actually see without it: *"`raw packet capture denied` from AVB, and `no transport could
  be opened — agent not running` from PTP"*. Neither message mentions capabilities. That is
  precisely why the mapping had to be written down.

**A reason recorded anywhere else is a reason nobody will find at the moment they need it.**

---

## 15. Current drift

What is measured, not obeyed, as of `63dd82a0` and unchanged at `488fa660`. Full workings in the
audit (`BareMetal-Audits_20260829_BAREMETAL_CONSISTENCY_AUDIT.md`).

| Law | Drift |
|---|---|
| 1 · a declaration needs a reader | **261** manifests, **441** topics, **696 KB** shipped; **0** lines of the display read them |
| 2 · every topic has a family | **0** of 441 topics are a declared family; `BareMetal` appears 0× in `tree.ts` |
| 3 · say which generation | **6** correlated signals split 23 crates into two eras; **1** file names the boundary |
| 4 · config declares what is read | **14** of 23 crates carry a four-topic quad; the crates that read it are a subset nobody has counted |
| 5 · declare you are not done | **3** stubs do this perfectly. **0** other unimplemented paths use the pattern |
| 6 · the header is a contract | **122** of 195 backend files carry a tautological header; **125** carry a dated diary line |
| 7 · one list, not three | **606** copies of one colour triple; **951** four-language blocks, all four English |
| 11 · gate the workspace | **1** of 23 crates is reached by a lane; **168** `#[test]` functions are run by nothing |
| 12 · spec names its code | **≤15** of 105 ESP32 leaves and **≤12** of 120 PI leaves; the firmware's MQTT count is **0** |
| 13 · the rename moves the prose | **145** files, **723** mentions of `APK_BareMetal/`; **1** shim that raises on every run |

**The honest summary: the best writing in this repository is in this folder, and it is in the
comments rather than the code.** Generation B of the protocol crates already obeys almost
every law here. It is undeclared, ungated, and outnumbered — and the folder's own README
points a new reader at the older half.

---

## Where to start

Writing a new bare-metal module today:

1. **Copy `apkaudio-printers/`, not `apkaudio-osc/`.** Edition 2024, `apkaudio-contracts`,
   `rumqttc`, flat modules, a `config.ini` carrying only keys the code reads, and a header
   that answers a question.
2. **Add your topic family to `contracts/src/topics/tree.ts` before you publish anything** —
   pattern, retain class, payload, producer, consumers.
3. **If it is not finished, ship the stub contract from §5** — `pub const STATUS` and the
   test that guards it.
4. **Add the lane in the same commit.** A crate nobody builds is a crate that does not
   compile.
5. **Write the header last, from what surprised you** — the constraint you would have
   violated an hour ago. If nothing surprised you, write no header.

Reading one:

- Start at the `Cargo.toml`. If it names `apkaudio-contracts`, you are in Generation B and
  the code will match the house style. If it does not, read the `config.ini` before you
  believe any key in it.
- `contracts/src/topics/tree.ts` is the namespace of record. If a topic is not in it, no
  test covers it and the egress guard cannot see it.

**Related:** `ARCHITECTURE.md` for the rings ·
`Soft Apps` for the same treatment of the screens ·
`Hazards` for what happens when these are ignored.
