# 🚀 OTA

`ESP32 › OTA`

Updating a fleet you cannot physically reach.

## Contains

- **📦 HTTP OTA** — Pull a signed image from the PI host's firmware server and swap partitions.
- **📣 MQTT Triggered OTA** — Host publishes a version and URL; the node decides whether it applies to its role.
- **↩️ Rollback Safety** — Boot the new image once, prove health, then mark valid — otherwise fall back automatically.
- **🏷️ Version Manifest** — Firmware version, build hash, and feature flags published at boot so the fleet is auditable.

## Wiring

- **Interface:** HTTPS / MQTT triggered
- **MQTT:** `APK.audio/System/BareMetal/ESP32/{node}/ota`
- **Status:** 🌱 stub — taxonomy only, no implementation yet

---

*Part of **APK:BareMetal** — © 2026 APK.audio — Written by Anthony P. Kuzub (`i @ Like . audio`). MIT Licence.*
