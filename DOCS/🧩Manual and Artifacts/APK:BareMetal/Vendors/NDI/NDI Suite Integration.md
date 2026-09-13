# 🌊 NDI Suite Integration

`APK:DOCKERS/APK:BareMetal/SRC/Vendors/NDI` — crate `apkaudio-ndi`

Three tools over one library, for finding NDI sources in a routed plant and
saying whether the path between here and one of them can carry it.

| Tool | What it answers |
|---|---|
| `ndi-access` | What is this machine's Access Manager configured to do, and does it match the plant's policy? |
| `ndi-discovery` | What sources exist, which of them can a receiver here actually find, and is the Discovery Server answering? |
| `ndi-validate` | Can this route carry that stream? |

---

## The one thing to read first

**This crate has no NDI SDK and does not decode a frame.** libndi is a
proprietary redistributable, it is not on this bench, and it is not vendored
here. Everything below is reachable with a socket, an mDNS query and a JSON
file.

The things that are *not* reachable that way are enumerated in
`validate::UNDETERMINED_WITHOUT_SDK` and printed at the end of every
`ndi-validate` run, pass or fail:

- embedded audio — channel count, sample rate, format, level
- video — actual resolution, actual frame rate, FourCC, whether alpha is carried
- per-frame timecode and metadata

A validator that quietly omitted the audio channel count would read as one that
checked it and found nothing wrong. It is printed instead.

---

## `ndi-access` — the Access Manager, as a fleet operation

NDI's own Access Manager is a dialog on one box. What it writes is
`ndi-config.v1.json`, and what actually goes wrong in a plant is that thirty
boxes each have a copy and four of them differ.

    ndi-access show   [--config PATH]
    ndi-access diff   --policy PATH [--config PATH]
    ndi-access apply  --policy PATH [--config PATH] [--dry-run]
    ndi-access set    [--config PATH] [--discovery A,B] [--ips A,B]
                      [--send-groups A,B] [--recv-groups A,B] [--dry-run]

`diff` exits **1** when a machine has drifted, so it is usable as a check in a
loop over a fleet. `apply` and `set` write atomically through a temp file in the
same directory — a half-written config is not a wrong setting, it is a runtime
that will not start.

### The config file is round-tripped whole

`AccessConfig` holds the document, not a derived struct. The file belongs to a
vendor runtime that adds keys between releases and to whoever last opened the
dialog; a typed struct round-trips it by **deleting every key it was not
compiled to know about**. So a write from this tool changes exactly the keys it
was asked to change, and a key called `somethingNewInV7` survives it. There is a
test that asserts precisely that.

### Where it looks

In order: `$NDI_CONFIG_FILE`, `$HOME/.ndi/`, `%ProgramData%\NDI\`,
`%ProgramData%\NewTek\NDI\`, `%APPDATA%\NewTek\NDI\`. The file moved when the
product stopped being NewTek's, and a tool that knows only the current location
reports "no config" on every machine that has not been upgraded — after which
the operator edits a file nothing reads.

### A policy is a config with holes in it

    {
      "ndi": {
        "networks": { "discovery": "10.0.0.9,10.0.1.9" },
        "groups":   { "recv": "Public,Cameras" },
        "multicast": { "send": { "enable": false } }
      }
    }

Same shape as `ndi-config.v1.json` on purpose, so the policy an operator writes
can be a copy of a machine that is already right. **An absent key is unmanaged,
not empty** — a policy that had to declare a value for every key would force
whoever writes it to restate the plant's group scheme in order to fix one
discovery server, and a restated value is a value that gets restated wrong.

Lists compare as **sets**: two discovery servers in the other order is the same
configuration, and reporting it as drift would waste the one thing a drift
report has, which is that everything it prints is real.

---

## `ndi-discovery` — the Discovery Server manager

    ndi-discovery [--window S] [--sweep CIDR]... [--force] [--timeout MS]
                  [--workers N] [--server HOST[:PORT]]... [--config PATH]
                  [--publish] [--mqtt-host H] [--mqtt-port N]

With no flags it browses `_ndi._tcp` for three seconds and probes every
discovery server **this machine's own config names** — reading the config is the
point, because a manager that only probes what you typed cannot tell you the box
is pointed at a server that has not existed since the last rack move.

Exits **1** when a configured discovery server did not answer.

### mDNS is link-local, and that is the whole problem

mDNS does not cross a router and no NDI setting changes that. On a flat bench a
browse is the entire answer; in a routed plant it is the answer for one subnet
and silence for the rest — which reads exactly like a camera being switched off.

`--sweep 10.0.1.0/24` adds a unicast pass over `SWEEP_PORTS` (5960–5970, the
connection port plus one per extra stream on a sender). **Anything it finds that
mDNS did not is a source no receiver on this subnet can currently reach**, and
that is the finding the tool exists to produce. The report says so and names the
two fixes: a discovery server, or an explicit `ndi.networks.ips` entry.

A sweep wider than **/22** is refused rather than run: a /16 is 65,534 hosts by
eleven ports, which is not a discovery tool any more, and on somebody else's
plant network it will be read as a port scan. `--force` is how you say the word.

### What it does not claim

A discovery server that accepts a TCP connection is **listening**. It is not
proven to hold any source: the registration protocol on tcp/5959 is not
published, and reading the registry needs the SDK's finder. The report says this
in its own words on every run rather than letting a green tick imply otherwise.

### On the bus

`--publish` writes a retained tree under `APK.audio/System/Vendors/NDI/`:

    …/_agent/online                       Last Will — false when this dies
    …/Source/<sanitised name>/…           online, full_name, machine, stream,
                                          host, addresses, port, groups,
                                          seen_by, last_seen
    …/DiscoveryServer/<host>_<port>/…     reachable, host, port, rtt_ms, last_seen

Under `System/Vendors/` and deliberately not `System/Protocols/`: this is
research by `Vendors/README.md`'s own rule, and a research agent publishing into
a shipping subtree is a second writer clearing another agent's retained keys.

`seen_by` is **not** kept when a source goes offline. A retained `mDNS` on a
sender that has stopped announcing is the exact claim that sends somebody
looking at the wrong subnet.

---

## `ndi-validate` — can this route carry that stream

    ndi-validate [--window S] [--timeout MS] [--format 1920x1080p60]
                 [--class hb|hx2|hx3] [--budget-mbps N] [--concurrent N]
                 [--target HOST[:PORT]]... [--sweep CIDR] [--force]

`--format` and `--class` are **declared, not measured** — without libndi nothing
here can read a frame. What is measured is the path: reachability, connect time,
and whether the source is on the other side of a router.

Exits **1** when anything came back as a failure.

### The bitrate model, and why it is not linear

One anchor per class, at 1920x1080p60:

| Class | Mbps at the anchor | Scales with pixel rate as |
|---|---|---|
| NDI High Bandwidth | 125 | **square root** |
| NDI HX2 | 12 | linear |
| NDI HX3 | 20 | linear |

The square root is not a fudge. The published pair is 125 Mbps at 1080p60 and
250 Mbps at 2160p60 — four times the pixels for twice the bits, because an
intra-frame compressor gets more out of a bigger frame. Scaling it linearly
predicts 500 Mbps for UHD and **condemns links that work**. There is a test
asserting the model reproduces both published anchors, and a second one
asserting it does not scale linearly.

These are planning figures from NDI's own bandwidth guidance, not measurements
taken here, and a real encoder varies with content.

### `--concurrent` is the number that actually bites

One 1080p60 High Bandwidth camera is a third of a gigabit, one way. Eight of
them is 1000 Mbps of payload on a 1000 Mbps uplink, which does **not** fit —
Ethernet framing, preamble and interframe gap are all on top of it. The
saturation test is `>=`, not `>`, for exactly that case, and the warn threshold
sits at 70% because that is where burstiness starts showing as dropped frames.

`--budget-mbps` is the **narrowest link on the route**, not the port speed. A
10 GbE uplink shared with production traffic is not 10000.

### Every finding carries a fix

Four different failures look identical from a receiver — wrong group, blocked
port, no discovery server, source asleep — and they have four different fixes,
one of which is in a menu on another machine. A `Finding` with no `fix` on it
makes the reader do that triage again, so the field is not optional.

The group case is worth spelling out because it is the one people get wrong: a
receive **group** mismatch hides a source from a source list but does **not**
close its port. A refused connection is the network, not the groups.

---

## Status

Research, by the entry condition in `Vendors/README.md`: no `check.sh` lane, no
workspace membership, no caller. It stays in `Vendors/` until one of those
changes, at which point the same file says to move it.

**Not verified against real NDI hardware.** There were no `_ndi._tcp` sources on
this network when it was written and no libndi on the bench. What is proven is
the 34 unit tests, and end-to-end runs of all three binaries against a fixture
config, a stand-in TCP listener, and the live MQTT broker.

It does not fill in `PI/VIDEO/NDI Stream/NDI Stream.json`, which is a stub for
*sending* video off a Pi. This crate finds and validates; it does not stream.

---

*Part of **APK:BareMetal** — © 2026 APK.audio — Written by Anthony P. Kuzub (`i @ Like . audio`). MIT Licence.*
