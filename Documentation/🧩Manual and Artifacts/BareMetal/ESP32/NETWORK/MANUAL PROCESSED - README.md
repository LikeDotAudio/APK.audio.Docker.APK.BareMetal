# 📶 NETWORK

`ESP32 › NETWORK`

Getting on the wire and staying there.

## Contains

- **📡 WiFi Station** — Normal client mode with roaming, RSSI reporting, and exponential-backoff reconnect.
- **🏝️ WiFi Access Point** — The node becomes the network when there is no network — for field setup and for recovery.
- **🧭 Provisioning Portal** — First-boot captive portal: pick SSID, enter broker, name the node, reboot.
- **🔌 Ethernet W5500** — Wired transport for anything that must not depend on RF — SPI Ethernet or native EMAC.
- **🗺️ Static and DHCP** — Address policy per node, because half of broadcast still runs on static plans and spreadsheets.
- **🐕 Link Watchdog** — Detects a half-open connection — associated but useless — and forces a clean reconnect.

## Wiring

- **Interface:** WiFi + optional Ethernet
- **MQTT:** `APK.audio/System/BareMetal/ESP32/{node}/network`
- **Status:** 🌱 stub — taxonomy only, no implementation yet

---

*Part of **APK:BareMetal** — © 2026 APK.audio — Written by Anthony P. Kuzub (`i @ Like . audio`). MIT Licence.*
