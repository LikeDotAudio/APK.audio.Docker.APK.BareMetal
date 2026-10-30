# 🏛️ APK:BareMetal — Architecture

**Written & Maintained by Anthony P. Kuzub** (`i @ Like . audio`)

Layer boundaries, data flow, and the rules that govern them.
For "what is this folder and where do I click", see README.md.

---

## 🌌 Position In The Ecosystem

`APK:BareMetal` is the hardware-facing half of `APK.audio`. It owns everything from
physical pins up to the message boundary; `APK.audio` owns everything
above it.

```
┌──────────────────────────────────────────────────────────┐
│  APK.audio — kernel, GUI, orchestration policy        │
└───────────────────────────▲──────────────────────────────┘
                            │  contracts/  ← the only sanctioned boundary
┌───────────────────────────┴──────────────────────────────┐
│  APK:BareMetal                                            │
│                                                           │
│   L4  backend/         Rust services (host-side)          │
│       ├── Core/               orchestrator, import, DB     │
│       ├── ComProtocols/       22 protocol crates           │
│       └── apkaudio-komand/        command tooling              │
│                                                           │
│   L3  Instruments/     Instrument command definitions      │
│       MQTT Data base/  Ingest + SQLite exchange            │
│       Monitor Probes/  Host telemetry                      │
│                                                           │
│   L2  firmware/        Buildable MCU projects              │
│       include/         Shared C/C++ HAL headers            │
│                                                           │
│   L1  ESP32/  PI/      Module taxonomy (specification)     │
└──────────────────────────────────────────────────────────┘
                            │
                     physical hardware
```

---

## 📐 The Five Layers

### L1 — Specification · `ESP32/`, `PI/`

A **taxonomy, not code.** Each leaf is a single `README.md` defining one module's
responsibility. Nothing compiles here.

| Tree | Modules | Domains |
|---|---|---|
| `ESP32/` | 124 | `AUDIO` `BUSES` `DIAGNOSTICS` `DISPLAY` `GPIO` `IDENTITY` `NETWORK` `OTA` `POWER` `PROTOCOLS` `SECURITY` `STORAGE` `TIME` |
| `PI/` | 139 | `API` `AUDIO` `BROKER` `DATABASE` `DIAGNOSTICS` `DISCOVERY` `FLEET` `GATEWAY` `GPIO` `HOST` `IDENTITY` `NETWORK` `ORCHESTRATOR LINK` `SECURITY` `STORAGE` `TIME` `VIDEO` `WEB` |

The split reflects capability, not preference: **ESP32 = deterministic I/O and timing**
(buses, GPIO, codecs, PTP slave, OTA). **Pi = services and state** (broker, database,
gateway, fleet, API, video).

**Rule:** a module gets a spec at L1 before it gets an implementation at L2/L4.

### L2 — Firmware · `firmware/`, `include/`

Where L1 specs become flashable images. `firmware/ESP32_Beskar2d2/` is the reference
PlatformIO target — `src/` (`main.cpp`, `drivers/`, `sensors/`, `TCA9548A.cpp`,
`webpage.cpp`), `lib/`, `include/`, `test/`, `partitions.csv`.

`include/hal_gpio.h` is the shared pin abstraction. **Rule:** anything a second firmware
target would need belongs in `include/`, not in a project's private `include/`.

### L3 — Device Domain · `Instruments/`, `MQTT Data base/`, `Monitor Probes/`

Describes **devices and their observations**, independent of transport.

- `Instruments/` — 13 classes (`DMM`, `Oscilloscope`, `Generator`, `Spectrum`, `VNA`,
  `SMU`, `LCR`, `Load`, `Power`, `Counter`, `DAQ`, `Distortion`, `Router`), each with
  JSON/KOMAND command definitions; `manifest.json` indexes them; `TALKER_LISTENER.md`
  defines the talker/listener roles.
- `MQTT Data base/` — `mqtt_agent.py` ingests, `mqtt_db_manager.py` owns the schema,
  `mqtt_exchange.db` is the local store.
- `Monitor Probes/` — host telemetry onto the same fabric.

### L4 — Services · `backend/`

Host-side Rust. Despite the folder name, **this is not MCU code.**

| Workspace | Role |
|---|---|
| `Core/` | `orchestrator/` → binary `apkaudio-orchestrator`; plus `oaFileImportCSV/`, `DataMigration/`, `Database/`, `RustFileHandlers/`, `TestOrchestrator/`, `doclinks/` |
| `ComProtocols/` | one crate per protocol, uniformly `apkaudio-*` — `aes70` `AppleTV` `AVB-Milan` `ChromeCast` `Dante` `dnssd` `ember` `MacLookup` `mdns` `midi` `mqtt` `nmos` `osc` `printers` `ptp` `ravenna` `rest` `sap` `smpte2138` `snmp` `visa` `websocket` |
| `apkaudio-komand/` | command tooling — `verbs/`, `tools/`, `converters.rs`, `repository.rs` |

**Rule:** one protocol per crate. A protocol crate speaks its wire format and nothing
else; correlation and policy live in `Core/orchestrator`.

### L5 — Boundary · `contracts/`

The **only** sanctioned interface between BareMetal and APK.audio.

```
contracts/
├── schemas/              JSON Schema — the source of truth
├── vectors/              conformance fixtures: topics.json, identity.json, payloads/
├── src/ · cli/           TypeScript bindings + tooling
├── rust/                 Rust bindings (own crate + tests)
├── scripts/              codegen & validation
└── validate.baseline.json
```

**Rule:** schema first, then regenerate both bindings, then update vectors. A payload
shape that exists in only one language has already broken the contract.

---

## 🧭 Position In The Execution Pipeline

The layer model above describes **how this folder is built**. This section describes
**where it sits in the work** — mapped to the APK.audio execution-pipeline diagram.

The two views are orthogonal and both are needed: the pipeline runs left-to-right in
*time*, the layers stack bottom-to-top in *abstraction*. This folder occupies two
non-adjacent regions of the pipeline, which is the single most important thing to
understand about it.

```
EVENT  ─────────────────────────────────────────────────  APK:Softapps/  (not here)
  work order → intake → narrative → task → diagnosis
             → service → datasheet → report

PLANNING  ──────────────────────────────────────────────  APK:Softapps/  (not here)
  gantt → plan

EXECUTION: DESIGN  ─────────────────────────────────────  APK:Softapps/  (not here)
  program design → flowchart → ┬─ CAD → simulation → test the test
                               └─ splink: interfaces → drawing
                                                        │
        ┌───────────────────────────────────────────────┘
        ▼
  ╔═══════════════════════════════════════════════════╗
  ║  CONNECT: BARE METAL → EXECUTION: BARE METAL      ║  ◀── THIS FOLDER
  ║  ESP32/  PI/  firmware/  include/                 ║
  ╚═══════════════════════════════════════════════════╝

DUT LOOP  ──────────────────────────────────────────────  partial
  pre-service → device under test → test results → inspection
              → services performed → break-in → reports
  Instruments/ supplies the command vocabulary; the loop itself is unimplemented.

  ╔═══════════════════════════════════════════════════╗
  ║  EXECUTION: CAPTURE POINTS · EXECUTION: MONITOR   ║  ◀── THIS FOLDER
  ║      → LOG · CAPTURE · RECORDING                  ║
  ║  Monitor Probes/  MQTT Data base/  ComProtocols/  ║
  ╚═══════════════════════════════════════════════════╝
                            │
                            ▼
                     Data ──→ EXECUTION: PUBLISH        partial (contracts/)

EXECUTION: TIMELINE  ───────────────────────────────────  ❌ no primitive exists
  (the spine every stage above is stamped against)
```

### Ownership by stage

| Pipeline stage | Owner | Status |
|---|---|---|
| EVENT (8 document stages) | `APK:Softapps/` | ❌ not here |
| PLANNING → PLAN | `APK:Softapps/` | ❌ not here |
| EXECUTION: design, CAD, simulation, splink, drawing | `APK:Softapps/` | ❌ not here |
| **CONNECT / EXECUTION: BARE METAL** | `firmware/` `include/` `ESP32/` `PI/` | ✅ **owned** |
| DUT loop | `Instruments/` | 🟡 vocabulary only |
| **CAPTURE POINTS · MONITOR** | `Monitor Probes/` `backend/ComProtocols/` | ✅ **owned** |
| **LOG · CAPTURE · RECORDING** | `MQTT Data base/` | ✅ **owned** |
| Data → PUBLISH | `contracts/` | 🟡 transport yes, no publish stage |
| EXECUTION: TIMELINE | — | ❌ unimplemented |

### Consequences

1. **This folder owns two disjoint pipeline regions**, not one. The bare-metal region
   (specs + firmware) and the capture region (probes + protocols + store) are separated
   in the pipeline by design and DUT stages this folder does not own. The `backend/`
   naming obscures that: 22 host-side protocol crates serve the **capture** region, not
   the bare-metal one.

2. **Blue boxes are documents; orange bars are processes.** Every EVENT-lane box in the
   pipeline is a document artifact. That makes them contract surfaces — see the debt
   table for what `contracts/schemas/` is currently missing.

3. **Nothing implements the timeline spine.** Every stage in the diagram is stamped
   against a shared `EXECUTION: TIMELINE`. There is no event-sourcing, correlation-id,
   or timeline primitive in this folder; MQTT topics carry no pipeline-stage identity.

---

## 🔄 Data Flow

**Upward — observation:**

```
sensor / instrument
   → firmware (L2)  or  protocol crate (L4)
   → orchestrator correlates against Instruments/ (L3)
   → MQTT topic shaped by contracts/ (L5)
   → APK.audio
```

**Downward — command:**

```
APK.audio
   → contract-validated message (L5)
   → orchestrator resolves target (L4)
   → protocol crate frames it (L4)  or  firmware actuates (L2)
   → hardware
```

Both directions cross exactly one boundary: `contracts/`.

---

## ⚙️ Build & Runtime

| Concern | Mechanism |
|---|---|
| Rust services | `rust.py` — `cargo build`, supervision, health checks, MQTT status |
| Privileges | `setcap` on the orchestrator binary for raw AVB capture and PTP port binding — avoids per-run `sudo` |
| Firmware | PlatformIO (`pio run -t upload`) |
| Contracts | `npm run validate` against `validate.baseline.json` |
| Tests | `test.py` (suite) · `standalone_test.py` (per-component) |

Each Rust workspace carries its own `target/`, so build cache is **triplicated** and
reaches tens of GB. A shared `CARGO_TARGET_DIR` would deduplicate it.

---

## ⚠️ Known Architectural Debt

Full detail in AUDIT.md.

| ID | Issue | Consequence |
|---|---|---|
| **F9** | `backend/Core/` near-duplicates `APK_BareMetal/backend/Core/`; both actively edited, already drifting | Two sources of truth for L4 |
| **F6** | `rust.py` forked in two locations with inverted `RUST_CORE_DIR` resolution | Running the wrong copy silently targets the other tree |
| **F7** | `PI/` (139 files) untracked | L1 spec for the Pi side exists on one machine |
| **F8** | L1↔L2 mapping undocumented | Unclear whether an `ESP32/` module becomes code in place or inside `firmware/` |
| — | `backend/` naming | 22 host-side network crates live under "BareMetal" — and they serve the *capture* region, not the bare-metal one |
| **F11** | `contracts/schemas/` models only devices — no `WorkOrder`, `Task`, `Diagnosis`, `Report`, `Plan` | The pipeline's document artifacts have no contract surface |
| **F12** | No timeline / correlation primitive | Pipeline stages cannot be stitched into one `EXECUTION: TIMELINE` |

---

*© 2026 APK.audio — Written by Anthony P. Kuzub. MIT Licence.*
