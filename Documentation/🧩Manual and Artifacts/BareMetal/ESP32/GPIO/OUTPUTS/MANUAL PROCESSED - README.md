# ⚡ OUTPUTS

`ESP32 › GPIO › OUTPUTS`

Switching the world outside 3.3 V logic.

## Contains

- **🔀 Relays** — Mains and line-level contact closure — GPIO for legacy gear that only speaks dry contact.
- **🔨 Solenoids** — Short high-current pulses for latches, plungers, and strikers.
- **🛡️ Opto Isolated** — Galvanic isolation between the node and anything that has its own ground reference and opinions.
- **🔔 Buzzer** — Piezo alerts for the times a blinking LED is not enough.
- **🧩 GPIO Expander** — More pins than the package has: PCF8574/MCP23017 chains off I²C.

## Wiring

- **Interface:** Isolated drivers, external supply
- **MQTT:** `APK.audio/System/BareMetal/ESP32/{node}/gpio/outputs`
- **Status:** 🌱 stub — taxonomy only, no implementation yet

---

*Part of **APK:BareMetal** — © 2026 APK.audio — Written by Anthony P. Kuzub (`i @ Like . audio`). MIT Licence.*
