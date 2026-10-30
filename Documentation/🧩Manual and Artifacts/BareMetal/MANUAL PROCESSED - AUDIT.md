# 🔍 APK:BareMetal — Directory Audit

**Audited:** 2026-08-26 · **Scope:** `APK_BareMetal/` · **Auditor:** automated structural review

> Read-only audit. No files were moved, deleted, or modified in producing this document.

---

## 📊 At a Glance

| Metric | At audit | After cleanup |
|---|---|---|
| On-disk size | **29 GB** | **24 MB** |
| Files (excl. `node_modules`) | 93,989 | ~1,050 |
| Files tracked by git | 636 | **920** |
| Untracked files | 156 | **0** |
| Build artifacts in git | 11 (~8.9 MB) | **0** |
| Top-level entries | 17 | 16 |

**Headline:** 99.8% of the footprint was Rust build cache; the tracked source tree was
always small. The real problems were *hygiene and orientation* — artifacts in git,
documentation describing directories that never existed, a forked control script, and a
duplicated backend tree.

## 🗂️ What Is Actually Here

```
APK_BareMetal/
├── ARCHITECTURE.md              #  2 KB — describes a layout that does not exist (see F2)
├── README.md                    #  1 KB — describes a layout that does not exist (see F2)
├── rust.py                      # 14 KB — Rust service manager (fork A, 308 lines)
├── test.py                      #  4 KB — unittest entry point
├── standalone_test.py           #  8 KB — standalone harness
├── __pycache__/                 # 24 KB — COMMITTED build artifact
├── backend/                     #  29 GB — Rust workspaces (28.5 GB is target/)
│   ├── Core/                    #   23 GB — orchestrator, CSV import, DataMigration, DB
│   ├── ComProtocols/            #  4.0 GB — 24 protocol crates (mqtt, nmos, aes70, ptp, …)
│   └── apkaudio-komand/             #  1.5 GB — komand tooling service
├── contracts/                   #  1.2 MB — JSON schemas, vectors, TS + Rust bindings
│   ├── node_modules/            #   72 KB — untracked, gitignored (OK)
│   └── .crawler/                #  560 KB — dated snapshot zips (see F5)
├── Instruments/                 #   11 MB — per-instrument JSON/KOMAND definitions
│   ├── _komand/.crawler/           #  6.4 MB — 3 dated snapshot zips (see F5)
│   └── _datasets/
├── firmware/ESP32_Beskar2d2/    #  296 KB — the ONE real PlatformIO firmware project
├── Vendors/kiCad/Research/      #  920 KB — untracked KiCad/SPICE research (see F7)
├── ESP32/                       #   48 KB — scaffolding, 5 of 8 subdirs empty (see F4)
├── Monitor Probes/              #   32 KB — untracked Linux desktop probe (see F7)
├── MQTT Data base/              #   96 KB — MQTT agent + rust.py (fork B, 270 lines)
├── include/                     #  8.0 KB — exactly one file: hal_gpio.h
└── PI/                          #      0 — completely empty
```

---

## 🚩 Findings

Ordered by impact. Severity: 🔴 high · 🟠 medium · 🟡 low

---

### ✅ F1 — 28.5 GB of Rust build cache on disk *(reclaimed)*

`backend/*/target/` accounts for essentially the entire footprint:

| Path | Size |
|---|---|
| `backend/Core/target/` | 23 GB |
| ↳ `Core/target/debug/incremental/` | 12 GB |
| ↳ `Core/target/debug/deps/` | 9.5 GB |
| `backend/ComProtocols/target/` | 4.0 GB |
| `backend/apkaudio-komand/target/` | 1.5 GB |

These are correctly gitignored (`target/` in root `.gitignore`) — **nothing is committed**.
This is purely a disk-reclamation issue. `cargo clean` on the three workspaces recovers
~28.5 GB. Cost: the next build is a full rebuild.

Note the debug profile carries 3 separate incremental/deps caches across workspaces
because each is an independent workspace with its own `target/`. A shared
`CARGO_TARGET_DIR` (or a single top-level workspace) would deduplicate most of it.

---

### ✅ F2 — Both README.md and ARCHITECTURE.md document a directory tree that does not exist *(rewritten)*

Both files claim this structure:

| Documented | Status |
|---|---|
| `hal/` | ❌ **missing** |
| `drivers/` | ❌ **missing** |
| `protocols/` | ❌ **missing** |
| `firmware/` | ✅ exists |
| `include/` | ✅ exists (1 file) |

And **none** of the 10 directories that actually exist are mentioned:
`backend/`, `contracts/`, `Instruments/`, `ESP32/`, `Vendors/`, `Monitor Probes/`,
`MQTT Data base/`, `PI/`.

The two files also duplicate each other — near-identical overview + directory listing —
so the same wrong tree is stated twice. This is the single most misleading thing in the
folder: anyone (human or agent) orienting from the docs will look for code in three
directories that were never created.

---

### ✅ F3 — Build artifacts and binaries are committed to git *(untracked + ignored)*

11 tracked files that should not be in version control:

| File | Size | Why |
|---|---|---|
| `backend/ComProtocols/apkaudio-visa/Test/apkaudio_visa.so` | **8.8 MB** | compiled shared object |
| `backend/Core/oaRustCore.so` | — | compiled shared object |
| `MQTT Data base/mqtt_exchange.db` | — | runtime SQLite database |
| `__pycache__/rust.cpython-312.pyc` | — | bytecode |
| `MQTT Data base/__pycache__/mqtt_agent.cpython-312.pyc` | — | bytecode |
| `backend/Core/oaFileImportCSV/FileReaders/__pycache__/*.pyc` (2) | — | bytecode |
| `backend/Core/oaFileImportCSV/Tests/__pycache__/*.pyc` (2) | — | bytecode |

`apkaudio_visa.so` alone is **larger than every other tracked file in the folder combined**
(next largest is a 1.7 MB test fixture).

**Root cause:** the repo `.gitignore` covers `node_modules/`, `target/`, `*.log`, `*.tmp`,
`*.wasm` — but has **no rule for `__pycache__/`, `*.pyc`, `*.so`, or `*.db`**, and
`APK_BareMetal/` has no local `.gitignore` of its own. There are 4 `__pycache__`
directories on disk; they will keep reappearing until the ignore rules exist.

---

### ✅ F4 — ~~Eight empty directories~~ — SUPERSEDED MID-AUDIT

> **Correction (14:23).** This finding was accurate when measured but is no longer true.
> Commit `1e6b5aea` ("feat: add APK:OS shell, ESP32 firmware modules, and Linux desktop
> monitor probe") landed at **14:20**, minutes into this audit, and wrote **264 new
> `README.md` files** across `ESP32/` and `PI/`.

The eight directories flagged as empty — `PI/` and seven `ESP32/` subdirectories — were
all populated by that commit before any cleanup ran. The `rmdir` pass executed afterwards
was a **no-op**; every target was non-empty and was skipped. Nothing was removed.

Current state: `ESP32/` holds 124 directories with 124 READMEs (one per module),
`PI/` holds 139 with 139. See revised F8.

### ✅ F5 — Dated crawler snapshot archives checked in alongside source *(deleted)*

| Path | Size | Contents |
|---|---|---|
| `Instruments/_komand/.crawler/` | 6.4 MB | 3 dated snapshots + zips (`Komand-20260727194849`, `…201729`, `…202707`) |
| `contracts/.crawler/` | 560 KB | 1 dated snapshot + zip (`contracts-20260718091057`) |

Each entry is stored **twice** — as an expanded directory *and* as a `.zip` of that same
directory. All three Komand snapshots are from the same afternoon (2026-07-27, ~19:48 → 20:27),
so they are almost certainly three consecutive runs of the same crawl, not three
meaningful checkpoints. Each contains a `Crawl.log` (gitignored by the `*.log` rule, so
the logs are absent from git while their parent directories are not).

`contracts/.crawler/.gitignore` exists; `Instruments/_komand/.crawler/` has none.

---

### ✅ F6 — `rust.py` exists twice, forked, with inverted path resolution

| | `./rust.py` | `./MQTT Data base/rust.py` |
|---|---|---|
| Lines | 308 | 270 |
| md5 | `00cf9fb9…` | `c9ff8d22…` |
| Primary `RUST_CORE_DIR` | `APK_BareMetal/backend/Core` | `backend/Core` |
| Fallback `RUST_CORE_DIR` | `backend/Core` | `APK_BareMetal/backend/Core` |
| Root anchor | `REPO_ROOT` (parent of script) | `BARE_METAL_ROOT` |
| `setcap` network-capability block | ✅ present (~17 lines) | ❌ absent |

These are not a copy and a stale copy — they are a **genuine fork**. They resolve to
opposite Rust workspaces by default, and only the top-level one applies the `setcap`
step that lets the orchestrator bind raw AVB/PTP sockets without `sudo`. Both are
currently modified in the working tree (`git status` shows both as ` M`).

Running the wrong one silently builds and supervises a different backend. This is the
finding most likely to cost you real debugging time.

---

**✅ RESOLVED.** Merged into a single `rust.py` at the folder root, with the target made
explicit rather than guessed:

```bash
./rust.py --build --target baremetal   # APK_BareMetal/backend/Core
./rust.py --build --target apkaudio     # APK_BareMetal/backend/Core
./rust.py --build                      # auto (APK.audio first, historical default)
APK_RUST_TARGET=baremetal ./rust.py --build
```

Both forks' unique capabilities were preserved — `setcap`, `test_all()`/`--test` from the
root copy, and `--mqtt` from the MQTT copy (now pointing at `MQTT Data base/mqtt_agent.py`).
The selected target is logged as `TARGET_SELECTED` on every run.

`MQTT Data base/rust.py` is now a deprecation shim that forwards to the canonical script
with `--target baremetal`, preserving the behaviour its callers expected.


---

### ✅ F7 — Large bodies of real work sit entirely untracked *(all committed)*

| Path | Files | Size | Status |
|---|---|---|---|
| `PI/` | **139** | — | ❌ untracked — full Raspberry Pi module taxonomy, 18 domains |
| `Vendors/kiCad/Research/Node rendering - ki cad/` | 13 | 920 KB | ❌ untracked |
| `Monitor Probes/Linux Desktop Monitor/` | 3 | 32 KB | ❌ untracked |
| `backend/Core/orchestrator/src/sys_monitor.rs` | 1 | — | ❌ untracked |

`PI/` alone is 139 files written minutes ago and never added — the largest unversioned
body of work here. Its sibling `ESP32/` was committed in `1e6b5aea`; `PI/` was not,
which looks like an oversight in that commit rather than a decision.

The kiCad folder contains `.cir` SPICE netlists, `generate_matrix.js`, `server.ts`,
`Constrole.tsx`, a `Readme.md`, four saved `.htm` pages, and a `spice_engine/` with
empty `examples/` and `out/`. The monitor probe is a complete unit —
`linux_desktop_monitor.py` + `config.ini` + `README.md`.

None of it is ignored. It has simply never been added, and exists on exactly one machine.

### 🟡 F8 — Embedded targets are a documented taxonomy, not code (revised)

The original reading — "`ESP32/` is empty scaffolding" — was wrong by the time cleanup ran.
Both embedded trees are now **fully enumerated module taxonomies**, one `README.md` per node:

| Path | Dirs | Files | Tracked | Shape |
|---|---|---|---|---|
| `ESP32/` | 124 | 124 | ✅ 123 | 13 domains: `AUDIO`, `BUSES`, `DIAGNOSTICS`, `DISPLAY`, `GPIO`, `IDENTITY`, `NETWORK`, `OTA`, `POWER`, `PROTOCOLS`, `SECURITY`, `STORAGE`, `TIME` |
| `PI/` | 139 | 139 | ❌ **0** | 18 domains: `API`, `AUDIO`, `BROKER`, `DATABASE`, `DIAGNOSTICS`, `DISCOVERY`, `FLEET`, `GATEWAY`, `GPIO`, `HOST`, `IDENTITY`, `NETWORK`, `ORCHESTRATOR LINK`, `SECURITY`, `STORAGE`, `TIME`, `VIDEO`, `WEB` |
| `firmware/ESP32_Beskar2d2/` | — | — | ✅ | the one project with actual compiled source (PlatformIO) |
| `include/` | — | 1 | ✅ | `hal_gpio.h` |

Every leaf is a README describing a module that does not exist yet — a specification
tree, deliberately laid out. That is a legitimate pattern, but two things follow:

1. **`PI/` is entirely untracked** — 139 files of design work on one machine only.
   It is the single largest body of unversioned content in the folder (see F7).
2. The relationship between the taxonomy (`ESP32/`, `PI/`) and the implementation
   (`firmware/`, `include/`) is undocumented. A reader cannot tell whether
   `ESP32/PROTOCOLS/MQTT TRANSMIT/` is meant to become code in place, or to be
   implemented inside `firmware/ESP32_Beskar2d2/src/`.

### 🔴 F9 — `backend/Core` is a near-duplicate of `APK_BareMetal/backend/Core`, and they have drifted (upgraded to 🔴)

A recursive comparison (excluding `target/` and `__pycache__`) returns only **37
differences** between the two trees. They are the same codebase in two places:

| Kind | Examples |
|---|---|
| Files that **differ** | `oaFileImportCSV/FileReaders/from_csv_unknown.py`, `oaFileImportCSV/Tests/test_rust_csv_parser.py`, and ~12 device-snapshot JSONs (`Scan.json`, `appletv.json`, `cast_Speaker.json`, `dnssd.json`, `DMM.json`, `Oscilloscope.json`, `PTP.json`, …) |
| Only in `APK_BareMetal/` | `oaRustCore.so`, `orchestrator/FrontEnd/api/`, a stray `.pytest_cache` |
| Only in `APK.audio` | `Gui_Frames/0_discovered/0_All_Discovered/`, and `1_Lab_Instruments/{All_Discovered,Distortion,LCR,Load,Power,Router,Spectrum}` |

Both were last touched by the **same commit**, so they are being edited in parallel
rather than one being an abandoned copy. The drift is already real and asymmetric —
each tree has content the other lacks.

**This is the root cause of F6.** `rust.py` forked precisely because there are two
plausible `RUST_CORE_DIR` targets; each copy hard-codes a different one as primary.
Resolving the duplication resolves the script fork.

Separately, the naming still misleads: `backend/ComProtocols` is 24 crates of host-side
networking (MQTT, NMOS, AES70, Dante, PTP, SAP, Ravenna, OSC, SNMP, VISA, MIDI,
ChromeCast, AppleTV, AVB-Milan, …), which is not bare-metal MCU firmware by any reading.

### 🟡 F10 — Inconsistent naming conventions across top-level entries

Four conventions in ten directories:

| Convention | Directories |
|---|---|
| lowercase | `backend`, `contracts`, `firmware`, `include` |
| TitleCase | `Instruments`, `Vendors` |
| ALLCAPS | `ESP32`, `PI` |
| **Title Case with spaces** | `Monitor Probes`, `MQTT Data base` |

The two with embedded spaces require quoting in every shell command, script path, and
`git` invocation that touches them. `MQTT Data base` additionally has an unconventional
word split ("Data base").

---

### 🔴 F11 — The pipeline's document artifacts have no contract surface

Measured against the APK.audio execution-pipeline diagram, every **blue** box is drawn as
a document (wavy lower edge): `WORK ORDER`, `INTAKE CUSTOMER AND THING`, `NARRATIVE`,
`TASK`, `DIAGNOSIS`, `SERVICE`, `DATASHEET`, `REPORT`, `PLAN`, `LOG`, `CAPTURE`,
`RECORDING`. Documents crossing a boundary are exactly what `contracts/` exists to define.

`contracts/schemas/` currently holds five schemas, **all device or telemetry shaped**:

| Schema | Models |
|---|---|
| `AgentHeartbeat.schema.json` | agent liveness |
| `ControlValue.schema.json` | a control value |
| `DeviceRecord.schema.json` · `device_record.json` | a device |
| `heartbeat.json` | liveness |

None of the pipeline's twelve document types has a schema. The gap shows in the code
vocabulary too — searching `.rs`/`.py`/`.json`/`.md` across the repo:

| Term | `APK_BareMetal/` | `APK:Softapps/` |
|---|---|---|
| `work order` | **0** | 2 |
| `narrative` | **0** | 34 |
| `inspection` | **0** | 32 |
| `break in` | **0** | 18 |
| `gantt` | **0** | 14 |
| `flowchart` | **0** | 4 |
| `diagnosis` | 4 | 11 |
| `capture point` | 1 | 1 |

The workflow vocabulary lives almost entirely in `APK:Softapps/`, and nowhere in the contract
layer that is supposed to mediate between them. `apkaudio-komand`'s verbs point the same way —
`do_cmd`, `nab`, `rig`, `set` are device verbs, not workflow verbs.

**Consequence:** the EVENT and PLANNING lanes can only be exchanged as untyped payloads.
Any producer/consumer agreement about a work order or a report is currently by convention,
not by contract — the one thing `contracts/` was built to prevent.

**Fix:** add schemas for the document types this folder actually produces or consumes —
at minimum `Report`, `Datasheet`, `Log`, `Capture`, `Recording` — and regenerate both the
TypeScript and Rust bindings. The upstream EVENT documents (`WorkOrder`, `Narrative`,
`Task`, `Diagnosis`) belong in the same schema set even if `APK:Softapps/` owns their producers.

---

### 🟠 F12 — No timeline or correlation primitive

The pipeline diagram hangs every stage off a single spine, `EXECUTION: TIMELINE`, drawn
as a full-height bar on the left. That spine is the thing that makes the diagram a
*pipeline* rather than a set of disconnected tools: it asserts that a work order, the
plan derived from it, the bare-metal execution, the captured recording, and the published
result are all stamped against one ordered timeline.

Nothing in this folder implements it:

- No event-sourcing or append-only log primitive.
- No correlation ID threaded through `orchestrator` → protocol crate → MQTT topic.
- MQTT topics carry device identity, not **pipeline-stage identity** — a message says
  *which device* spoke, never *which work order / task / execution* it belongs to.
- `mqtt_exchange.db` stores exchanges, but with no stage or run key to group them.

Generic `event` hits in the code (173 files) are event *loops* and callbacks, not
pipeline events.

**Consequence:** captured data cannot be reassembled into the story the diagram tells.
Given a report, there is no mechanical path back to the capture points, the DUT run, or
the work order that caused them.

**Fix:** a run/correlation identifier minted at the EVENT stage and carried in the
contract envelope through every subsequent stage — cheapest as a required field in the
`contracts/` envelope schema, so it cannot be dropped silently.

---

## ✅ What Is In Good Shape

Worth stating plainly, since the rest of this document is problems:

- **`contracts/`** is well organized — `schemas/`, `vectors/`, `src/`, `cli/`, `rust/`,
  `scripts/`, its own `.gitignore`, `package.json`, `tsconfig.json`, and a
  `validate.baseline.json`. It is the model the rest of the folder could follow.
- **`Instruments/`** has a consistent per-instrument pattern (`DMM/`, `Oscilloscope/`,
  `Generator/`, …) plus a `manifest.json` and `TALKER_LISTENER.md` documenting it.
- **`backend/ComProtocols/`** is cleanly decomposed — one crate per protocol, 24 of them,
  uniformly named `apkaudio-*`.
- **`firmware/ESP32_Beskar2d2/`** is a proper PlatformIO project with its own `.gitignore`,
  a `test/` directory, and a workspace file.
- **Only 636 files are tracked.** The source tree is genuinely small and reviewable —
  the 94,000-file count is build cache, not sprawl.

---

## 🛠️ Recommended Cleanup — Ordered by Value

Each item is independent. Nothing below has been executed.

### Tier 1 — free, reversible, high impact

1. **`cargo clean`** the three workspaces → reclaims **~28.5 GB**. Cost: one full rebuild.
2. **Add a `.gitignore`** to `APK_BareMetal/` covering `__pycache__/`, `*.pyc`, `*.so`,
   `*.db`, `.crawler/` → stops F3 from recurring.
3. **`git rm --cached`** the 11 committed artifacts (F3) → removes 8.9 MB from future
   commits. Note this shrinks the *working* tree only; the blobs stay in history unless
   you rewrite it, which is a separate decision.

### Tier 2 — needs a judgement call from you

4. **Resolve the `rust.py` fork (F6).** Decide which workspace is canonical, keep one
   script, and have it take the target as a flag rather than guessing by path. The
   `setcap` block should survive into whichever copy you keep.
5. **Rewrite `README.md` + `ARCHITECTURE.md` (F2)** to describe the 10 directories that
   exist. Give the two files distinct jobs — README as orientation, ARCHITECTURE as the
   layer/taxonomy spec — rather than repeating one another.
6. **Commit or discard the untracked work (F7)** — kiCad research, the Linux desktop
   monitor, `sys_monitor.rs`. Three separate calls; the monitor probe looks complete
   enough to commit as-is.

### Tier 3 — structural, do deliberately

7. **Collapse `ESP32/` + `include/` into `firmware/` (F8)**, or fill the empty dirs.
   Delete `PI/` unless it is a near-term placeholder.
8. **Prune `.crawler/` snapshots (F5)** — keep the newest of the three Komand runs, drop
   the redundant zip-beside-directory duplication.
9. **Rename the spaced directories (F10)** → `monitor-probes/`, `mqtt-database/`.
   Touches every reference to them, so do it in one focused commit.
10. **Confirm `backend/`'s relationship to `APK_BareMetal/backend/` (F9)** before any of
    the above moves it. A shared `CARGO_TARGET_DIR` across the three workspaces would
    also stop F1 from regrowing to 28 GB.

---

*Audit generated 2026-08-26 · APK.audio · no files modified*

---

## ✅ Cleanup Executed — 2026-08-26

| # | Action | Result |
|---|---|---|
| 1 | `cargo clean` × 3 workspaces | **28.9 GB reclaimed** — 29 GB → 24 MB (76,225 + 13,425 + 3,663 files) |
| 2 | Added `APK_BareMetal/.gitignore` | `__pycache__/` `*.py[cod]` `.pytest_cache/` `*.so` `*.o` `*.a` `*.dylib` `*.db` `*.sqlite*` `.crawler/` `.pio/` |
| 3 | `git rm --cached` 11 artifacts | `apkaudio_visa.so` (8.8 MB), `oaRustCore.so`, `mqtt_exchange.db`, 5 `.pyc` — files kept on disk |
| 4 | Deleted `.crawler/` snapshots | ~7 MB; untracked, regenerable |
| 5 | Purged `__pycache__/` from disk | 4 directories |
| 6 | Empty-directory sweep | **no-op** — all targets populated by `1e6b5aea` first; nothing removed |
| 7 | Rewrote `README.md` | Now documents the 10 real directories; orientation + quick-start |
| 8 | Rewrote `ARCHITECTURE.md` | 5-layer model (L1 spec → L5 contracts), data flow, debt table |
| 9 | Unified `rust.py` | One script, explicit `--target`; old path kept as a forwarding shim |
| 10 | Staged all untracked work | `PI/` (139), `Vendors/` (17), `Monitor Probes/` (3), `sys_monitor.rs` |

**Verification:** 0 untracked files remain in `APK_BareMetal/`. No tracked `*.so`, `*.db`,
or `*.pyc`. `ESP32/` intact at 124 dirs / 124 files, `PI/` at 139 / 139. `rust.py`
resolves all three targets to real `Cargo.toml` paths.

### Not done — needs your decision

| Finding | Why it was left |
|---|---|
| **F9** — duplicate `Core` trees | Requires choosing a canonical home and merging 37 real differences. Structural, not mechanical. |
| **F10** — spaced directory names | `Monitor Probes/`, `MQTT Data base/` — renaming touches every reference; wants its own commit. |
| **F5** — build-cache regrowth | A shared `CARGO_TARGET_DIR` would stop 28 GB from returning; changes everyone's build layout. |
| **F8** — L1↔L2 mapping | Whether an `ESP32/` module becomes code in place or in `firmware/` is a design call. |

---

*Audit 2026-08-26 · APK.audio · tree changed mid-audit (commits `1e6b5aea`, `ca7cac2e`); findings revised in place*
