# 🩺 DIAGNOSTICS

`ESP32 › DIAGNOSTICS`

Making the node explain itself.

## Contains

- **🧠 Heap and Task Monitor** — Free heap, largest block, and stack high-water per task — leaks show up here first.
- **⌨️ Serial Console** — An interactive shell over UART for the moments the network is the problem.
- **🐶 Watchdog** — Task and interrupt watchdogs that reboot a wedged node instead of leaving it silently dead.
- **💥 Crash Dump** — Panic handler that stores the backtrace to flash and publishes it after the next boot.
- **✅ Power On Self Test** — Probe every bus and peripheral at boot and publish a pass/fail map.
- **👁️ Blink To Identify** — "Which one of these forty is it?" — a topic that makes exactly one node flash.

## Wiring

- **Interface:** Serial / MQTT
- **MQTT:** `APK.audio/System/BareMetal/ESP32/{node}/diagnostics`
- **Status:** 🌱 stub — taxonomy only, no implementation yet

---

*Part of **APK:BareMetal** — © 2026 APK.audio — Written by Anthony P. Kuzub (`i @ Like . audio`). MIT Licence.*
