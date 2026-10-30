# 🔐 SECURITY

`PI › SECURITY`

A Pi in a rack with a relay board is physical access wearing a network stack.

## Contains

- **🗝️ SSH Keys** — Key-only access, per-operator keys, no shared passwords, and a rotation plan.
- **📜 TLS Certificates** — Internal CA and per-host certs for broker, API, and web — real TLS, not self-signed warnings.
- **🔒 Secrets Vault** — Credentials out of config.
- **🧱 Firewall Rules** — The enforced version of the network policy, kept in version control.
- **📔 Audit Log** — Who logged in, what changed, what was commanded — append-only and shipped off-host.
- **🚫 Fail2ban** — Rate-limit and ban brute force against SSH and the API.

## Hosting

- **Stack:** Hardening
- **MQTT:** `APK.audio/System/BareMetal/PI/{host}/security`
- **Status:** 🌱 stub — taxonomy only, no implementation yet

---

*Part of **APK:BareMetal** — © 2026 APK.audio — Written by Anthony P. Kuzub (`i @ Like . audio`). MIT Licence.*
