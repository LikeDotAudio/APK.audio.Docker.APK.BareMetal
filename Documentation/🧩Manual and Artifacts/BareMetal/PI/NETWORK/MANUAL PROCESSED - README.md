# 🌐 NETWORK

`PI › NETWORK`

The Pi as a network citizen and, when needed, a network provider.

## Contains

- **🧵 Interfaces and VLANs** — Multiple NICs, tagged VLANs, and separation of control from media traffic.
- **📋 DHCP Server** — Address service for an isolated node network the Pi owns outright.
- **📖 DNS Resolver** — Local names for local things, including the broker, so nodes never hardcode an IP.
- **🔬 Packet Capture** — Targeted, ring-buffered capture for when the audio problem is actually a network problem.
- **📶 Bandwidth Monitor** — Per-interface and per-stream throughput, so a multicast flood is visible before it is audible.
- **🌿 Multicast IGMP** — Group membership, querier status, and snooping behaviour — the thing that breaks AES67 first.
- **🧱 Firewall** — Default-deny with explicit service allowances; a rack Pi is an attack surface.
- **🔐 VPN Tunnel** — Encrypted remote access for support without exposing anything to the internet.
- **🔗 Link Redundancy** — Bonded or failover interfaces for hosts that must not drop off the bus.

## Hosting

- **Stack:** Linux netstack
- **MQTT:** `APK.audio/System/BareMetal/PI/{host}/network`
- **Status:** 🌱 stub — taxonomy only, no implementation yet

---

*Part of **APK:BareMetal** — © 2026 APK.audio — Written by Anthony P. Kuzub (`i @ Like . audio`). MIT Licence.*
