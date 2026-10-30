# 🎧 AUDIO

`ESP32 › AUDIO`

The node as an actual audio device — capture, generate, measure.

## Contains

- **🎙️ I2S Codec In** — Line and mic capture through an external codec; the entry point for real measurement.
- **🔉 I2S Codec Out** — Playback and test-tone injection into the plant.
- **🎼 Tone Generator** — Sine, sweep, pink and white noise on demand — a signal generator that costs six dollars and lives in the rack.
- **📈 Level Metering** — Peak, RMS, and true-peak over a window, published as numbers rather than pictures.
- **🤫 Silence Detect** — Dead-air alarm with configurable threshold and hold.
- **💿 SPDIF** — Consumer digital I/O for gear that has no analog left.

## Wiring

- **Interface:** I²S
- **MQTT:** `APK.audio/System/BareMetal/ESP32/{node}/audio`
- **Status:** 🌱 stub — taxonomy only, no implementation yet

---

*Part of **APK:BareMetal** — © 2026 APK.audio — Written by Anthony P. Kuzub (`i @ Like . audio`). MIT Licence.*
