# 🪟 WEB

`PI › WEB`

What a human sees when they point a browser at the rack.

## Contains

- **📊 Dashboard** — Live plant overview — nodes, levels, alarms — served locally with no cloud dependency.
- **📺 Kiosk Display** — Full-screen browser on the HDMI output, for a wall panel that never needs a mouse.
- **🧭 Config Portal** — Web configuration for the host and, through it, for every node it parents.
- **🗄️ Static Asset Server** — Serve the APK.audio frontend, firmware images, and documentation from the rack.
- **🔀 Reverse Proxy** — One TLS front door mapping to every internal service and container.

## Hosting

- **Stack:** nginx / static
- **MQTT:** `APK.audio/System/BareMetal/PI/{host}/web`
- **Status:** 🌱 stub — taxonomy only, no implementation yet

---

*Part of **APK:BareMetal** — © 2026 APK.audio — Written by Anthony P. Kuzub (`i @ Like . audio`). MIT Licence.*
