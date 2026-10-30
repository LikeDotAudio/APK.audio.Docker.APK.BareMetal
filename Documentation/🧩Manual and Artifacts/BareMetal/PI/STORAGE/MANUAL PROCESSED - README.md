# 💽 STORAGE

`PI › STORAGE`

Bytes that outlive the process.

## Contains

- **💿 USB and SSD** — Move write-heavy workloads off the SD card before it wears out.
- **🗄️ NAS Mounts** — Archive captures and backups to shared storage with credentials kept out of fstab.
- **🧻 Log Rotation** — Bounded logs, compressed and expired, so a chatty service cannot fill the root filesystem.
- **🔄 Ring Recorder** — Fixed-footprint continuous capture of audio, packets, or metrics.
- **📀 Snapshot Images** — Golden images and per-host restore points for a fast rebuild after a card failure.

## Hosting

- **Stack:** SD / SSD / NAS
- **MQTT:** `APK.audio/System/BareMetal/PI/{host}/storage`
- **Status:** 🌱 stub — taxonomy only, no implementation yet

---

*Part of **APK:BareMetal** — © 2026 APK.audio — Written by Anthony P. Kuzub (`i @ Like . audio`). MIT Licence.*
