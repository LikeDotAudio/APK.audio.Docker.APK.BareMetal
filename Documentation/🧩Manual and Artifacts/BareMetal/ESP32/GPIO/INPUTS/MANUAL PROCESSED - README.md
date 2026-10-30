# 🎛️ INPUTS

`ESP32 › GPIO › INPUTS`

Human intent, digitised. Debounced, deglitched, and published.

## Contains

- **🔘 Buttons** — Momentary and latching switches with hardware and software debounce, long-press and double-tap gestures.
- **🎠 Rotary Encoders** — Quadrature encoders with detent tracking and acceleration — endless knobs for parameter control.
- **🫳 Capacitive Touch** — The ESP32's native touch pads: no moving parts, no bezels, no failure mode.
- **🎚️ DIP Switches** — Cold-boot configuration you can set with a fingernail — node ID, mode, and address without a serial cable.
- **⌨️ Keypad Matrix** — Scanned row/column matrices for panels with more buttons than the ESP32 has pins.

## Wiring

- **Interface:** Digital in with pull-ups, interrupts
- **MQTT:** `APK.audio/System/BareMetal/ESP32/{node}/gpio/inputs`
- **Status:** 🌱 stub — taxonomy only, no implementation yet

---

*Part of **APK:BareMetal** — © 2026 APK.audio — Written by Anthony P. Kuzub (`i @ Like . audio`). MIT Licence.*
