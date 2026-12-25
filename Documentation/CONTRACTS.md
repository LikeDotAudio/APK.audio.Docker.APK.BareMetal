# Contract Bindings — `NODE.BareMetal`

The full list of contracts (ports, routes, topics, variables) is in [Standards and Protocols](%F0%9F%A4%9DStandards%20and%20Protocols/CONTRACTS.md).

Every topic, heartbeat and self test this node publishes is shaped by the repository-root `contracts/` (reached from here through the `SRC/contracts` symlink). The leaf rules below are `contracts/rust/src/baremetal_io.rs`; read that file when they disagree with this one.

---

## 1. Mailbox topics

```text
APK.audio/System/Protocols/{module}/incoming/{leaf}            module -> bus
APK.audio/System/Protocols/{module}/outgoing/{leaf}            bus -> module
APK.audio/System/BareMetal/{target}/{path}/incoming/{leaf}
APK.audio/System/BareMetal/{target}/{path}/outgoing/{leaf}
```

`{module}` is a single legal topic segment — the crate's token (`ptp`, `aes70`, `ember`), never a folder name. A module subscribes to its own `outgoing` and publishes to its own `incoming`.

## 2. Retain class is a property of the leaf

| Direction | Class | Retained | Leaves |
|---|---|---|---|
| `incoming` | conclusion | yes | `state`, `detail`, `interface`, `selftest`, `selftest_result`, `selftest_report`, `api` |
| `incoming` | sample | no | `telemetry`, `discovered` |
| `outgoing` | one-shot | no | `command`, `selftest_run`, `api_get` |
| `outgoing` | setpoint | yes | `enable`, `selftest` |

A leaf in the wrong direction is refused by `baremetal_io::retains`.

The node's supervisor publishes outside this mailbox: a retained `AgentHeartbeat` at `APK.audio/System/Agents/baremetal-<node>` (with a Last Will) and a non-retained `AgentCounters` at `APK.audio/System/Counters/baremetal-<node>` (`SRC/Baremetal.Manager/agent_supervision.py`).

---

## Language bindings

- **Rust** — crate `apkaudio-contracts`, `contracts/rust`. Every Core crate names it as `{ git = "https://github.com/LikeDotAudio/APK.plugin.SDK", tag = "sdk-v2.5" }` and `SRC/Core/Cargo.toml`'s `[patch]` points that back at the checkout, as the plugins do
- **TypeScript** — package `@apkaudio/contracts`, `contracts/`
- **Python** — `apkaudio_contracts`, `contracts/python`, staged in the image at `/app/BareMetal/contracts/python`; the node's Python reaches it only through `SRC/Baremetal.Manager/bus_client.py` (topic roots from `families`, credentials from `broker_auth`)

## Versions and deprecations

What this node publishes and what it depends on change by version, written here, never by a sibling's HEAD (2026-10-30 audit).

- **Dependencies.** Every crate from another repository is named in `SRC/Core/**/Cargo.toml` by repository and tag or rev (SDK `sdk-v2.5`, LIB.BENCH `bench-v2.0.0`, LIB.MQTT `mqtt-v2.5.0`, MANAGEMENT.DataMigration `a8eb7c2`). Moving to a new release is editing that tag in one commit; the `[patch]` tables keep the monorepo build local.
- **`oaRustCore`.** Its version (`SRC/Core/Cargo.toml` and `pyproject.toml`, kept equal) is bumped whenever its Python surface changes — a minor bump for a submodule added or removed while it is 0.x. **0.2.0** (2026-10-30): `aes70_ocp1`, `midi_engine`, `midi_mapper`, `osc_socket`, `ptp_clock`, `ptp_parser` removed (the protocol plugins are containers; no Python in this image imported them).
- **Topics.** A topic this node stops publishing or starts publishing elsewhere is listed below with its date and its replacement, and the old one is kept for at least one release where a reader still exists.
- **Tags.** The repository is tagged `baremetal-v<oaRustCore version>` at each bump. *Needs owner:* no tag has been published yet.

| Date | Topic / surface | Status | Replacement |
|---|---|---|---|
| 2026-10-30 | `oaRustCore.{aes70_ocp1, midi_engine, midi_mapper, osc_socket, ptp_clock, ptp_parser}` | removed | the plugin's own container on the bus (`APK.audio/System/Protocols/<token>/…`) |
| 2026-10-30 | `POST /api/frames/save` without a credential | refused (401) | `Authorization: Bearer $APK_FRAMES_WRITE_TOKEN`; panels on the bus at `Gui/Panels/<device>` |
| 2026-10-31 | `POST /api/frames/save`, `APK_FRAMES_WRITE_TOKEN`, the `apkaudio-baremetal_gui-frames` volume | removed (PLAN-3427.01) | every generated panel retained at `APK.audio/System/Gui/Panels/<key>` — device consoles by slug, Discovered tabs as `Discovered-<tab>` |

## Verification

```bash
cd contracts && npm install && npm run validate     # cli/validate.ts against vectors/
cd contracts && npm test                            # vitest
PODS/POD.THICK/NODE.BareMetal/SRC/check.sh          # this node's side
```
