# 🗺️ TRENDnet Web Smart — Management Surface, As A Derived REST Map

**Filed by Anthony P. Kuzub** (`i @ Like . audio`)

Forty endpoints across eight groups, describing everything a TRENDnet web-smart switch can be
made to do. Companion to the device fact sheet in
this folder.

---

## ⚠️ What this is, and what it is not — read this before citing it

**This is not a vendor-published API.** It was measured, and the measurement is short:

| Question | Answer |
|---|---|
| Does the 2023 User's Guide say `REST API`, `/api/`, `JSON`, `RESTCONF` or `NETCONF`? | **Zero occurrences in 140 pages** |
| Does every feature below appear in that guide? | **Yes** — Trunk p51, Mirroring p53, DoS p91, Cable Diagnostics p107, Ping p109, and `Save Settings to Flash` on almost every page |

So this map is a **one-to-one re-expression of that guide's web-UI menu tree in REST verbs**. It
is an accurate inventory of *what the switch does* and a **design proposal** for *how something
might ask it*. It is not evidence that any endpoint here answers, and no document, plan or crate
in this repository may cite it as a device fact.

**And it describes the wrong generation for the switch in the rack.** Those menus belong to the
TEG-082WS / 204WS / 284WS / 524WS. The TEG-240WS is the 2006 model; the 2023 guide does not
mention it once. The fact sheet beside this file carries that split in full.

**Most of it writes.** Of the endpoints below, the majority are `PUT`, `POST` or `DELETE` that
reconfigure or reboot live hardware — VLAN membership, trunk groups, DoS rules, firmware images,
factory reset. `apkaudio-trendnet`
holds no write path and must not grow one from this document: an outward-facing change to real
hardware goes through a path where a human confirmed it.

---

## 📖 The surface

`R` reads, `W` writes. **MIB-II?** says whether the READ half is already reachable over the SNMP
the crate speaks today — which is the column that decides what is worth building next.

### System management

| | Endpoint | What it holds | MIB-II? |
|---|---|---|---|
| R | `GET /api/system/info` | Firmware version, boot loader, uptime, RAM/flash size, serial number, MAC | **Partly** — `sysDescr`, `sysName`, `sysUpTime` are on the `device` leaf now. Serial, flash and RAM are not in MIB-II |
| W | `PUT /api/system/info` | System name, location, contact | `sysName` / `sysLocation` / `sysContact` are writable objects in MIB-II, and this crate still will not write them |
| R | `GET /api/system/time` | Clock mode, date, time, zone | No |
| W | `PUT /api/system/time` | Manual clock or SNTP servers, DST | No |
| R | `GET /api/system/log` | Event log messages, buffer config | No — RFC 3164 syslog is a push, not a read |
| W | `PUT /api/system/log` | Buffer size, time stamps, Syslog server | No |
| W | `POST /api/system/reboot` | Reboot, or factory reset with or without keeping the IP | **Never from an agent** |
| W | `POST /api/system/save` | Commit running config to NV-RAM | **Never from an agent** |

### Layer 3 — interfaces and routing

| | Endpoint | MIB-II? |
|---|---|---|
| R | `GET /api/l3/ipv4/interfaces` | Partly — `ipAddrTable` (RFC 1213) carries addresses per interface; the VLAN binding is not there |
| W | `POST /api/l3/ipv4/interfaces` · `PUT /api/l3/ipv4/interfaces/{vlanId}` | No |
| R | `GET /api/l3/ipv4/routes` | **Yes** — `ipRouteTable` / IP-FORWARD-MIB |
| W | `POST /api/l3/ipv4/routes` · `DELETE /api/l3/ipv4/routes/{routeId}` | No |
| R | `GET /api/l3/ipv6/interfaces` | No — IPv6 needs IP-MIB's later revision, which a web-smart agent commonly omits |
| W | `PUT /api/l3/ipv6/interfaces/{vlanId}` | No |

### Network and port configuration

| | Endpoint | MIB-II? |
|---|---|---|
| R | `GET /api/network/ports` — link status, speed, duplex, jumbo, flow control | **Yes, and it is already published.** `ifTable` gives status, speed and counters on the `ports` leaf. Duplex is **not** in `ifTable` either, but it IS published: `apkaudio-trendnet` gained a twelfth `ports` column on 2026-09-07 reading `dot3StatsDuplexStatus` (EtherLike-MIB, RFC 3635, `1.3.6.1.2.1.10.7.2.1.19`), optional, folded onto the interface row by `ifIndex`. **No switch has answered that column yet** — the decoder is tested against hand-built bindings only, and whether a TEG-240WS implements EtherLike-MIB at all is unmeasured (PLAN-758.01, blocked on the rig). Jumbo and flow control remain vendor-private and unpublished |
| W | `PUT /api/network/ports/{portId}` | No |
| R | `GET /api/network/trunks` — LACP and static aggregation | Partly — IEEE8023-LAG-MIB, which is not MIB-II and may not be implemented |
| W | `POST /api/network/trunks` | No |
| R | `GET /api/network/mirroring` | No — port mirroring is vendor-private on every switch this size |
| W | `PUT /api/network/mirroring` | No |

### VLAN

| | Endpoint | MIB-II? |
|---|---|---|
| R | `GET /api/vlan/tagged` — 802.1Q VLANs and port membership | **Q-BRIDGE-MIB** (`dot1qVlanStaticTable`), not MIB-II but a standard MIB. This is the single largest thing the crate could gain |
| W | `POST /api/vlan/tagged` · `DELETE /api/vlan/tagged/{vlanId}` · `PUT /api/vlan/ports/{portId}` · `PUT /api/vlan/forwarding` | No |

### Quality of Service

`PUT /api/qos/cos` · `PUT /api/qos/port-priority` · `PUT /api/qos/dscp` · `PUT /api/qos/scheduling`
— **all four write, and none has a read.** Priority-to-queue maps, DSCP maps and the Strict /
WRR scheduler are vendor-private, and there is no standard MIB that reports them back. On a
plant carrying audio this is the group most worth *seeing* and least likely ever to be readable
without the vendor's own MIB.

### Security and access control

`PUT /api/security/access-list` · `PUT /api/security/port-security/{portId}` ·
`GET /api/security/acl/profiles` · `POST /api/security/acl/rules` · `PUT /api/security/dos`
— one read, four writes, none in any standard MIB.

### Diagnostics and maintenance

| | Endpoint | Note |
|---|---|---|
| W | `POST /api/tools/cable-diagnostics` | A TDR test on a copper pair: signal pairs, status, fault distance. **Genuinely valuable** on a broadcast plant — it finds the bad run without walking it — and it is a `POST` because it perturbs the port |
| W | `POST /api/tools/ping` | Reachability from the switch's own vantage point |
| W | `POST /api/tools/firmware/upgrade` | **Never from an agent** |
| W | `POST /api/tools/config/backup` · `POST /api/tools/config/restore` | `config.bin` out and in. A backup is arguably a read; a restore is the most outward-facing act on this page |

---

## 🧭 What follows from this

Three things, and only the first is small.

1. **Two READ endpoints are already answered** by what the crate publishes today —
   `system/info` in part, and `network/ports` in the part that matters. Anything a display wants
   from those is on the bus now.
2. **The largest readable gap is VLAN membership**, and it is reachable over SNMP the crate
   already speaks: `Q-BRIDGE-MIB`'s `dot1qVlanStaticTable`. That is a fourth leaf, not a new
   transport, and it is the one item on this page that could land without a single new
   dependency or a single write.
3. **Everything else here either writes, or has no standard MIB behind it.** Reaching it means
   either the vendor's private MIB — a promise about one firmware — or an HTTP client against an
   API that this document has just measured as not existing. Both are real options and neither
   is free, which is why they are a plan and not a commit.

The plan was `PLAN-455.01` — *forty endpoints of switch surface and the agent reads three leaves
of it* — **closed 2026-09-06** and since swept off disk, so its number is cited here as prose
rather than as a link: point 2 above became the `vlans` leaf, and points 1 and 3 were declined in
writing rather than left open. What this document still owes is a datagram — every endpoint below
is read off the 2023 User's Guide's menu tree and none of it has been checked against a switch
that answered. That is
`PLAN-644.01`,
and it is what turns this map from a design into a record.

---

## 📡 What has been asked on the wire, and on what day

**Still a design. Two sweeps have now looked for the switch and neither found it**, so this
section is the dated record of the looking rather than of an answer. It is here so that the
next reader spends their time on hardware access instead of re-running a sweep that has been
run twice.

| Day | What was run | What came back |
|---|---|---|
| 2026-09-06 | Ping sweep of all 254 addresses on `44.44.44.0/24` from `44.44.44.156`; every MAC resolved against the IEEE MA-L registry | 20 neighbours, **zero TRENDnet OUIs** (`782D7E`, `0014D1`, `D8EB97`, `3C8CF8`) and zero Cameo ones (`181725`, `0018E7`, `0040F4`), Cameo being who builds this line |
| 2026-09-07 | The same sweep re-run, then `trendnet-cli --host <each> -c public\|private get 1.3.6.1.2.1.1.1.0` against all 19 responders plus `192.168.0.1` and the three inventoried M4350 addresses | 19 neighbours, still **zero TRENDnet OUIs**. Exactly **two** SNMPv2c agents answered `sysDescr` at all: `Brother NC-9300w, Firmware Ver.1.15` and `Linux PROXY-POD10A … armv6l`. Neither is a switch |
| 2026-09-07 | `trendnet-cli … vlans` and the three walks — `1.3.6.1.2.1.17.7.1.4.3.1.1`, `1.3.6.1.2.1.17.1.4.1.2`, `1.3.6.1.2.1.10.7.2.1.19` — against both of those agents | `{"count": 0, "notImplemented": "Q-BRIDGE-MIB dot1qVlanStaticTable (1.3.6.1.2.1.17.7.1.4.3)", "vlans": []}` and three empty walks, exit 0 each time |

**What that third row does and does not establish.** It is the first time `mib::vlans` has been
pointed at an SNMP agent somebody else wrote, on real UDP, rather than at a stub built to agree
with the RFC — and the optional-leaf path answered correctly: an agent with no Q-BRIDGE-MIB is
reported as *not implemented*, never as a switch with 802.1Q and nothing in it. That is a
measurement **of the decoder**. It is not a measurement of a TEG-240WS, and no row of the VLAN
table above may be cited as verified until one answers.

**What would settle it:** a TEG-240WS on a segment this host has an interface for, with SNMPv2c
enabled — it ships disabled on every generation of this line — and 802.1Q configured. Nothing in
this repository can supply that.
