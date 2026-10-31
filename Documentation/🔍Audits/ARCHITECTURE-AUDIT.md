# 🔍 Architecture audit — NODE.BareMetal (2026-10-30)

Audited against the APK.audio multi-repo architecture standard: coupling, boundaries, duplication, contracts.
← [Audits](INDEX.md) · Improvements: [🛣Roadmap/IMPROVEMENTS.md](../%F0%9F%9B%A3Roadmap/IMPROVEMENTS.md)

## Bounded context
The terminal-node image: a Python supervisor (PID 1, `SRC/Manager.py` + `SRC/Baremetal:Manager/`) running the node's own services — the Rust orchestrator (protocol hunters + VISA, `/api/frames`), komand, the bus-to-SQLite exchange and the interface report. Rust (Core workspace, ~180 `.rs` files) + Python (~11.8k lines) + an ESP32 firmware tree (`FIRMWARE/ESP32_Beskar2d2`, PlatformIO). 273 tracked files outside `Documentation/`.

Sampled: `Docker/Dockerfile`, `Docker/docker-compose.yml`, `SRC/Core/Cargo.toml`, `SRC/agents.json`, `SRC/requirements.txt`, `SRC/Manager.py`, `SRC/Baremetal:Manager/bus_watch.py`, `SRC/Core/ORCHESTRATOR:hunter:VISA/src/{api.rs,mqtt.rs}`, the `*_tests.rs` that read sibling files, `SRC/test/`, `Documentation/CONTRACTS.md`, the smoke page. Not sampled: the firmware sources, `DATABASE:schema:SQL`, the per-instrument hunters.

## Context map
| Talks to | How (topic / endpoint / file / import) | Relationship |
|---|---|---|
| monorepo `contracts/` (Rust `apkaudio-contracts`, Python `apkaudio_contracts`) | Rust: git dep on APK.plugin.SDK `sdk-v0.5`, `[patch]`ed to `SRC/contracts/rust`; Python: staged at `/app/BareMetal/contracts/python`, reached through `bus_client.py` | Shared Kernel, by version |
| DISCOVERY.Engine (`apk-plugin-runner`), LIB.BENCH | git deps by tag/rev, `[patch]`ed to the checkout (`SRC/Core/Cargo.toml`) | Customer–Supplier, by version |
| MANAGEMENT.DataMigration (POD.THIN Softapp) | git dep by rev, `[patch]`ed to the checkout; one-way (it depends on nothing here) | Customer–Supplier, by version |
| every DISCOVERY.Engine member (`LIB.*`, `DATA.*`, `PLUGIN.*`) | build-stage `COPY` for the `config.ini` staging only | Baked by design (ARCHITECTURE.md) |
| INSTRUMENTS, AUDIO.komand, DATABUS.agent.MQTT | `COPY`; roster agents / template library of this image | Baked by design |
| WEB.Frontend-Assets | `COPY …/Gui_Frames` seeding the `gui-frames` volume | Shared Kernel via filesystem, retirement planned |
| Bus (Broker-Mosquitto) | `APK.audio/System/Protocols/…`, `APK.audio/Discovery/#`, `APK.audio/System/Agents/baremetal-<node>` (`Documentation/CONTRACTS.md`) | Published Language |
| Web gateway | `/api/frames` on `:8090` (write needs a token), `/plugins*` + IS-04 on `:8100`, via `Node-FramesRelay` sockets | Open Host Service |

## Scorecard
| Category | Score (0–3) | Finding |
|---|---|---|
| Coupling & Cohesion | 2 | Build context is still the monorepo root and the config staging still copies every engine member's source (kept by design, written down); every crate dependency is by repository and version; the cross-pod cycle is gone; default tests read no neighbour. Firmware still shares the repo (needs owner). |
| Boundary Integrity | 2 | Bus leaves owned by the contracts crate; one MQTT client builder per language, every session authenticated; `/api/frames/save` needs a token and is locked by default. The node no longer holds the Docker socket; instrument launches wait on DockTor (finding 14). |
| Duplication Control | 3 | Python topic roots come from `apkaudio_contracts.families` via `bus_client.py`; the dead protocol testers are gone. |
| Testing & Contracts | 3 | ~200 Rust tests, the `check-*.py` probes and the image import gates in one command (`SRC/check.sh`); cross-repo parity tests are opt-in. |
| Change management | 2 | Versioning and deprecation policy in `CONTRACTS.md`, `oaRustCore` bumped to 0.2.0; no tag published yet (needs owner). |
Score key: 3 meets the standard · 2 minor gaps · 1 significant gaps · 0 absent / violated.

## Findings
Delivered findings were removed from this list on 2026-10-30; what changed is in [🌍Publishing/DELIVERY.md](../%F0%9F%8C%8DPublishing/DELIVERY.md#delivered-from-the-2026-10-30-audit).

5. **GOOD: the bus mailbox is a written, enforced contract.** `Documentation/CONTRACTS.md` defines `…/{module}/incoming|outgoing/{leaf}` and the retain class per leaf, owned by `contracts/rust/src/baremetal_io.rs`; the supervisor's heartbeat is a typed `AgentHeartbeat` with a Last Will.
10. **GOOD: roster is data.** `SRC/agents.json` drives the supervisor; per-box overrides via `APK_AGENT_<ID>`; no hard-coded device lists. `requirements.txt` is single-sourced and explains each pin.
11. **GOOD: the image signs itself** (`APK_IMAGE_REV`) and gates itself at build time (`import oaRustCore`, `import bus_client`, the config staging checks); the smoke page (`Documentation/🧩Manual and Artifacts/SMOKE.md`) passes 3/3.
12. **Firmware lives in the node repo.** `FIRMWARE/ESP32_Beskar2d2` is a separate PlatformIO product (own build, `secrets.h.example`) with no build-time link to the node. **Needs owner:** a GitHub repository for it, so it can become a submodule here.
13. **No release tag.** The versioning policy exists (`CONTRACTS.md`), but no tag has been published. **Needs owner:** publish `baremetal-v0.2.0`.
14. **Instrument launches wait on DockTor (BM-11, SDK/contracts audit).** Owner decision 2026-10-30: only DockTor holds `/var/run/docker.sock`. The node's bind and docker `group_add` are gone and `instrument_launcher` asks DockTor on `APK.audio/System/ContainerManager/docker/request` (`docktor_client.py`). **Waiting on MANAGER.Docktor** (admit the instrument list, image inspect and the `POST /apk/instrument/<name>` create) **and DATABUS.Broker.MQTT** (the `apkaudio-baremetal-launcher` identity in the operator ACL); until then launches are refused (403) and no instrument container starts.
