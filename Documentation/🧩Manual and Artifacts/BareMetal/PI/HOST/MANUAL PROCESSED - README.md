# 🏠 HOST

`PI › HOST`

The Pi's day job: be a small, boring, always-on Linux server that the ESP32 fleet and APK.audio can both lean on. Everything else in this tree assumes this layer is solid.

## Contains

- **🥾 Boot and Provisioning** — First-boot bring-up: hostname, keys, network, role.
- **🎛️ Systemd Services** — Every APK process as a supervised unit with restart policy, dependency ordering, and journald logging.
- **🐳 Docker Compose Stack** — The containerised half of the host — mosquitto, MariaDB, and the APK.audio services — declared in one file that survives a card swap.
- **🐕 Watchdog and Auto Restart** — Hardware watchdog plus per-service health probes, so an unattended host in a locked rack heals itself.
- **🗂️ Filesystem Layout** — Where config, state, logs, and captures live — and which of them survive a reimage.
- **👥 Users and Permissions** — Service accounts, group membership for gpio/audio/dialout, and no daemon running as root that does not have to.
- **🔭 Headless Access** — Getting in without a monitor: SSH, serial console on the header, and a recovery path when the network is wrong.

## Hosting

- **Stack:** Debian/Raspberry Pi OS Lite, systemd
- **MQTT:** `APK.audio/System/BareMetal/PI/{host}/host`
- **Status:** 🌱 stub — taxonomy only, no implementation yet

---

*Part of **APK:BareMetal** — © 2026 APK.audio — Written by Anthony P. Kuzub (`i @ Like . audio`). MIT Licence.*
