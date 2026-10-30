# 🩺 DIAGNOSTICS

`PI › DIAGNOSTICS`

The host explaining itself, and the fleet through it.

## Contains

- **🌡️ Temperature and Throttle** — SoC temperature, throttle flags, and undervoltage events — the Pi's three classic lies.
- **📊 Resource Monitor** — CPU, memory, disk, and IO pressure, published like any other telemetry.
- **✅ Self Test** — One command that exercises broker, database, network, audio, and GPIO and prints a verdict.
- **📮 Log Shipping** — Aggregate node syslog and host journals into one searchable place.
- **🛟 Remote Support Tunnel** — On-demand outbound tunnel for support, off by default and logged when used.
- **💓 Heartbeat** — The host's own liveness to APK.audio, with a Last Will if it dies.
- **🚨 Alarm Rules** — Threshold and state-machine rules that turn telemetry into a small number of actionable alarms.

## Hosting

- **Stack:** Metrics + logs
- **MQTT:** `APK.audio/System/BareMetal/PI/{host}/diagnostics`
- **Status:** 🌱 stub — taxonomy only, no implementation yet

---

*Part of **APK:BareMetal** — © 2026 APK.audio — Written by Anthony P. Kuzub (`i @ Like . audio`). MIT Licence.*
