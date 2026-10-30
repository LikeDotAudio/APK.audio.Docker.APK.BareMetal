# ⏰ TIME

`PI › TIME`

The Pi as the plant's timekeeper — for its own logs and for every node below it.

## Contains

- **🎯 PTP ptp4l** — Participate in or serve the PTP domain; discipline the system clock from it.
- **🕰️ Chrony NTP Server** — Serve NTP to the ESP32 fleet so every timestamp in the building agrees.
- **🛰️ GPS and PPS** — A disciplined reference from a GNSS head with pulse-per-second on a GPIO pin.
- **🔋 RTC HAT** — Battery-backed clock so a host that boots without a network still logs real timestamps.
- **📅 Scheduler and Cron** — Rollups, backups, self-tests, and reports on a schedule the host owns.

## Hosting

- **Stack:** PTP / NTP / GNSS
- **MQTT:** `APK.audio/System/BareMetal/PI/{host}/time`
- **Status:** 🌱 stub — taxonomy only, no implementation yet

---

*Part of **APK:BareMetal** — © 2026 APK.audio — Written by Anthony P. Kuzub (`i @ Like . audio`). MIT Licence.*
