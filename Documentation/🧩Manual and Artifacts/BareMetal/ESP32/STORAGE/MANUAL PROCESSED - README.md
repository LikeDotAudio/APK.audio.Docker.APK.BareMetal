# 💾 STORAGE

`ESP32 › STORAGE`

What survives a reboot.

## Contains

- **🗄️ NVS Key Value** — Credentials, calibration constants, and node identity in wear-levelled flash.
- **📁 LittleFS** — A real filesystem for web assets, config files, and captured buffers.
- **🗃️ SD Card** — Bulk local capture when the network is down or the data is too big to publish.
- **🔄 Ring Buffer Log** — A fixed-size flight recorder — the last N events always available after a fault.

## Wiring

- **Interface:** Flash / SD
- **MQTT:** `APK.audio/System/BareMetal/ESP32/{node}/storage`
- **Status:** 🌱 stub — taxonomy only, no implementation yet

---

*Part of **APK:BareMetal** — © 2026 APK.audio — Written by Anthony P. Kuzub (`i @ Like . audio`). MIT Licence.*
