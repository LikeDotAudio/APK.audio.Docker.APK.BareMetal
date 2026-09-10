// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
/**
 * The declared v41 topic tree (guidelines T1): every family as data —
 * pattern, retain class, payload, roles. This table IS the namespace
 * documentation, and T5 hangs off it: retain policy belongs to the family,
 * never to the publish call-site.
 */

export type RetainClass = 'retained-state' | 'live-event'

export interface TopicFamily {
  pattern: string
  retain: RetainClass
  /**
   * contracts schema name of the payload, once it lands ('-' = free-form
   * during transition).
   *
   * GATED since PLAN-1109.01: `check_topic_grammar.py` refuses a name that is
   * not on disk. A shape counts as landed in any of three places, because
   * `schemas/` alone is `scripts/gen.ts`'s REGISTRY — the schemas that cross
   * the TS→Rust boundary — and a payload with only one side has no business
   * crossing it:
   *   • `contracts/schemas/<name>.schema.json`      — both sides
   *   • `export const <name>Schema` in `src/`       — TypeScript-side zod
   *   • `pub struct <name>` in `rust/src/`          — Rust-only
   * There is no fourth state: a parenthetical such as `(Phase 3)` says what
   * `-` already says, and is refused so that it says it in the docstring
   * instead, where a reader can be told WHICH shape is coming.
   */
  payload: string
  producer: string
  consumers: string[]
}

export const TOPIC_FAMILIES = {
  /**
   * SDP and ICE between the two halves of a WebRTC audio bridge, on the bus
   * this bench already has rather than a second control plane to secure and
   * discover.
   *
   * `{role}` is the CLOSED enum `WEBRTC_SIGNAL_ROLES` in grammar.ts. Each side
   * publishes under its own role and subscribes to the other's, so a room name
   * pairs exactly two agents; the topic is derived from `--room` at runtime,
   * which is why neither crate's `config.ini` declares a `topic_publish` and
   * both say so where the key would have gone.
   *
   * live-event, and MEASURED rather than assumed: both publishers pass
   * `false` for retain (both crates' `src/signal.rs:68`) and each module's docstring
   * gives the reason in its own words — *"A retained offer is a stale offer:
   * a peer that reconnects would answer a session that ended, and the ICE
   * candidates in it point at ports nobody is listening on any more."*
   *
   * The first family on a top-level segment other than Discovery/Gui/Komand/
   * Tests/System, and declared rather than renamed: the namespace was chosen
   * deliberately when the pair landed (2026-09-04) and is on the wire between
   * two running binaries, so a rename would break a proven pairing to make the
   * tree look tidier. It stood undeclared for two days and was the standing
   * half of the `topicroots` red. PLAN-414.01.
   */
  webrtcSignal: {
    pattern: 'APK.audio/Audio/WebRTC/{room}/{role}',
    retain: 'live-event',
    payload: '-',
    producer: 'APK:DOCKERS/APK:BareMetal/SRC/AUDIO/Soundcard_to_webrtc + APK:DOCKERS/APK:BareMetal/SRC/AUDIO/Webrtc_to_Soundcard',
    consumers: ['the opposite role in the same room'],
  },
  discovery: {
    pattern: 'APK.audio/Discovery/{protocol}/{deviceId}',
    retain: 'retained-state',
    payload: 'DeviceRecord',
    producer: 'device-registry (Phase 4)',
    consumers: ['discovered-tab'],
  },
  /**
   * PAYLOAD OPEN. This row said `Envelope` from the day it was typed until
   * 2026-09-10, and there has never been an `Envelope` anywhere in this tree —
   * no schema, no zod, no Rust struct. `rust/src/spog_envelope.rs` is the
   * nearest name and is a different thing entirely: SPOG's vendored protobuf
   * wire shape off `SPOG/<path>/params/<slug>`, not a `Gui/` write. What
   * actually crosses this family is a bare scalar or a small object per widget
   * and no two widgets have agreed on it, which is exactly what `-` is for.
   * PLAN-1109.01.
   */
  gui: {
    pattern: 'APK.audio/Gui/{...panelPath}/{field}',
    retain: 'live-event',
    payload: '-',
    producer: 'browser widgets',
    consumers: ['browser widgets', 'komand-agent'],
  },
  /**
   * The retained half of `Gui/`, split out for its retain class alone — the
   * same split, and the same reason, as bareMetal/bareMetalCommand/
   * bareMetalStream and capturePoint/capturePointPoke.
   *
   * A widget publish is an EVENT: somebody moved a control, and every other
   * shell should see the move once. A fader position is not that. It is a
   * SETTING, and a desk that comes up blank after a reconnect is a broken desk
   * — so these publishers are right to pass `retain: true` and the `gui` family
   * was the wrong home for them. T5 puts retain on the family and one family
   * cannot carry both classes; hence a family rather than a wider `gui`.
   *
   * `{stateRoot}` is the CLOSED enum `GUI_STATE_ROOTS` in grammar.ts, where the
   * six roots are listed with the file and line of the `retain: true` that put
   * each one there. The path below a root is OPEN and zero-or-more: the desk
   * addresses `Mixer/Desk/Strip/{id}/{field}` five deep while `Gui/DrumSets` is
   * the whole topic.
   *
   * DECLARED AFTER `gui` HERE AND BEFORE IT IN match-rules.ts. This table is
   * documentation and reads best beside the family it splits; the match table
   * is executable and its order is the order `Topics.parse` tests its arms in,
   * so the exact form has to precede the general one there or it is shadowed.
   */
  guiState: {
    pattern: 'APK.audio/Gui/{stateRoot}/{...path}',
    retain: 'retained-state',
    payload: '-',
    producer: 'APK:DOCKERS/APK:audio:WebPortal/SRC/APK:OS/Mixer/desk, APK:DOCKERS/APK:audio:WebPortal/SRC/APK:OS/Simulation/bims, SAMPLE and PLAY mqttBus',
    consumers: ['browser widgets', 'APK:OS shell'],
  },
  /**
   * The shell's own retained traffic — who has what open, who is in the room,
   * and what is wrong. `{seatLeaf}` is the CLOSED enum `SHELL_SEAT_LEAVES` in
   * grammar.ts, where each leaf carries the file and line of the `retain: true`
   * that put it there.
   *
   * This family is the whole reason the `ApkOs/` root could not simply be
   * renamed. Everything the shell published lived on a second root that no
   * contract declared, so `Topics.parse` returned `unknown` for all of it and no
   * retain class was ever asserted. Folding it under `Gui/` made it visible, and
   * the first thing that became visible was that three call-sites publish
   * `retain: true` into a family declared live-event. T5 puts retain on the
   * family and one family cannot carry both classes; hence this, split off
   * `gui` for the same reason and in the same shape as `guiState`.
   *
   * DECLARED BEFORE `gui` AND BEFORE `guiState` in match-rules.ts. The seat is
   * the exact form and `gui` is the general one that would otherwise shadow it;
   * `guiState` is ordered ahead of `gui` for that same reason and either order
   * between the two is safe, since a display named after a state root would be
   * read as retained state either way.
   */
  shellSeat: {
    pattern: 'APK.audio/Gui/{...path}/{seatLeaf}/{clientId}',
    retain: 'retained-state',
    payload: '-',
    producer: 'APK:DOCKERS/APK:audio:WebPortal/SRC/APK:OS/DataBus/check-in, APK:DOCKERS/APK:audio:WebPortal/SRC/APK:OS/Apps/Chat/room, APK:DOCKERS/APK:audio:WebPortal/SRC/APK:OS/Apps/Chat/sos',
    consumers: ['APK:OS shell desktop lamps', 'chat roster'],
  },
  /**
   * PAYLOAD OPEN, and the shape it is waiting for is called `KomandHandlerMsg`
   * — the name this row carried as `'KomandHandlerMsg (Phase 3)'` until
   * 2026-09-10. The parenthetical was the honest half and the bare name was
   * not: `payload` is read as "the shape has landed", and nothing named
   * `KomandHandlerMsg` exists. `KomandHandlerWireSchema` in `src/layout/` is
   * the widget's binding declaration, not the cmd payload. PLAN-1109.01.
   */
  komandCmd: {
    pattern: 'APK.audio/Komand/cmd/{verb}/{deviceClass}/{model}',
    retain: 'live-event',
    payload: '-',
    producer: 'browser widgets',
    consumers: ['komand-agent'],
  },
  /**
   * PAYLOAD OPEN, awaiting `KomandStateDoc` — carried here as
   * `'KomandStateDoc (Phase 3)'` until 2026-09-10, for the reason `komandCmd`
   * above states. PLAN-1109.01.
   */
  komandState: {
    pattern: 'APK.audio/Komand/state/{deviceClass}/{model}/{capability}',
    retain: 'retained-state',
    payload: '-',
    producer: 'komand-agent',
    consumers: ['browser widgets'],
  },
  /**
   * WHAT THE AGENT IS DOING, so that a restart does not forget it — the whole
   * family, and it is one exact topic.
   *
   * `APK.audio/Komand/Clock/Armed` carries the controls that are reading the
   * bench clock out loud. It is the agent's own state about itself, in the
   * shape `agent_state` already uses on this bus: a conclusion that stays true
   * while the process is down, so it is retained, and CLEARED with a
   * zero-length retained publish the moment nothing is armed. A retained value
   * that outlives the thing it describes is the mirror bug, six instances deep
   * in this tree; the clear is what keeps this off that list.
   *
   * WHY THIS FAMILY HAD TO EXIST AT ALL. Arming is published on a `gui` topic,
   * and KOMAND refuses to act on a RETAINED value there — that refusal is what
   * stops a reconnect re-firing every panel's last position, `*RST` at every
   * discovered instrument included. So the arming word is a command, it is
   * gone the instant it is delivered, and an agent that restarts a second
   * later has no way to learn it happened: `armed` was a `HashMap` in a stack
   * frame and every tick box stayed ticked over a generator that had quietly
   * stopped following the clock. This family is the state half, on a topic of
   * its own, so nothing about `p.retain` on `gui` has to move. PLAN-736.01.
   *
   * PRODUCED AND CONSUMED BY ONE AGENT, which is why the payload is Rust-only
   * (`contracts/rust/src/komand_clock.rs`) for the reason `agent_state` gives:
   * every publisher and every reader of this topic is a Rust binary, and a
   * zod schema with no TypeScript consumer is a second shape to keep in step
   * for nobody. The arming WORD inside the document is carried opaquely — the
   * vocabulary lives in `time_of_day.rs::read_arm` and is gated by
   * `check.sh clocksync`, and restating it here would be its fifth statement.
   */
  komandClockArmed: {
    pattern: 'APK.audio/Komand/Clock/Armed',
    retain: 'retained-state',
    payload: 'ArmedLedger',
    producer: 'komand-agent (mqtt.rs, on every arm and disarm)',
    consumers: ['komand-agent itself, on connect'],
  },
  komandMonitor: {
    pattern: 'APK.audio/Komand/monitor/{in|out}',
    retain: 'live-event',
    payload: '-',
    producer: 'komand-agent',
    consumers: ['CommandRouter'],
  },
  /**
   * Every MIDI event this bench maps, as the topic it lands on:
   * `MIDI/{device}/{channel}/{control}`. One publisher — `Protocol-midi`,
   * through `mapper.rs`'s `topic_and_value` — and, measured on 2026-09-06, no
   * subscriber at all: it is a tree that is written and not yet read.
   *
   * A TOP-LEVEL SEGMENT, DECLARED RATHER THAN MOVED, and the alternative was
   * real: `System/` already holds the bench's own infrastructure and a case
   * could be made that this belongs there. It was declined for the reason
   * `webrtcSignal` was declared rather than renamed — the namespace is on the
   * wire, `Protocol-midi/config.ini` documents it in prose as the tree this
   * crate publishes to, and a rename to make the table look tidier breaks a
   * running thing to buy nothing. `System/Protocols/midi/**` already exists
   * beside it and is a different tree: that one is the AGENT's config and
   * status (the legacy `midiDeviceTree`/`protocolConfig` arms), this one is
   * the DATA the agent produces.
   *
   * retained-state, and the reason is the module's own docstring rather than a
   * `retain=` flag: nothing publishes this today, so there is no flag to read.
   * `mapper.rs:43` opens *"The retained topic one MIDI event lands on"* and
   * `:45` gives the argument — *"A note-off publishes 0 whatever velocity
   * arrived with it: the topic is the note's state, and a release is not a
   * quieter press."* That is the `guiState` argument in MIDI's words: a fader
   * position is a SETTING, and a desk that comes up blank after a reconnect is
   * a broken desk. A publisher that lands here and passes `retain: false` is a
   * disagreement with this line, and `check.sh retainclass` is where it shows.
   *
   * `{channel}` is the CLOSED enum `MIDI_CHANNELS` in grammar.ts — closed at
   * sixteen by the MIDI 1.0 status byte, not by a count of this bench.
   * `{control}` is OPEN and deliberately so: `cc{n}` and `note{n}` are minted
   * by `mapper.rs`, and its fourth arm passes the message type through
   * verbatim, so the leaf is whatever the driver called the message.
   */
  midi: {
    pattern: 'APK.audio/MIDI/{device}/{channel}/{control}',
    retain: 'retained-state',
    payload: '-',
    producer: 'APK:DOCKERS/APK:BareMetal/SRC/Protocol/Protocol-midi (mapper.rs topic_and_value)',
    consumers: ['(none yet — this tree is written and not read)'],
  },
  tests: {
    // live-event, not retained: the family mixes setpoints with one-shot
    // commands (JumpCommand, RunSequence, TriggerSweep), and a retained command
    // re-fires the test on every reconnect. State is re-emitted by execute_step.
    pattern: 'APK.audio/Tests/{suite}/{...path}',
    retain: 'live-event',
    payload: '-',
    producer: 'test-orchestrator + browser widgets',
    consumers: ['test-orchestrator', '2_Tests panels'],
  },
  /**
   * The bench's clock of record: one message saying when the next NRC minute
   * mark falls and how far this bench's clock is from the official one.
   *
   * The whole family is ONE EXACT TOPIC. `APK.audio/Time/Mark` has no
   * variable segment and no sibling — measured, not assumed: the only
   * publisher is `APK:Softapps/TIME/NRC Time Signal/index.html`, the only
   * subscriber is `APK:BareMetal/APK:audio:komand/src/mqtt.rs`, and both
   * name that one string. It is declared as a leaf rather than as
   * `Time/{...path}` for the reason `capturePointSweep` is: a family with a
   * hole in it admits the next drift invisibly.
   *
   * A TOP-LEVEL SEGMENT, DECLARED RATHER THAN MOVED to `System/`. The case for
   * `System/Time/Mark` is the same one `System/Counters` and `System/Agents`
   * make, and it was declined the same way `webrtcSignal` was: the topic is on
   * the wire between two running things today (PLAN-458.01 landed the
   * subscriber on 2026-09-06), a rename needs both ends changed in one act,
   * and a RETAINED message would be left behind on the old topic for every
   * broker that has one. Tidiness is not worth a stale mark nobody clears.
   *
   * retained-state, and MEASURED off the publisher rather than chosen:
   * `index.html` passes `{ retain: true, qos: 0 }` on the scheduling publish
   * and clears the topic with a zero-length retained publish when nothing is
   * armed. NO LINE NUMBER IS TYPED HERE, in this row or in this comment: the
   * one that was drifted twelve lines and nothing re-read it (PLAN-724.01).
   * `check_retain_class.py` resolves both call sites on every run and prints
   * the live numbers, so the fact exists in a tool and does not need to exist
   * in a literal that only rots. The page
   * states the reason in its own header — *"the useful question is 'when is
   * the next mark' asked by something that has just connected, and a message
   * that only exists at the moment it is sent cannot answer it."*
   *
   * THE RETAINED-MARK TRAP IS THE CONSUMER'S, and it is worth stating here
   * because the family declares the retain class. Two of the five payload
   * fields are INSTANTS (`nextMarkEpochMs`, `computedAt`) and a subscriber
   * connecting an hour later is handed an hour-old one. `time_of_day.rs`
   * reads `offsetMs` alone for exactly that reason: an offset is a measured
   * quantity rather than a moment, so a stale copy of it is still very nearly
   * true. That hazard, and the seven fields it applies to, are now a schema
   * rather than two prose docstrings — `src/time-mark.ts`, PLAN-656.01, which
   * also carries `disciplineOffsetMs()`, the rule above as code.
   */
  timeMark: {
    pattern: 'APK.audio/Time/Mark',
    retain: 'retained-state',
    payload: 'TimeMark',
    producer: 'APK:DOCKERS/APK:audio:WebPortal/SRC/APK:Softapps/TIME/NRC Time Signal (index.html)',
    consumers: ['APK:DOCKERS/APK:BareMetal/SRC/APK:audio:komand (time_of_day.rs)'],
  },
  agents: {
    pattern: 'APK.audio/System/Agents/{agent}',
    retain: 'retained-state',
    payload: 'AgentHeartbeat',
    producer: 'every agent + browser sessions',
    consumers: ['system-panels', 'supervisor'],
  },
  config: {
    pattern: 'APK.audio/System/Config/{agent}',
    retain: 'retained-state',
    payload: '-',
    producer: 'orchestrator',
    consumers: ['agents', 'ProtocolConfigDisplay'],
  },
  dataMigration: {
    pattern: 'APK.audio/System/DataMigration/{source}/{key}',
    retain: 'retained-state',
    payload: '-',
    producer: 'data-migration importers + browser widgets',
    consumers: ['orchestrator', '3_Data_Migration panels'],
  },
  repositoryManager: {
    // Declared ahead of its agent: the panel publishes, nothing subscribes yet.
    pattern: 'APK.audio/System/RepositoryManager/{...path}',
    retain: 'live-event',
    payload: '-',
    producer: 'browser widgets',
    consumers: ['(none yet — no agent serves this)'],
  },
  /**
   * A capture point's own identity — the thing on the bench, distinct from
   * `gui`, which is where its *panel* lives. A capture point is a thing; its
   * panel is a drawing of that thing, and the two must not share a family.
   *
   * Declared as three tight shapes rather than one `{...path}` catch-all: the
   * whole finding in PLAN-12.01 was that a grammar with a hole is a grammar
   * that admits the next drift invisibly, so the segments are bounded here.
   */
  capturePoint: {
    // {key} and {terminal} are ADDRESSES (IP:port, MAC, mDNS name), not plain
    // segments — they legitimately carry dots and colons.
    pattern: 'APK.audio/System/CapturePoints/{category}/{key}/{terminal}',
    retain: 'retained-state',
    payload: '-',
    producer: 'build_capture_points.py + APK:DOCKERS/APK:audio:WebPortal/SRC/APK:OS/discovery_sweep.py',
    consumers: ['6_Capture_Points panels', 'DataBus/ledger'],
  },
  capturePointSweep: {
    // Retained: "when was this last checked, and when is it next" has to
    // survive a page load, or every fresh panel draws grey.
    pattern: 'APK.audio/System/CapturePoints/Sweep',
    retain: 'retained-state',
    payload: '-',
    producer: 'APK:DOCKERS/APK:audio:WebPortal/SRC/APK:OS/discovery_sweep.py',
    consumers: ['6_Capture_Points panels'],
  },
  capturePointPoke: {
    // live-event, not retained: a poke is one row asked by hand, and a
    // retained poke result re-answers a question nobody asked on reconnect.
    pattern: 'APK.audio/System/CapturePoints/Poke',
    retain: 'live-event',
    payload: '-',
    producer: 'APK:DOCKERS/APK:audio:WebPortal/SRC/APK:OS/server.py',
    consumers: ['6_Capture_Points panels', 'DataBus/ledger'],
  },
  /**
   * A capture's own identity — a taken reading, filed by kind. Same
   * distinction as `capturePoint`: the capture is the thing, its panel is
   * the drawing.
   */
  capture: {
    pattern: 'APK.audio/System/Captures/{kind}/{capture}',
    retain: 'retained-state',
    payload: '-',
    producer: 'build_captures.py',
    consumers: ['7_Captures panels'],
  },
  /**
   * A protocol agent's own config and status. Every
   * `config.ini` under every `ComProtocols/apkaudio-…` crate announces itself
   * here and the orchestrator republishes it retained, so this is how a
   * protocol appears in the shell at all. 16 config.ini files and ~600 references across Rust,
   * Python, JS and the panel tree were writing it while it was declared
   * NOWHERE — the same defect as the capture points above, an order of
   * magnitude larger. Depth below {proto} is open: each agent owns its own
   * sub-keys (config, sub, pub, ignore, status, …).
   *
   * THE OPEN DEPTH IS WHY AES70'S FOUR ADDRESS SHAPES NEED NO FAMILY OF THEIR
   * OWN, and that is a decision rather than an omission. The bridge publishes
   * `.../aes70/ONO/{ono}/Method/{index}`, `.../aes70/ONO/{ono}/Event/{index}`,
   * `.../aes70/Handle/{handle}/Status/{status}` and `.../aes70/KeepAlive` —
   * four leaf shapes under one `{proto}`, admitted by `{...path}` above. They
   * used to land under `APK.audio/Protocol/AES70/`, a family of one that this
   * table did not declare and no subscriber read, while the retained config the
   * orchestrator publishes said `System/Protocols/aes70`. Minting a fifth
   * family for them would put a second undeclared family INSIDE this one, which
   * is the shape this row's own history is about. PLAN-796.01.
   */
  protocols: {
    pattern: 'APK.audio/System/Protocols/{proto}/{...path}',
    retain: 'retained-state',
    payload: '-',
    producer: 'orchestrator + every ComProtocols agent',
    consumers: ['Protocols window', '5_Protocols panels'],
  },
  /**
   * A scan's narration, split out for its retain class alone — the third
   * instance of the shape that split bareMetal into bareMetalCommand and
   * capturePoint into capturePointPoke.
   *
   * live-event, not retained: the two halves of one scan sit 22 lines apart in
   * `Core/orchestrator/src/services/visa.rs` and DISAGREE about retain, which
   * is what proves the family above was too broad rather than either call-site
   * wrong. `Scan/State` goes out QoS 1 `retain=true` at :226 — a scan's
   * conclusion, which a panel loading later must be told. `Scan/Log` goes out
   * QoS 0 `retain=false` at :248 — a narration line, and the comment above it
   * says dropping one under load beats slowing the scan for it. Retaining that
   * would leave one stale line answering on every reconnect, which is the
   * mirror bug.
   *
   * `{proto}` stays variable, as `{target}` does for bareMetalCommand: only
   * `visa` scans today, and pinning the literal would put one protocol's name
   * in a grammar the family it splits keeps open.
   */
  protocolsScanLog: {
    pattern: 'APK.audio/System/Protocols/{proto}/Scan/Log',
    retain: 'live-event',
    payload: 'ScanLogLine',
    producer:
      'APK:DOCKERS/APK:BareMetal/SRC/Core/orchestrator/src/services/visa.rs (SCAN_LOG_TOPIC)',
    consumers: ['comMQTT/MqttProvider.jsx', 'libControl/special/ScanActivity'],
  },
  // NOTE: `APK.audio/Protocol/{family}/…` is deliberately NOT declared here.
  // It is already classified as the legacy `wsSideBus` family (legacy.ts:48) —
  // the /ws SystemState side-bus, which is retiring and never rides MQTT.
  // Declaring it as first-class would silently un-deprecate a namespace
  // somebody decided to retire, turning 100 deprecation findings into zero.
  /**
   * The Folder Navigator's selected path and its trigger. Surfaced only when
   * `topic_publish_path` and `topic_trigger` were added to the validator's
   * topic-key set (PLAN-12.01) — six topics under two key names no rule had
   * ever read. Produced and consumed entirely in the browser today
   * (`APK:OS/Folder Navigator/`, `FileBrowserButton.jsx`); no agent serves it,
   * which is declared here rather than left implied.
   */
  fileBrowser: {
    pattern: 'APK.audio/System/FileBrowser/{key}',
    retain: 'retained-state',
    payload: '-',
    producer: 'FileBrowserButton.jsx + APK:DOCKERS/APK:audio:WebPortal/SRC/APK:OS/Folder Navigator',
    consumers: ['(browser only — no agent serves this)'],
  },
  /**
   * A per-agent monotonic counter sample. NOT retained, deliberately: a
   * retained counter is *the last count observed*, which outlives the process
   * and keeps answering after the agent is dead. See agent-counters.ts for the
   * whole argument, and PLAN-34.02 for why it is a counter and not a rate.
   */
  agentCounters: {
    pattern: 'APK.audio/System/Counters/{agent}',
    retain: 'live-event',
    payload: 'AgentCounters',
    producer: 'every agent that counts anything',
    consumers: ['Protocols window (rate column)', 'Commits'],
  },
  /**
   * The bench's own hardware — every ESP32 node, every Pi, the HID pucks, the
   * desktop probes and the two single devices `mqtt_agent.py` speaks for.
   *
   * 443 distinct topics are declared under this root by the manifests in
   * `APK:BareMetal/SRC/Modules:ESP32/` (187) and `APK:BareMetal/SRC/Vendors/PI/`
   * (256) -- the pair this comment and grammar.ts both called
   * `APK:BareMetal/{ESP32,PI}/` until 2026-09-10, which is a directory that
   * exists under neither spelling; the two commands that re-derive the split are
   * in `BAREMETAL_TARGETS`, and both still give these numbers. Two more are live
   * on the wire right now,
   * while NO family declared it: every one of them parsed `{ kind: 'unknown' }`
   * — no retain class, no payload schema, and outside the egress guard, which
   * can only iterate what is declared here. PLAN-133.01.
   *
   * `{target}` is a CLOSED enum (grammar.ts `BAREMETAL_TARGETS`). The tail
   * below it is OPEN, and that is not laziness: four of the six targets are
   * families addressed by host — `PI/{host}/web/dashboard`,
   * `HID/SpaceNavigator/{host}/status` — and the host does not sit in the same
   * position in both, because a probe names its CLASS before its host. The
   * other two, `ESP32_Beskar2d2` and `HAL_Fader`, are single devices with no
   * host segment at all and publish straight to `{target}/config`. A mandatory
   * `{node}` would bind `config` as a host name for those two, which is a hole
   * of exactly the shape PLAN-12.01 is about. The guard that earns its keep
   * here is the bounded target; the tail belongs to the target, as it does for
   * `protocols`.
   *
   * Tail segments are ADDRESSES rather than plain segments for the same reason
   * `capturePoint` uses them: a `{host}` is whatever `socket.gethostname()`
   * returned and may be an FQDN carrying dots. `/`, `+`, `#` and spaces are
   * still refused — those would break routing rather than merely look odd.
   *
   * This family is the RETAINED half: `status` (published `retain=True` by both
   * probes), `config` (published retained by `mqtt_agent.py:199` on every
   * start), and the manifests' `enable`, which is a `_SmartToggle` carrying
   * `is_sticky: true` — a setpoint that must survive a reload.
   */
  bareMetal: {
    pattern: 'APK.audio/System/BareMetal/{target}/{...path}',
    retain: 'retained-state',
    payload: '-',
    producer: 'ESP32 + PI nodes, Monitor Probes, mqtt_agent.py',
    consumers: ['Bare Metal panels', 'orchestrator', 'APK:DOCKERS/APK:audio:WebPortal/SRC/APK:OS/Multiviewer/feeds'],
  },
  /**
   * The one-shot leaf, split out for its retain class alone — T5 says retain
   * policy belongs to the family, and these leaves disagree with the one above.
   *
   * live-event, not retained: `command` is a `_GuiActuator` ("RUN LEVEL
   * METERING"), 83 of them across the manifests, and a retained command
   * re-fires on every reconnect. Same argument as `tests`, same split as
   * capturePoint/capturePointPoke.
   */
  bareMetalCommand: {
    pattern: 'APK.audio/System/BareMetal/{target}/{...path}/command',
    retain: 'live-event',
    payload: '-',
    producer: 'browser widgets',
    consumers: ['ESP32 + PI nodes'],
  },
  /**
   * The probes' unretained half — `telemetry` and `control`.
   *
   * A third family rather than a wider first one because the retain class was
   * MEASURED off the publishers and it disagrees: `telemetry` goes out with no
   * retain flag (six axes at rate, where a retained sample is a stale one) and
   * `control` is ping/poll/zero. Named `Stream` rather than folded into
   * `bareMetalCommand` because a family called "command" holding telemetry is a
   * name that has to be explained, and the leaves are live for two different
   * reasons worth keeping apart.
   */
  bareMetalStream: {
    pattern: 'APK.audio/System/BareMetal/{target}/{...path}/{telemetry|control}',
    retain: 'live-event',
    payload: '-',
    producer: 'spacenavigator_probe.py + linux_desktop_monitor.py + mqtt_agent.py --demo',
    consumers: ['APK:DOCKERS/APK:audio:WebPortal/SRC/APK:OS/SpaceMouse', 'APK:DOCKERS/APK:audio:WebPortal/SRC/APK:OS/Multiviewer/feeds'],
  },
  /**
   * PAYLOAD OPEN. `LogEvent` was declared here and never written — no schema,
   * no zod, no Rust struct — while the consumer row still says
   * `system console (Phase 4)`. A payload name and an unbuilt consumer are the
   * same fact stated twice; only the consumer row was honest about it.
   * PLAN-1109.01.
   */
  log: {
    pattern: 'APK.audio/System/Log/{source}/{level}',
    retain: 'live-event',
    payload: '-',
    producer: 'every agent',
    consumers: ['system console (Phase 4)'],
  },
  missions: {
    pattern: 'APK.audio/System/Missions/{...path}',
    retain: 'retained-state',
    payload: '-',
    producer: 'APK:DOCKERS/APK:audio:WebPortal/SRC/APK:OS/Missions, APK:DOCKERS/APK:audio:WebPortal/SRC/APK:OS/Midi/generators, heartbeat agent',
    consumers: ['APK:OS panels', 'Re-Cycle runner'],
  },
  shells: {
    pattern: 'APK.audio/System/Shells/{...path}',
    retain: 'live-event',
    payload: '-',
    producer: 'APK:OS shell heartbeats, broker probe',
    consumers: ['APK:OS DataBus'],
  },
  vendors: {
    pattern: 'APK.audio/System/Vendors/{...path}',
    retain: 'retained-state',
    payload: '-',
    producer: 'APK:DOCKERS/APK:BareMetal/SRC/Vendors (Google, NDI)',
    consumers: ['vendor discovery and control panels'],
  },
} as const satisfies Record<string, TopicFamily>

export type FamilyKind = keyof typeof TOPIC_FAMILIES

/** T5: the MQTT layer reads the retain flag from here, not from call-sites. */
export function retainClassOf(kind: FamilyKind): RetainClass {
  return TOPIC_FAMILIES[kind].retain
}
