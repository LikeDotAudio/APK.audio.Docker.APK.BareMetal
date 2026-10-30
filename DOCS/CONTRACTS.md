# Contract Bindings — `NODE.BareMetal`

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

The node's supervisor publishes outside this mailbox: a retained `AgentHeartbeat` at `APK.audio/System/Agents/baremetal-<node>` (with a Last Will) and a non-retained `AgentCounters` at `APK.audio/System/Counters/baremetal-<node>` (`SRC/Baremetal:Manager/agent_supervision.py`).

---

## Language bindings

- **Rust** — crate `apkaudio-contracts`, `contracts/rust` (every crate here and in the plugin workspace path-depends on it)
- **TypeScript** — package `@apkaudio/contracts`, `contracts/`
- **Python** — `apkaudio_contracts`, `contracts/python`

## Verification

```bash
cd contracts && npm install && npm run validate     # cli/validate.ts against vectors/
cd contracts && npm test                            # vitest
```
