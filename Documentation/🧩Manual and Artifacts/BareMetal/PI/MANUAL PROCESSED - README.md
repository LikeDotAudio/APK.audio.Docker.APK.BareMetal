# 🧠 APK:BareMetal — PI

**The host.** A Raspberry Pi has what an ESP32 never will: a filesystem, a scheduler, a network stack with
opinions, containers, a database, and enough CPU to run a broker and still measure audio. So it does not
compete with the nodes — it *parents* them.

The Pi is the **broker**, the **registry**, the **provisioner**, the **update server**, the **gateway**, and
the **coroner** for every ESP32 in the room. It is also the seam to the
APK.audio kernel upstream: the Pi speaks Linux downward and orchestrator upward.

## 🧭 The host contract

| The Pi provides | The ESP32 consumes |
|---|---|
| Mosquitto broker with ACLs and retained state | its only reachable bus |
| DHCP, DNS, and a stable broker name | never hardcodes an IP |
| NTP and PTP | comparable timestamps across the fleet |
| Provisioning server | identity, credentials, and role at first boot |
| OTA firmware server | signed images, no internet required |
| Node registry and health roll-up | its own death, noticed |
| Protocol gateways (OSC, MIDI, AES70, Art-Net, Modbus, SNMP, VISA) | one protocol instead of nine |
| MariaDB and rollups | history it has no room to keep |

**Rule of thumb:** if it needs a filesystem, a clock it can serve to others, more than 512 KB of RAM, or a
protocol library nobody has ported to Arduino — it belongs on the Pi. Everything that is a wire, a pin, or a
volt belongs on the node.

## 📡 Topic namespace

```
APK.audio/System/BareMetal/PI/<host>/status        retained — host state
APK.audio/System/BareMetal/PI/<host>/<subtree>/... host telemetry, mirroring the folders below
APK.audio/System/Heartbeat                         host liveness
APK.audio/System/BareMetal/ESP32/#                 the fleet this host parents
APK.audio/System/Protocols/#                       gateway output (aes70, osc, midi, ptp, nmos, sap, dante, avb, visa)
```

## 🌲 Capability tree

```
PI/
├── API/
│   ├── Auth Tokens/
│   ├── OpenAPI Contract/
│   ├── REST Endpoints/
│   ├── Rate Limits/
│   └── WebSocket Feed/
├── AUDIO/
│   ├── AES67 Receiver/
│   ├── AES67 Sender/
│   ├── ALSA Capture/
│   ├── Fingerprint and Match/
│   ├── Loudness EBU R128/
│   ├── Phase and Correlation/
│   ├── Recording Archive/
│   ├── Silence Detect/
│   ├── Spectrum and RTA/
│   ├── Tone Generator/
│   └── USB Interface/
├── BROKER/
│   ├── Bridge to Cloud/
│   ├── Last Will Registry/
│   ├── Mosquitto/
│   ├── Retained State Store/
│   ├── Topic ACL/
│   └── WebSocket Listener/
├── DATABASE/
│   ├── Backup and Restore/
│   ├── MariaDB/
│   ├── Retention Policy/
│   ├── SQLite Edge Cache/
│   ├── Schema Migrations/
│   └── Time Series Rollup/
├── DIAGNOSTICS/
│   ├── Alarm Rules/
│   ├── Heartbeat/
│   ├── Log Shipping/
│   ├── Remote Support Tunnel/
│   ├── Resource Monitor/
│   ├── Self Test/
│   └── Temperature and Throttle/
├── DISCOVERY/
│   ├── ARP and Ping Sweep/
│   ├── Dante/
│   ├── NMOS IS-04/
│   ├── PTP Domain/
│   ├── Port Scan/
│   ├── Ravenna and AES67/
│   ├── SAP SDP/
│   ├── SSDP UPnP/
│   ├── Snapshot Diff/
│   └── mDNS Bonjour/
├── FLEET/
│   ├── Config Push/
│   ├── Firmware Build Farm/
│   ├── Health Roll Up/
│   ├── Node Naming/
│   ├── Node Registry/
│   ├── OTA Firmware Server/
│   ├── Provisioning Server/
│   └── Serial Flashing/
├── GATEWAY/
│   ├── Art-Net and sACN/
│   ├── ESP-NOW Bridge/
│   ├── MQTT to AES70/
│   ├── MQTT to MIDI/
│   ├── MQTT to OSC/
│   ├── Modbus/
│   ├── SNMP/
│   ├── Serial and USB/
│   ├── VISA Instruments/
│   └── Webhook Out/
├── GPIO/
│   ├── Buttons and Encoders/
│   ├── Fan and Thermal Control/
│   ├── Header Pinout/
│   ├── I2C HATs/
│   ├── NeoPixels/
│   ├── One Wire Sensors/
│   └── Relays and Contact Closure/
├── HOST/
│   ├── Boot and Provisioning/
│   ├── Docker Compose Stack/
│   ├── Filesystem Layout/
│   ├── Headless Access/
│   ├── Systemd Services/
│   ├── Users and Permissions/
│   └── Watchdog and Auto Restart/
├── IDENTITY/
│   ├── Device Manifest/
│   ├── Role Profile/
│   ├── Room and Rack Tag/
│   └── Site Map/
├── NETWORK/
│   ├── Bandwidth Monitor/
│   ├── DHCP Server/
│   ├── DNS Resolver/
│   ├── Firewall/
│   ├── Interfaces and VLANs/
│   ├── Link Redundancy/
│   ├── Multicast IGMP/
│   ├── Packet Capture/
│   └── VPN Tunnel/
├── ORCHESTRATOR LINK/
│   ├── Command Queue/
│   ├── Gui Frame Feed/
│   ├── APK.audio Bridge/
│   └── Rust Core Socket/
├── SECURITY/
│   ├── Audit Log/
│   ├── Fail2ban/
│   ├── Firewall Rules/
│   ├── SSH Keys/
│   ├── Secrets Vault/
│   └── TLS Certificates/
├── STORAGE/
│   ├── Log Rotation/
│   ├── NAS Mounts/
│   ├── Ring Recorder/
│   ├── Snapshot Images/
│   └── USB and SSD/
├── TIME/
│   ├── Chrony NTP Server/
│   ├── GPS and PPS/
│   ├── PTP ptp4l/
│   ├── RTC HAT/
│   └── Scheduler and Cron/
├── VIDEO/
│   ├── CSI Camera/
│   ├── Frame Grab/
│   ├── HDMI Output/
│   ├── NDI Stream/
│   └── Signage Player/
└── WEB/
    ├── Config Portal/
    ├── Dashboard/
    ├── Kiosk Display/
    ├── Reverse Proxy/
    └── Static Asset Server/
```

## 🚦 Status

Every leaf carries `🌱 stub`. The nearest real code today is
`../MQTT Data base/` (broker + SQLite exchange) and
`../Monitor Probes/Linux Desktop Monitor/` — both are the `DIAGNOSTICS` and `BROKER`
subtrees in embryo.

---

*Part of **APK:BareMetal** — © 2026 APK.audio — Written by Anthony P. Kuzub (`i @ Like . audio`). MIT Licence.*
