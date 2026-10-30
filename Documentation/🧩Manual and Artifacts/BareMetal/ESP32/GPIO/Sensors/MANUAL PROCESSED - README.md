# 🌡️ Sensors

`ESP32 › GPIO › Sensors`

The node's senses. Everything here becomes a timestamped MQTT fact.

## Contains

- **🌦️ Temperature Humidity** — Rack and room climate.
- **📉 Accelerometer** — Vibration, tilt, and impact — catch a fan bearing going bad before it takes the amp with it.
- **🧲 Hall** — Magnetic position and rotation counting; contactless so nothing wears out.
- **👋 Proximity** — Presence and distance — is someone at the rack, is the drawer closed, is the reel still loaded.
- **🔋 Voltage Current** — Per-rail power truth.
- **🔦 Light** — Ambient lux for auto-dimming panels and for proving the studio lights actually came up.
- **🔊 Sound Pressure** — Acoustic SPL in the room, not on the wire — the last mile that audio-over-IP never sees.
- **🫁 Air Quality** — CO2, VOC and particulates in a sealed machine room full of people and heat.
- **💧 Water Leak** — Conductive or float detection under HVAC and battery cabinets.
- **🚪 Door Contact** — Reed switches on racks, cabinets, and booths.

## Wiring

- **Interface:** I²C / ADC / 1-Wire
- **MQTT:** `APK.audio/System/BareMetal/ESP32/{node}/gpio/sensors`
- **Status:** 🌱 stub — taxonomy only, no implementation yet

---

*Part of **APK:BareMetal** — © 2026 APK.audio — Written by Anthony P. Kuzub (`i @ Like . audio`). MIT Licence.*
