# 🔀 GATEWAY

`PI › GATEWAY`

The Pi as translator. MQTT in the middle, every broadcast protocol on the edges.

## Contains

- **🎯 MQTT to OSC** — Bidirectional bridge to show-control desks and DAWs.
- **🎹 MQTT to MIDI** — Expose fleet state as MIDI CC and notes, and accept MIDI as control input.
- **🎚️ MQTT to AES70** — OCA/AES70 device control mapped onto topics — matches the aes70_manager already in config.
- **🎭 Art-Net and sACN** — Lighting universes in and out; tally, cue, and colour as first-class plant state.
- **🏭 Modbus** — Talk to building management, UPS, and HVAC gear on their own terms.
- **📇 SNMP** — Poll legacy devices and expose the fleet as a MIB to the facility's existing NMS.
- **🔌 Serial and USB** — RS-232/RS-485 and USB devices bridged onto MQTT — the escape hatch for gear from 1996.
- **🕷️ ESP-NOW Bridge** — A Pi with an ESP32 co-processor relays infrastructure-free mesh traffic onto the broker.
- **📮 Webhook Out** — Push events to Slack, PagerDuty, or any HTTP endpoint when a threshold trips.
- **🔬 VISA Instruments** — Bench instruments over LXI/USBTMC, matching the visa_manager and the Lab_Instruments discovery frames.

## Hosting

- **Stack:** Protocol bridges
- **MQTT:** `APK.audio/System/BareMetal/PI/{host}/gateway`
- **Status:** 🌱 stub — taxonomy only, no implementation yet

---

*Part of **APK:BareMetal** — © 2026 APK.audio — Written by Anthony P. Kuzub (`i @ Like . audio`). MIT Licence.*
