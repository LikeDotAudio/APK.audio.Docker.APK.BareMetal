# 🔌 GPIO

`PI › GPIO`

The Pi still has pins — it just also has a filesystem.

## Contains

- **📌 Header Pinout** — The authoritative per-host pin map, including what the HATs have already claimed.
- **🔀 Relays and Contact Closure** — GPI/GPO for legacy tally, mute, and interlock circuits.
- **🌈 NeoPixels** — Status lighting driven from the Pi where an ESP32 would be overkill.
- **🎠 Buttons and Encoders** — Physical controls on the host itself — a panel-mounted Pi is a control surface.
- **🎩 I2C HATs** — Sensor and expander HATs sharing the header bus, with an address map per host.
- **🧵 One Wire Sensors** — Long-run temperature probe chains through the rack and machine room.
- **🌬️ Fan and Thermal Control** — PWM fan curves driven by SoC and rack temperature.

## Hosting

- **Stack:** 40-pin header, libgpiod
- **MQTT:** `APK.audio/System/BareMetal/PI/{host}/gpio`
- **Status:** 🌱 stub — taxonomy only, no implementation yet

---

*Part of **APK:BareMetal** — © 2026 APK.audio — Written by Anthony P. Kuzub (`i @ Like . audio`). MIT Licence.*
