# 📮 BROKER

`PI › BROKER`

The Pi is the message bus. Every ESP32 in the room publishes here, and APK.audio reads here.

## Contains

- **🦟 Mosquitto** — The local broker: persistence, QoS, retained state, and a listener the fleet can reach even with no internet.
- **🌉 Bridge to Cloud** — Selective upstream bridging to a remote broker — mirror what matters, keep the firehose local.
- **🚧 Topic ACL** — Per-node credentials and topic permissions, so a compromised sensor cannot command a relay.
- **📌 Retained State Store** — The plant's current state, always available to a client that just connected.
- **🔌 WebSocket Listener** — Browsers subscribe directly — dashboards with no backend in the middle.
- **⚰️ Last Will Registry** — Collect and act on every node's Last Will, turning silent death into an actionable alarm.

## Hosting

- **Stack:** Mosquitto
- **MQTT:** `APK.audio/System/BareMetal/PI/{host}/broker`
- **Status:** 🌱 stub — taxonomy only, no implementation yet

---

*Part of **APK:BareMetal** — © 2026 APK.audio — Written by Anthony P. Kuzub (`i @ Like . audio`). MIT Licence.*
