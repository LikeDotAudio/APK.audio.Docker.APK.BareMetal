# NODE.BareMetal development ideas

Directions that the code, comments and history show. Work items are only in the monorepo `roadmap.htm`; the code cites ids such as `ROAD-3472`, `ROAD-3478`, `ROAD-3722` and `ROAD-3756`.

- **One image, one variable.** A node is told only where the broker is.
- **Split by concern.** In November 2026 large files were split into one module for each job (`ROAD-3756`), and the old names still import.
- **Serving, not running.** Telemetry from each agent decides the status (`ROAD-3472`).
- **Plugins leave the node.** Protocol agents moved to their own containers; the node talks to them on the bus.
- **A shadow engine.** `SRC/Core/SHADOW.instrument.SCPI` aims to follow SCPI traffic without polling. Today the binary makes one simulated `*IDN?` entry and serves telemetry. It does not yet listen on ports 5025 or 4880, and the image does not build it.
- **Nothing system related on disk.** The census ledger is in memory since 2026-11-27.
