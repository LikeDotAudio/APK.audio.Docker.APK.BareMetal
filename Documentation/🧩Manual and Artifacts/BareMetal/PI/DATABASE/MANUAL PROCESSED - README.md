# 🗃️ DATABASE

`PI › DATABASE`

Turning a stream of messages into history you can query.

## Contains

- **🐬 MariaDB** — The durable store for telemetry, events, and device records, shared with the APK.audio stack.
- **📇 SQLite Edge Cache** — Local write-ahead buffer so telemetry survives a MariaDB outage and backfills on reconnect.
- **📉 Time Series Rollup** — Downsample raw samples into minute/hour/day aggregates — keep years of trend without keeping years of rows.
- **🧬 Schema Migrations** — Versioned, forward-only schema changes so a fleet of hosts stays consistent.
- **💾 Backup and Restore** — Nightly dumps, offsite copy, and a restore procedure that has actually been tested.
- **🧹 Retention Policy** — What gets kept and for how long — the config already carries log_retention_days.

## Hosting

- **Stack:** MariaDB / SQLite
- **MQTT:** `APK.audio/System/BareMetal/PI/{host}/database`
- **Status:** 🌱 stub — taxonomy only, no implementation yet

---

*Part of **APK:BareMetal** — © 2026 APK.audio — Written by Anthony P. Kuzub (`i @ Like . audio`). MIT Licence.*
