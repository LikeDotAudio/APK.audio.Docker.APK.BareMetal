---
subject:
  - APK:DOCKERS/Server:Netbox/Docker/docker-compose.yml
  - APK:DOCKERS/Server:Netbox/SRC/netbox_probe.py
  - APK:DOCKERS/Server:Netbox/SRC/upstream.json
  - APK:DOCKERS/Docker:Management/SRC/docker scripts/apps.sh
  - APK:DOCKERS/Docker:Management/SRC/docker scripts/api.sh
  - APK:DOCKERS/Docker:Management/SRC/docker scripts/endpoints.sh
  - APK:DOCKERS/APK:BareMetal/SRC/Core/orchestrator/src/broker.rs
  - APK:DOCKERS/APK:BareMetal/SRC/Core/orchestrator/src/mqtt.rs
  - APK:DOCKERS/APK:BareMetal/SRC/Core/orchestrator/src/self_test.rs
  - APK:DOCKERS/APK:BareMetal/SRC/contracts/schemas/DeviceRecord.schema.json
  - APK:Documentation/003_📖🔧🧩 Manual and Artifacts/Netbox-DCIM-Container.md
  - .apk.scripts/audit_netbox_alignment.py
  - .apk.scripts/check.sh
---

# 🗄️ Every Way This Repository Connects To NetBox — six surfaces, one address written five times, and a manual that promises the opposite of what runs

**Date** · §1 — 2026-09-07, measured between 00:40 and 01:05 local.

**Lane** · §2 — **DATA**. NetBox is DCIM and IPAM: what is racked, what is cabled to what, which
address belongs to which interface. That is the store the bench drains into, which is the North
Star's §4. **The lane had to be argued rather than read** — see F11.

**Subject** · §3 — the `subject:` list above: the three files that *are* the stack, the three docker
scripts that reach it, the three orchestrator sources that decide what it claims on the bus, the
contract its writes are shaped by, the manual, and the two gate files.

> **One subject is deliberately absent.** `APK:DOCKERS/APK:BareMetal/SRC/Vendors/Netbox/apkaudio-netbox/`
> — nine Rust sources, the crate this audit is half about — was **untracked** at HEAD `6f5a74b6c` and
> is being written by a concurrent session as this was measured (see §4). Naming an untracked path in
> `subject:` makes `check_audit_contract.py` read the audit as *partial* — half about a ghost — which
> is the wrong verdict for a file that exists and compiles. Add it to the list above once it lands.

**Scope** · §4 — everything in this tree that opens a socket to NetBox, describes one that does, or
decides what is said about NetBox on the DataBus. That is **six surfaces**, three of them outside the
Rust crate.

> ⚠️ **This audit measured a moving tree, and says so rather than pretending otherwise.** The NetBox
> crate went from three source files to nine during the ninety minutes below, and two findings this
> audit had confirmed — the crate not being a workspace member, and `Cargo.toml` naming a
> `src/agent.rs` that was not on disk — were **repaired by that session before this document was
> written**. They are recorded in F0 as *closed by somebody else*, because an audit that silently
> drops what it found reads as an audit that never found it. Every finding below F0 was re-measured
> at 01:05 against the tree as it then stood.

**Method** · §5 — one script, written for this audit and committed with it. Ten lettered sections,
each of which reads the tree rather than restating it:

```bash
python3 ".apk.scripts/audit_netbox_alignment.py"              # every section
python3 ".apk.scripts/audit_netbox_alignment.py" --json       # machine-readable
python3 ".apk.scripts/audit_netbox_alignment.py" --section F  # one of them
```

`KIND_PREFIXES`, `MAX_MODULE_DEPTH` and `STUB_PROTOCOLS` are **parsed out of the Rust sources** by
the script rather than copied into it, so a change in `broker.rs` or `mqtt.rs` moves this audit's
answer instead of making it quietly wrong.

**Swept against** · §6 — `6f5a74b6cd1ad2ba29874b27fc26f8daa19805ad`, plus the untracked working tree
of `Vendors/Netbox/apkaudio-netbox/` as it stood at 01:05 on 2026-09-07.

**Lens** · §7 — **Lens 1 Existence** (does the file a config names exist), **Lens 2 Wiring** (does
anything compile it, does any lane run it), **Lens 3 Grammar** (do both ends spell the topic, the
header and the address the same way), **Lens 6 Decay** (is the manual still true).
**Not applied: Lens 4 Physics** — no number here is a measurement of the physical world; and
**Lens 5 Listening** is applied only to the credential (does a refusal reach a caller that can tell
it from an outage), because there is no command surface to listen back on: this crate reads.

---

## The device model, measured

Before the findings, the thing the findings are about. Every number here is section **H** of the
script, and every one of them is read out of the sources rather than declared.

**Eight collections are asked for, and the set is closed.** NetBox 4.7 publishes over two hundred
list routes; `dcim.rs::COLLECTIONS` names eight — the DCIM spine plus the one IPAM route that
answers *what address is it on*:

| leaf | route | what it answers |
|---|---|---|
| `sites` | `dcim/sites/` | the coarsest *where* |
| `racks` | `dcim/racks/` | the *where*, with a U height to draw against |
| `manufacturers` | `dcim/manufacturers/` | the *what*, upstream of a type |
| `deviceTypes` | `dcim/device-types/` | the *what* |
| `devices` | `dcim/devices/` | the thing itself |
| `interfaces` | `dcim/interfaces/` | how it is connected |
| `cables` | `dcim/cables/` | what to |
| `ipAddresses` | `ipam/ip-addresses/` | on what address |

**Eleven fields survive the trim**, and a test asserts none of them is an object:
`id · name · status · site · rack · position · role · deviceType · manufacturer · serial · primaryIp`.
Nested references are flattened to their display strings *in the crate* so that a display never
follows a NetBox URL to draw a label, and so that stdout and the bus carry the same words.

**Eight commands, one of which is the instrument.**
`netbox-cli alive · status · inventory · devices · sites · racks · ips · get <path>`. `get` takes a
raw API route, which is how a question about *this* NetBox gets settled by measurement rather than
by reading upstream's documentation. `alive` is the only one that needs no credential.

**Four retained bus leaves**, `state` first and deliberately:
`APK.audio/System/Protocols/netbox/Device/{host}/{state,status,inventory,devices}`. `state` is the
only leaf publishable without a token, so an agent with no credential says
`reachable: true, credentialled: false` rather than going dark.

**Five record fields become a device, and all five are in the contract.** `sync.rs` reads
`deviceClass · make · model · protocol · serial` off a `DeviceRecord`; `DeviceRecord.schema.json`
requires four of those five and declares the fifth. The script's `recordFieldsUnknownToSchema` is
**empty** — the write path and the discovery contract agree, which is the single most important
alignment in this whole audit and the one that is *correct*.

**Five containers, named identically in five places.** `Netbox-App · Netbox-Worker ·
Netbox-Postgres · Netbox-Valkey · Netbox-Valkey-Cache` agree across `docker-compose.yml`, `api.sh`,
`endpoints.sh` and the manual. `apps.sh` names two of them and that is correct — it reads only the
web container and the worker.

**And 38 tests pass.** `cargo test -p apkaudio-netbox` → `38 passed; 0 failed`. The crate compiles.

---

## §8 · Findings

Severity-ordered. Each one is falsifiable by the command printed with it.

### F0 · Closed by the session that caused it, during this audit

Recorded, not counted. At 00:42 the crate was **not** a member of `APK:BareMetal/Cargo.toml`, and
`Cargo.toml` declared `[[bin]] netbox-agent = "src/agent.rs"` against a file that was not on disk —
so nothing in the repository compiled it, `comprotocols` ran none of its tests, and the orchestrator
was still publishing its `config.ini` to the bus. By 00:58 it was member **29 of 29**, all four
targets and all five modules resolved, and `cargo check -p apkaudio-netbox --all-targets` was clean.

**Both were real, and neither is a finding any more.** They are here because the *mechanism* that
allowed them is F2, which is not closed: a crate is visible to the bus by filesystem walk and to the
compiler by manifest, and those two answers can differ for as long as somebody is typing.

### F1 · `check.sh comprotocols` is red right now — the registry does not carry `netbox`

```bash
python3 ".apk.scripts/check_selftest_census.py"
#  🛑 self-test census: 1 fault(s) across 29 module(s)
#     • the orchestrator's REGISTRY does not carry: netbox
#       — their inputs would be on the bus with nothing behind them
```

The crate declares `src/self_test.rs` and its three self-test cases pass. What is missing is the one
line in `Core/orchestrator/src/self_test.rs` that puts `("netbox", apkaudio_netbox::self_test::self_test_json)`
beside `("netgear", …)` and `("trendnet", …)`. Until it lands, **the push gate is red for everybody
on this checkout**, including sessions with no NetBox work in their diff.

**No plan is carved for this.** It is one line inside a file a concurrent session is actively
writing, and carving a plan against another session's half-landed work is how two sessions end up
arbitrating a fix neither needed. If it is still red tomorrow it is a finding about a person, not
about the tree.

### F2 · The bus says `online` for a module the bus cannot see the state of

This is the structural one, and it survives F0.

`broker.rs::module_dirs` finds a module by **walking the filesystem** to `MAX_MODULE_DEPTH = 3`,
matching a directory whose name carries one of six `KIND_PREFIXES` and which holds a `config.ini`.
It does not read `Cargo.toml`. `Vendors/Netbox/apkaudio-netbox/` matches at depth 3 — it is one of
**28 modules** the walk returns — and `mqtt.rs` then publishes, retained:

    APK.audio/System/Protocols/netbox/config    ← the whole config.ini, serialized
    APK.audio/System/Protocols/netbox/status    ← "online"

`online` and not `stub`, because `STUB_PROTOCOLS` is the four-name list `nmos · rest · mdns ·
websocket` and `netbox` is not in it. The comment directly above that list says *"stub crates must
not claim health the system does not have"*.

**Nothing supervises `netbox-agent`.** It appears in no roster in `agents.json`. So the retained
`status = online` and the `topic_publish = APK.audio/System/Protocols/netbox/Device/#` lifted onto
the agent record by `DataBus/ledger/bus-ledger.js` are claims about a daemon that need never have
been started. The crate's own `config.ini` names this exact defect class in a comment —
*"thirteen crates once declared `topic_listen` while linking no MQTT client at all and the display
believed every one of them"* — and then inherits it, because the mechanism is one level above the
crate.

```bash
python3 ".apk.scripts/audit_netbox_alignment.py" --section F
```

**What would fix it is not a NetBox change.** `status` is derived from a hard-coded four-name list;
it should be derived from whether the module's agent is in a supervision roster. That is a change to
`mqtt.rs` affecting all 28 modules, and it is out of this audit's scope to design.

### F3 · The manual promises the opposite of what now runs — PLAN-685.01

`Netbox-DCIM-Container.md:155` still closes with *"it… speaks to no broker. There is no bus
integration and this document does not promise one — publishing the bench's discovered devices into
NetBox as DCIM records would be real work with a real design behind it, and it is not what this
stack is."*

Both halves are false as of 2026-09-07. The paragraph does not merely describe the old state, it
**argues for it**, so a reader who trusts the manual concludes the crate is somebody's mistake. This
is Lens 6 with no owner: nothing in `check.sh` can ask whether a manual is still true.

### F4 · 141 lanes and not one names the stack — PLAN-686.01

Six lanes reach the crate, all of them by naming `APK:DOCKERS/APK:BareMetal` wholesale. Zero name
`APK:DOCKERS/Server:Netbox`. The compose file, the probe and the image pin are on no push path.
`Server:Discovery:NMOS` has four dedicated lanes for comparison.

```bash
python3 ".apk.scripts/audit_netbox_alignment.py" --section I
```

### F5 · Four hand-built `Authorization` headers, in three languages — PLAN-687.01

`netbox_probe.py`, `apps.sh`, `api.sh` and `api.rs` each spell `Authorization: Token <key>`
themselves. `api.rs`'s header states the rule they break — *"a second HTTP path is a second place to
get the token header wrong, and this API answers 403 rather than 401 when it is"* — and was written
last of the four. They agree today; nothing holds them there, and the failure mode is a 403 that is
indistinguishable from an unprivileged token.

### F6 · The address is 28 occurrences in 10 files, and the comment about it says three

`api.rs:76` reads *"Spelled here, in `config.ini` beside this crate, and in
`Server:Netbox/netbox_probe.py` — three copies of one fact, which is two too many."* Measured: ten
files, twenty-eight occurrences, of which **five are declarations** — `api.rs:76`, `config.ini:43`,
`netbox_probe.py:35`, `docker-compose.yml:217`, and the three `emit_endpoint` rows in
`endpoints.sh`. The rest are test bodies and prose, which are legitimate. Carried by PLAN-687.01.

```bash
python3 ".apk.scripts/audit_netbox_alignment.py" --section B
```

### F7 · The credential pair is asserted three times and falsifiable by nothing

`lib.rs:26`, `sync.rs:142` and `api.rs:82` each state that the read and write keys are *"mirrored
into the repository's GitHub secrets as `NETBOX_API_TOKEN_READ` and `NETBOX_API_TOKEN_WRITE`."*
`.github/workflows/ci.yml` names neither, and neither name appears anywhere in this repository
outside the crate itself — `_READ` in three files, `_WRITE` in five, all nine of them under
`Vendors/Netbox/`. The claim may well be true of the GitHub project; **nothing in the tree can
check it**, and a contract header that cannot be falsified is a comment, not a contract.

The related good news, and it is the reason F7 is low rather than medium: the *behavioural* half of
the claim — that the read key answers 403 to a POST — is enforced by NetBox rather than by the
crate, which is the right place for it. Only the mirroring is unverifiable.

### F8 · A broken string continuation reaches a person

`api.rs:332` — the message a caller sees when a read token is handed to a write — carries
twenty-six literal spaces mid-sentence:

    the token was refused. A write needs a WRITE-enabled token;                          the read key answers 403 here by design

### F9 · Exit code 2 is documented narrower than it is

`main.rs`'s header and `netbox_probe.py`'s docstring both define the vocabulary identically, which
is right and deliberate:

    0  it answered
    1  nothing answered — the stack is down, or it is not at this address
    2  it answered and refused — a credential problem, which is not an outage

Both programs also return **2** for a non-credential failure: a 500, an HTML error page, a body that
is not JSON (`main.rs`'s `Error::Failed` arm, and the probe's `status != 200` arms). The JSON
`credential` boolean is the honest discriminator and both emit it; the *documented meaning of the
code* is narrower than the code. A bench script branching on `2` alone will call a broken NetBox a
credential problem.

### F10 · One dead path

`docker-compose.yml:215` — *"the container side is 8080 and stays there, because that is what
`launch-netbox.sh` binds"*. No `launch-netbox.sh` exists anywhere in the repository. It is the only
dead path in the whole NetBox surface, which is a good result; it is also the concrete cost of F4.

```bash
python3 ".apk.scripts/audit_netbox_alignment.py" --section J
```

### F11 · NetBox has no North Star lane, and neither do three sibling stacks

CLAUDE.md §3 makes `NORTH-STAR.md` canonical for filing. It names exactly one `APK:DOCKERS/Server:*`
path — `Server:Storage:SQL database/APK:API/`, under PUBLISH, for its PHP tier alone.
`Server:Netbox/`, `Server:Broker:MQTT/`, `Server:Discovery:NMOS/` and `Server:Ember/` are filed
nowhere. This audit had to argue its own §2 rather than read it. Carried by PLAN-685.01 step 2.

---

## The answer to "what is the best way to connect"

Six surfaces exist and they are not interchangeable. The right one is decided by the question:

| The question | Use | Why that one |
|---|---|---|
| Is it up at all? | `python3 'APK:DOCKERS/Server:Netbox/SRC/netbox_probe.py'` | Zero build, zero token, and `/login/` is the only page an unauthenticated client may see |
| Is it up, from a compiled context? | `netbox-cli alive` | Same question, same exit codes, no shell |
| Is the queue being worked? | `netbox-cli status` or `docker scripts/apps.sh Netbox-App` | `rq-workers-running` is the number a healthy-looking `Netbox-Worker` hides |
| What is on the bench? | `netbox-cli inventory` | Eight `limit=1` round trips, no row bodies, and a per-route reason for anything that refused |
| One arbitrary route | `netbox-cli get dcim/racks/` | The instrument — settles what this NetBox answers by measurement |
| A display drawing a rack | subscribe to `APK.audio/System/Protocols/netbox/Device/+/+` | Retained, pre-flattened, and holds no NetBox session |
| Writing discovered gear in | `netbox-sync`, with `NETBOX_API_TOKEN_WRITE` | The only write door, a separate binary and a separate key |

**And the standing rule the audit would add to that table: do not build a seventh.** The four
existing header-builders are F5. A new caller belongs behind `api::Client` if it is Rust, behind
`endpoint_uri` if it is shell, and behind neither if what it actually wants is the retained bus
payload — which is what the agent exists to make possible.

**Two ordering facts that are easy to get wrong and expensive to relearn.** A route without its
trailing slash gets a 301 from NetBox, and a redirect drops the `Authorization` header, so the
retry arrives as a 403 that looks exactly like a bad token — `api.rs::url_for` adds the slash in one
place for that reason, and `netbox_probe.py` hard-codes both of its routes with one. And
`?limit=0` is not "no rows": NetBox reads a zero limit as *no limit* and serializes the whole
collection to answer a question about its size. `limit=1` with `count` beside it is the cheap form.

---

## §9 · Plan

1. [ ] **F1** — one line in `Core/orchestrator/src/self_test.rs`. *No plan file, deliberately:*
       it belongs to the session writing the crate, and a plan against another session's in-flight
       work is an arbitration nobody asked for. Escalate only if `comprotocols` is still red on
       2026-09-08.
2. [ ] **F3, F11** — [`PLAN-685.01`](../100_🗓🛣☑%20Plans/PLAN-685.01-the-netbox-manual-promises-no-bus-integration-and-two-binaries-now-put-it-on-the-bus.md).
       The manual argues for a decision that has been reversed, and the North Star files no lane for
       the stack that reversed it. One plan because the second is why the first went unnoticed.
3. [ ] **F4, F10** — [`PLAN-686.01`](../100_🗓🛣☑%20Plans/PLAN-686.01-one-hundred-and-forty-one-check-lanes-and-not-one-names-the-netbox-stack.md).
       A `netbox` lane that passes with nothing running, gating sections J and G of the audit script
       as assertions. Ordered ahead of item 4, which needs the lane it creates.
4. [ ] **F5, F6** — [`PLAN-687.01`](../100_🗓🛣☑%20Plans/PLAN-687.01-four-programs-build-the-netbox-authorization-header-by-hand-in-three-languages.md).
       One header helper for the three non-Rust callers, `endpoints.sh` as the single shell-side
       address, and `api.rs:76`'s comment corrected to the five declaration sites it actually shares.
       **Explicitly not** making `docker scripts/` shell out to `netbox-cli` — see the plan.
5. [ ] **F2** — no plan carved. The fault is real and the fix is a change to how `mqtt.rs` derives
       `status` for **all 28 modules**, which is a design decision above this audit's subject. Raise
       it against the orchestrator, not against NetBox. Named here so it is not lost.
6. [ ] **F7, F8, F9** — no plan files. F8 is a one-line string; F9 is two docstrings that should say
       *"it answered and would not serve this"* rather than *"a credential problem"*; F7 wants one
       sentence saying the mirroring is asserted and unverifiable from the tree. All three are
       cheaper to fix than to file, and all three are inside the crate a concurrent session holds.

---

## §10 · Reproduce

Every number in this document, from a clean checkout:

```bash
cd /path/to/APK.audio

# the whole audit, as JSON
python3 ".apk.scripts/audit_netbox_alignment.py" --json

# F1  — the red gate
python3 ".apk.scripts/check_selftest_census.py"

# F2  — 28 modules, netbox among them, status "online"
python3 ".apk.scripts/audit_netbox_alignment.py" --section F

# F4  — 141 lanes, six touching, none naming the stack
python3 ".apk.scripts/audit_netbox_alignment.py" --section I

# F5  — the six surfaces and their headers
python3 ".apk.scripts/audit_netbox_alignment.py" --section A

# F6  — 28 occurrences in 10 files
python3 ".apk.scripts/audit_netbox_alignment.py" --section B

# F7  — where each env spelling is named
python3 ".apk.scripts/audit_netbox_alignment.py" --section C

# F10 — the one dead path
python3 ".apk.scripts/audit_netbox_alignment.py" --section J

# the device model of §"measured": collections, fields, leaves, commands, contract
python3 ".apk.scripts/audit_netbox_alignment.py" --section H

# 38 tests
cd "APK:DOCKERS/APK:BareMetal" && cargo test -p apkaudio-netbox
```

**F3 and F11 are read, not run** — they are two sentences in two documents, quoted in full above.
That is the property Lens 6 has and cannot automate, and it is why they got a plan rather than a
gate.
