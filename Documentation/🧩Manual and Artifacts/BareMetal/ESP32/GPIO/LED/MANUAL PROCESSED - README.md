# 💡 LED

`ESP32 › GPIO › LED`

Light as a status protocol — if a human can see it from across the rack, it is a debugging tool.

## Contains

- **🌈 NEOPIXELS** — Addressable WS2812/SK6812 strips driven off the RMT peripheral.
- **🔆 PWM Dimming** — Smooth 8–13 bit dimming curves for indicator and panel lamps, gamma corrected so fades look linear to the eye.
- **🚨 Status Beacon** — The node's own mood ring: boot, wifi-hunting, broker-connected, fault.
- **📡 IR Emitter** — Consumer IR blaster for legacy gear that only speaks remote control.

## Wiring

- **Interface:** LEDC PWM channels / RMT
- **MQTT:** `APK.audio/System/BareMetal/ESP32/{node}/gpio/led`
- **Status:** 🌱 stub — taxonomy only, no implementation yet

---

*Part of **APK:BareMetal** — © 2026 APK.audio — Written by Anthony P. Kuzub (`i @ Like . audio`). MIT Licence.*
