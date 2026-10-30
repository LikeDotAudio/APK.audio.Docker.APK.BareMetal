# 🌐 PROTOCOLS

`ESP32 › PROTOCOLS`

How the node talks to the rest of the plant. Everything below is a dialect of "state, published".

## Contains

- **📥 MQTT SUBSCRIBE** — Inbound commands and config.
- **📤 MQTT TRANSMIT** — Outbound telemetry, status, and heartbeat — retained where it represents current state.
- **🕸️ Web publish** — The node's own embedded HTTP page: live values, config form, and a reboot button.
- **🧾 HTTP REST** — A small JSON API for scripted control and for the PI host to poll when MQTT is down.
- **⚡ WebSocket** — Push telemetry to a browser at frame rate without polling — meters and faders need this.
- **🔍 mDNS Discovery** — Advertises `_apkaudio.
- **🕷️ ESP-NOW Mesh** — Broker-free peer-to-peer between nodes — works with no AP, no DHCP, no infrastructure.
- **🎯 OSC** — Open Sound Control for show control desks and DAWs that already speak it.
- **🎹 MIDI over IP** — RTP-MIDI and USB-MIDI so the node appears as an instrument or controller.
- **🎭 Art-Net and sACN** — Lighting-world control — take DMX universes in, drive NeoPixels out, or emit fixtures.
- **🏭 Modbus TCP** — Building management and industrial gear integration; registers mapped to node state.
- **📇 SNMP Agent** — Answer the broadcast facility's existing NMS instead of asking it to learn a new one.
- **📝 Syslog** — Ship logs off-node to the PI host so a crash leaves evidence behind.
- **🪶 CoAP** — Constrained REST over UDP for battery nodes that cannot afford a TCP handshake.
- **🎬 NMOS Node Lite** — A minimal IS-04 node registration so broadcast controllers see this thing as a first-class device.

## Wiring

- **Interface:** WiFi / Ethernet
- **MQTT:** `APK.audio/System/BareMetal/ESP32/{node}/protocols`
- **Status:** 🌱 stub — taxonomy only, no implementation yet

---

*Part of **APK:BareMetal** — © 2026 APK.audio — Written by Anthony P. Kuzub (`i @ Like . audio`). MIT Licence.*
