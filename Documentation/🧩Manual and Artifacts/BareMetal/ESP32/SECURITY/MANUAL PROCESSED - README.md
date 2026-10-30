# 🔐 SECURITY

`ESP32 › SECURITY`

Because a node with a relay on it is a physical actuator on your network.

## Contains

- **📜 TLS Certificates** — CA-pinned TLS to the broker; no plaintext credentials on the wire.
- **🛡️ Secure Boot** — Only signed firmware runs, so a flashed image cannot be swapped in the field.
- **🧊 Flash Encryption** — Credentials and calibration unreadable from a desoldered chip.
- **🗝️ Credential Vault** — Runtime secrets kept out of source and out of git, provisioned at first boot.

## Wiring

- **Interface:** TLS / secure boot
- **MQTT:** `APK.audio/System/BareMetal/ESP32/{node}/security`
- **Status:** 🌱 stub — taxonomy only, no implementation yet

---

*Part of **APK:BareMetal** — © 2026 APK.audio — Written by Anthony P. Kuzub (`i @ Like . audio`). MIT Licence.*
