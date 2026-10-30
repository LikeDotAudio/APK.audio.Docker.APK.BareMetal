# ⏰ TIME

`ESP32 › TIME`

Timestamps that survive comparison across nodes. Without shared time, telemetry is anecdote.

## Contains

- **🕰️ SNTP Client** — Wall-clock sync from the PI host, good to tens of milliseconds.
- **🔋 RTC DS3231** — Battery-backed time that survives a power cut, so logs before the network came back are still valid.
- **🎯 PTP Slave** — Sub-microsecond alignment to the plant's PTP domain — the same clock AES67 and ST 2110 ride on.
- **📅 Scheduler** — On-node cron: sample this every 5 s, publish that on the minute, run self-test at 03:00.
- **📏 Uptime** — Boot count, uptime, and last-reset-reason — the cheapest health metric there is.

## Wiring

- **Interface:** SNTP / PTP / RTC
- **MQTT:** `APK.audio/System/BareMetal/ESP32/{node}/time`
- **Status:** 🌱 stub — taxonomy only, no implementation yet

---

*Part of **APK:BareMetal** — © 2026 APK.audio — Written by Anthony P. Kuzub (`i @ Like . audio`). MIT Licence.*
