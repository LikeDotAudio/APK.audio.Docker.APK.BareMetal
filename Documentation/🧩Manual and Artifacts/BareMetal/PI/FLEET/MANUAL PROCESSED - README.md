# 🐝 FLEET

`PI › FLEET`

The host's most important role: parent to every ESP32 in the building. Registry, provisioner, updater, and coroner.

## Contains

- **📚 Node Registry** — Every node's identity, role, location, firmware, and last-seen — the single answer to "what is out there".
- **🎁 Provisioning Server** — Hands a freshly flashed node its name, credentials, broker address, and role on first contact.
- **🚚 OTA Firmware Server** — Hosts signed images and version manifests; nodes pull from here, not from the internet.
- **📤 Config Push** — Change a threshold on forty nodes at once, with acknowledgement and drift detection.
- **❤️‍🩹 Health Roll Up** — Aggregate every heartbeat into one rack-level and site-level health verdict.
- **🏷️ Node Naming** — Deterministic names from MAC and location, so nodes are never "esp32-a4c1" in an alarm at 3am.
- **🏗️ Firmware Build Farm** — PlatformIO builds on the host, so a Pi in the rack can rebuild and reflash a node with no laptop present.
- **🔥 Serial Flashing** — USB-attached recovery flashing for nodes that have bricked their OTA partition.

## Hosting

- **Stack:** MQTT + HTTP
- **MQTT:** `APK.audio/System/BareMetal/PI/{host}/fleet`
- **Status:** 🌱 stub — taxonomy only, no implementation yet

---

*Part of **APK:BareMetal** — © 2026 APK.audio — Written by Anthony P. Kuzub (`i @ Like . audio`). MIT Licence.*
