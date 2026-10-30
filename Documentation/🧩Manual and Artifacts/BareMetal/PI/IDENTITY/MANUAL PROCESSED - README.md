# 🪪 IDENTITY

`PI › IDENTITY`

Which Pi this is, and what it is responsible for.

## Contains

- **📋 Device Manifest** — Model, serial, OS, service versions, and capability list — published at boot and retained.
- **📍 Room and Rack Tag** — Site, room, rack, and RU, inherited by every node this host parents.
- **🎭 Role Profile** — Broker host, probe host, gateway, or all three — role decides which services start.
- **🗺️ Site Map** — The topology this host knows: its nodes, its neighbours, its upstream.

## Hosting

- **Stack:** Retained MQTT
- **MQTT:** `APK.audio/System/BareMetal/PI/{host}/identity`
- **Status:** 🌱 stub — taxonomy only, no implementation yet

---

*Part of **APK:BareMetal** — © 2026 APK.audio — Written by Anthony P. Kuzub (`i @ Like . audio`). MIT Licence.*
