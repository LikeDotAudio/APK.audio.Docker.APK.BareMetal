# 🛣 Improvements — NODE.BareMetal (from the 2026-10-30 architecture audit)

What this repo should change to meet the standard, most valuable first. Source: [🔍Audits/ARCHITECTURE-AUDIT.md](../%F0%9F%94%8DAudits/ARCHITECTURE-AUDIT.md).
← [Roadmap](INDEX.md)

Every other item is delivered — see [🌍Publishing/DELIVERY.md](../%F0%9F%8C%8DPublishing/DELIVERY.md#delivered-from-the-2026-10-30-audit). What is left needs the owner.

| # | Improvement | Category | Effort (S/M/L) | Evidence |
|---|---|---|---|---|
| 1 | **Needs owner:** publish the first release tag (`baremetal-v0.2.0`, the `oaRustCore` version the versioning policy in `CONTRACTS.md` names) | Change management | S | no tags; policy in `Documentation/CONTRACTS.md` "Versions and deprecations" |
| 2 | **Needs owner:** create a GitHub repository for `FIRMWARE/ESP32_Beskar2d2`, then move it there and register it as a submodule here | Coupling & Cohesion | S | finding 12; `ARCHITECTURE.md` "The firmware" |
| 3 | **Waiting on MANAGER.Docktor and DATABUS.Broker.MQTT (handoffs filed), BM-11:** the node holds no Docker socket any more and asks DockTor on the bus; DockTor must admit the instrument list, image inspect and `POST /apk/instrument/<name>` create, and the broker must mint `apkaudio-baremetal-launcher` with the `docker/request` ACL. Until both land no instrument container is created (calls answer 403) | Boundary Integrity | M | `SRC/Baremetal:Manager/docktor_client.py`; fix/handoffs.md |
