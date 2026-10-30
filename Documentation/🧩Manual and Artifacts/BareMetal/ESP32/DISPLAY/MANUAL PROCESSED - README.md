# 🖥️ DISPLAY

`ESP32 › DISPLAY`

Local truth at the rack, for the times nobody has a browser open.

## Contains

- **📟 OLED SSD1306** — The 128×64 workhorse already driven by U8glib in the Beskar2d2 firmware.
- **🎨 TFT Colour** — Colour panels for meters, spectra, and anything that needs more than two shades.
- **🏷️ E-Ink** — Zero-power labels — rack tags that stay readable with the node unplugged.
- **🔢 Seven Segment** — Big numbers visible across the room; channel, level, or countdown.
- **🪟 Web UI** — The browser as the node's screen — the same data, without the hardware.

## Wiring

- **Interface:** I²C / SPI
- **MQTT:** `APK.audio/System/BareMetal/ESP32/{node}/display`
- **Status:** 🌱 stub — taxonomy only, no implementation yet

---

*Part of **APK:BareMetal** — © 2026 APK.audio — Written by Anthony P. Kuzub (`i @ Like . audio`). MIT Licence.*
