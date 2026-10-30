# 🔌 POWER

`ESP32 › POWER`

Energy budget and graceful behaviour when it runs out.

## Contains

- **🪫 Battery Monitor** — State of charge and discharge slope for portable and UPS-backed nodes.
- **😴 Deep Sleep** — Microamp sleep between samples, so a node can live for months on a cell.
- **⏲️ Wake Sources** — Timer, GPIO, touch, and ULP-triggered wake — sleep until something is actually worth reporting.
- **🕸️ PoE Splitter** — One cable for data and power; the sane way to deploy dozens of nodes.
- **🛟 Brownout Guard** — Detect sag, flush state to NVS, and reboot cleanly instead of corrupting flash.

## Wiring

- **Interface:** Rail monitoring
- **MQTT:** `APK.audio/System/BareMetal/ESP32/{node}/power`
- **Status:** 🌱 stub — taxonomy only, no implementation yet

---

*Part of **APK:BareMetal** — © 2026 APK.audio — Written by Anthony P. Kuzub (`i @ Like . audio`). MIT Licence.*
