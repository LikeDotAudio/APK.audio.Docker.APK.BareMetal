# 🧠 ORCHESTRATOR LINK

`PI › ORCHESTRATOR LINK`

The seam between this host and the APK.audio kernel upstream.

## Contains

- **🌉 APK.audio Bridge** — Publish host and fleet state into the shapes APK.audio already expects.
- **🦀 Rust Core Socket** — Direct channel to the Rust orchestrator for latency-sensitive control that should not wait on a broker round trip.
- **🖼️ Gui Frame Feed** — Emit the discovery JSON the Gui_Frames under 0_discovered render from.
- **📥 Command Queue** — Durable, acknowledged commands downward to nodes, with retry and result reporting.

## Hosting

- **Stack:** IPC + MQTT
- **MQTT:** `APK.audio/System/BareMetal/PI/{host}/orchestrator_link`
- **Status:** 🌱 stub — taxonomy only, no implementation yet

---

*Part of **APK:BareMetal** — © 2026 APK.audio — Written by Anthony P. Kuzub (`i @ Like . audio`). MIT Licence.*
