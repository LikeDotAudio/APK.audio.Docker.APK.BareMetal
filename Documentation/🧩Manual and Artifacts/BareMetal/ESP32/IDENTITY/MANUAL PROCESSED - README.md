# 🪪 IDENTITY

`ESP32 › IDENTITY`

Who this node is, in a fleet where every node is the same board.

## Contains

- **📋 Device Manifest** — MAC, chip revision, firmware version, and the full capability list — published once at boot, retained forever.
- **💓 Heartbeat** — Periodic liveness with an MQTT Last Will, so a dead node announces its own death.
- **🛰️ Discovery Beacon** — Announce on mDNS and MQTT together, so both discovery paths in APK.audio find it.
- **🎭 Role Profile** — What this node is FOR — fader bank, rack probe, tally driver.
- **📍 Location Tag** — Site, room, rack, and RU.

## Wiring

- **Interface:** Retained MQTT
- **MQTT:** `APK.audio/System/BareMetal/ESP32/{node}/identity`
- **Status:** 🌱 stub — taxonomy only, no implementation yet

---

*Part of **APK:BareMetal** — © 2026 APK.audio — Written by Anthony P. Kuzub (`i @ Like . audio`). MIT Licence.*
