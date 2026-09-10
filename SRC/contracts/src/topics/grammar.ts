// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
/**
 * Segment grammar for the APK.audio topic tree (guidelines T4).
 *
 * One rule set, enforced by every builder: explicit charsets, no spaces,
 * no empty segments, no MQTT wildcard/injection characters. The parser
 * rejects — it never guesses.
 */

export const ROOT = 'APK.audio'
export const GUI_ROOT = 'APK.audio/Gui'

/** Plain segment: protocol names, agent names, models, classes. */
const SEGMENT_RE = /^[A-Za-z0-9_-]+$/

/**
 * Device identity (guidelines D2): `{protocol}:{stableKey}`. The stable key
 * may carry VISA-resource characters (`.`, `:`), never `/`, `+`, `#`, spaces.
 */
const DEVICE_ID_RE = /^[a-z0-9]+:[A-Za-z0-9._:-]+$/

/**
 * An ADDRESS segment: a thing's location on the bench rather than its name.
 * Capture-point keys and terminals are IP:port pairs, MACs and mDNS names —
 * `192.168.10.123_5004`, `1f4c…._airplay._tcp.local.` — so they carry dots
 * and colons that SEGMENT_RE forbids. Same character class as a device id's
 * stable key (D2), minus the required protocol prefix. Still never `/`,
 * `+`, `#` or a space: those would break routing rather than merely look odd.
 */
const ADDRESS_RE = /^[A-Za-z0-9._:-]+$/

/** Capability id (guidelines Y3): dotted path, e.g. `frequency.center`. */
const CAPABILITY_RE = /^[A-Za-z0-9_-]+(\.[A-Za-z0-9_-]+)*$/

export const KOMAND_VERBS = ['set', 'rig', 'nab', 'do'] as const
export type KomandVerb = (typeof KOMAND_VERBS)[number]

export const MONITOR_DIRS = ['in', 'out'] as const
export type MonitorDir = (typeof MONITOR_DIRS)[number]

export const LOG_LEVELS = ['trace', 'debug', 'info', 'warn', 'error'] as const
export type LogLevel = (typeof LOG_LEVELS)[number]

/**
 * The two halves of a WebRTC signalling room — a CLOSED set of exactly two,
 * because the roles are fixed by DIRECTION and not chosen.
 *
 * `Soundcard_to_webrtc` is the side that has media, so it is the side that
 * knows a session is wanted: it always OFFERS. `Webrtc_to_Soundcard` always
 * ANSWERS. Each publishes under its own role and subscribes to the other's,
 * which is what makes a room name pair exactly two agents and leaves a stray
 * third inert. Both are read off `Audio/{Soundcard_to_webrtc,
 * Webrtc_to_Soundcard}/src/signal.rs:35-40` (`Role::leaf`), not chosen here.
 *
 * WHAT MINTS A THIRD: a third participant in a room, which would be a
 * different topology (an SFU) rather than a new leaf on this one.
 */
export const WEBRTC_SIGNAL_ROLES = ['offerer', 'answerer'] as const
export type WebrtcSignalRole = (typeof WEBRTC_SIGNAL_ROLES)[number]

/**
 * The sixteen MIDI channels, spelled the way the wire spells them — `ch0`
 * through `ch15`. A CLOSED set, and the only closed set in this file that is
 * closed by somebody else's standard rather than by a count of this bench:
 * the MIDI 1.0 status byte carries the channel in FOUR BITS, so there is no
 * seventeenth and there never will be. Nothing mints one.
 *
 * It is a vocabulary rather than an open segment because the publisher cannot
 * enforce it. `Protocol-midi/src/mapper.rs` takes `channel: u8` — 0..=255 —
 * and until it was moved onto `Topics.midi.control()` it would happily have
 * built `APK.audio/MIDI/{device}/ch200/cc7` and published into a namespace no
 * subscriber binds. The builder now refuses that input, which is the whole
 * benefit a family gets from being declared.
 *
 * The `ch` prefix is part of the segment and not a separator: `mapper.rs:50`
 * wrote `ch{}` into the topic from the day the tree was minted, and it is on
 * the wire that way.
 */
export const MIDI_CHANNELS = [
  'ch0', 'ch1', 'ch2', 'ch3', 'ch4', 'ch5', 'ch6', 'ch7',
  'ch8', 'ch9', 'ch10', 'ch11', 'ch12', 'ch13', 'ch14', 'ch15',
] as const
export type MidiChannel = (typeof MIDI_CHANNELS)[number]

/**
 * The bare-metal targets that publish under `System/BareMetal/`. A CLOSED set,
 * for the reason `capturePoint` states in tree.ts: a grammar with a hole admits
 * the next drift invisibly. A target not listed here parses `unknown`, which is
 * the whole point — 443 declared topics and two live probes parsed `unknown`
 * for as long as no family declared this root at all.
 *
 * All six are measured, not guessed, AND THE MEASUREMENT IS RE-RUNNABLE --
 * which it was not until 2026-09-10, because this paragraph named a directory
 * pair `APK:BareMetal/{ESP32,PI}/` that does not exist under either spelling.
 * The two manifest trees are `APK:BareMetal/SRC/Modules:ESP32/` (124 manifests)
 * and `APK:BareMetal/SRC/Vendors/PI/` (139), and re-measuring them from the
 * repository root gives the same two numbers this comment has always stated:
 *
 *   grep -rhoE 'APK\.audio/System/BareMetal/[^"[:space:]]+' \
 *     'APK:DOCKERS/APK:BareMetal/SRC/Modules:ESP32' | sort -u | wc -l   # 187
 *   grep -rhoE 'APK\.audio/System/BareMetal/[^"[:space:]]+' \
 *     'APK:DOCKERS/APK:BareMetal/SRC/Vendors/PI'    | sort -u | wc -l   # 256
 *
 * `HID` and `MonitorProbes` are the two probe roots that are publishing right
 * now (`Monitor Probes/SpaceNavigator/spacenavigator_probe.py`, `Monitor
 * Probes/Linux Desktop Monitor/linux_desktop_monitor.py`,
 * `Core/orchestrator/src/sys_monitor.rs:24`); `ESP32_Beskar2d2` and
 * `HAL_Fader` are the two entries in `MQTT Data base/mqtt_agent.py`'s MANAGERS
 * table, which publishes `{target}/config` RETAINED on every start.
 *
 * What mints a seventh is a target root in that MANAGERS table or a THIRD
 * manifest tree beside those two. Adding one means editing this list, and that
 * is deliberate rather than an oversight.
 */
export const BAREMETAL_TARGETS = [
  'ESP32',
  'PI',
  'HID',
  'MonitorProbes',
  // Two single devices rather than families of nodes: mqtt_agent.py addresses
  // them directly, with no host segment at all, so they publish straight to
  // `{target}/config` and `{target}/telemetry`. This is why the tail below a
  // target is open rather than a mandatory `{node}`.
  'ESP32_Beskar2d2',
  'HAL_Fader',
] as const
export type BareMetalTarget = (typeof BAREMETAL_TARGETS)[number]

/**
 * The one-shot leaf. A `_GuiActuator` ("RUN LEVEL METERING"), 83 of them across
 * the ESP32 and PI manifests, and a retained command re-fires on every
 * reconnect — the argument the `tests` family already records in tree.ts.
 *
 * `enable` is deliberately NOT here: it is a `_SmartToggle` carrying
 * `is_sticky: true`, a setpoint that must survive a reload, so it stays
 * retained under the `bareMetal` family.
 */
export const BAREMETAL_COMMAND_LEAF = 'command'

/**
 * The stream leaves — the half of this root that must not be retained, and the
 * measurement the first pass at this family lacked.
 *
 * Read off the publishers' own `retain=` flags rather than assumed: both probes
 * publish `status` with `retain=True` and a retained Last Will
 * (`linux_desktop_monitor.py:287,331`, `spacenavigator_probe.py:535`), and
 * `mqtt_agent.py:199` publishes `config` retained — so `status` and `config`
 * are retained state and stay under `bareMetal`. `telemetry` carries no retain
 * flag anywhere (`linux_desktop_monitor.py:313`, `mqtt_agent.py:265`) because a
 * retained sample is a stale one, and `control` is ping/poll/zero, a command by
 * another name.
 *
 * T5 puts retain on the family, and one family cannot carry both classes; that
 * is why this is a third family rather than a wider first one.
 */
export const BAREMETAL_STREAM_LEAVES = ['telemetry', 'control'] as const
export type BareMetalStreamLeaf = (typeof BAREMETAL_STREAM_LEAVES)[number]

/**
 * The roots under `Gui/` whose leaves are SETTINGS rather than gestures — a
 * CLOSED set, for the reason `BAREMETAL_TARGETS` states above.
 *
 * `gui` is live-event because a widget publish is an event: somebody moved a
 * control and every other shell should see the move once. These six roots are
 * the half that disagrees, and the disagreement was MEASURED off the `retain:`
 * argument each publisher passes rather than assumed:
 *
 *   Mixer          `APK:OS/Mixer/desk/mixer-bus.js` :75 root, :106 `retain: true`
 *   Simulation     `APK:OS/Simulation/bims/bim-store.js` :19 root, :432 `retain: true`
 *   DrumKit        `APK:Softapps/SAMPLE and PLAY/libControl/App/mqttBus.js` :99,
 *   Sequencer      reached from `Pads/useSamplerState.js` :68,
 *   DrumSets       `Sequencer/useSeqState.js`, `Pads/useSamplerSets.js` :481 and
 *   SoundFavorites `SoundBrowser/useSoundBrowseState.js` :58
 *
 * `mqttBus.js` states the rule in its own words at the call-site — *"Retained,
 * because this is STATE and not an event: a tab opened after the move was made
 * must come up showing the move, not the default"* — which is the same sentence
 * `mixer-bus.js` writes as *"a setting is a retained leaf"*. Two publishers, one
 * argument, and until this family existed both of them contradicted the retain
 * class `gui` declares.
 *
 * `DrumSets` and `SoundFavorites` are whole-leaf roots with no tail at all
 * (`APK.audio/Gui/DrumSets`), which is why the path below a root is zero-or-more
 * and not one-or-more.
 *
 * WHAT MINTS A SEVENTH: a publish call-site naming a literal topic under `Gui/`
 * and passing `retain: true`. `.apk.scripts/check_retain_class.py` is the census
 * that finds one; it fails rather than warns, so a root added to a publisher and
 * not to this list stops the push. What it CANNOT see is a generic widget —
 * `OcaTable.jsx:683` publishes an empty array retained on any table topic it is
 * handed — because the topic there is a prop and not a literal. That is a known
 * hole and is named in the checker rather than papered over.
 */
export const GUI_STATE_ROOTS = [
  'DrumKit',
  'DrumSets',
  'Mixer',
  'Sequencer',
  'Simulation',
  'SoundFavorites',
] as const
export type GuiStateRoot = (typeof GUI_STATE_ROOTS)[number]

/**
 * The leaves under `Gui/` that name a CLAIM keyed by the client that made it —
 * a CLOSED set, and the retained half of the shell's own traffic.
 *
 * These arrived with the `ApkOs/` root, which is what the shell published under
 * until it was folded in here. That root was never declared anywhere: `ROOT`
 * above said `APK.audio` and meant it, `topic_grammar.py` refused every topic on
 * the second root, and `check.sh topicroots` held it at six families while the
 * ruling was deferred. The ruling is `Gui/`, and this enum is the half of it
 * that could not be a rename alone — `gui` is live-event and all three of these
 * publish `retain: true`, which is the T5 contradiction `check_retain_class.py`
 * reported the moment the topics moved onto a root it reads.
 *
 * Measured off the publishers, not assumed:
 *
 *   CheckIn   `APK:OS/DataBus/check-in/bus-check-in.js` :81 `{ retain: true }`
 *             — one seat per shell per display, `{display}/CheckIn/{clientId}`
 *   Presence  `APK:OS/Apps/Chat/room/chat-room.js` :68, :285 `retain: true`
 *             — who is in the room, `Chat/Presence/{seat}`
 *   SOS       `APK:OS/Apps/Chat/sos/raise-sos.js` :172 `retain: true`
 *             — `Chat/SOS/{caller}`, the call itself until it is over
 *
 * SOS IS NOT A SEAT and the name is a compromise worth saying out loud: a seat
 * is somebody present, an SOS is a standing call that outlives whoever raised
 * it. What puts all three in one family is the shape and the retain class, which
 * is what a family is for — the same argument `bareMetalStream` makes for
 * holding `telemetry` and `control` together.
 *
 * WHAT MINTS A FOURTH: a publish call-site under `Gui/` passing `retain: true`
 * on a topic whose last-but-one segment is a fixed word and whose last is an
 * identity. `.apk.scripts/check_retain_class.py` is the census that finds one.
 */
export const SHELL_SEAT_LEAVES = ['CheckIn', 'Presence', 'SOS'] as const
export type ShellSeatLeaf = (typeof SHELL_SEAT_LEAVES)[number]

/**
 * The four charsets above as SOURCE STRINGS, so a consumer that is not
 * TypeScript can hold itself to the same rule instead of transcribing it.
 * Read off the RegExp objects themselves — a literal copy here would be
 * exactly the drift this exists to prevent.
 *
 * `contracts/scripts/gen.ts` emits these into `generated/topic-grammar.json`;
 * `.apk.scripts/topic_grammar.py` is the first reader, and the two Python
 * builders under `.apk.scripts/` are why it exists (PLAN-188.01) — they must be
 * able to refuse an invalid panel on a machine with no node installed.
 */
export const CHARSETS = {
  segment: SEGMENT_RE.source,
  deviceId: DEVICE_ID_RE.source,
  address: ADDRESS_RE.source,
  capability: CAPABILITY_RE.source,
} as const

export class TopicError extends Error {
  constructor(what: string, value: string) {
    super(`invalid topic ${what}: ${JSON.stringify(value)}`)
    this.name = 'TopicError'
  }
}

export function assertSegment(what: string, value: string): string {
  if (!SEGMENT_RE.test(value)) throw new TopicError(what, value)
  return value
}

export function assertDeviceId(value: string): string {
  if (!DEVICE_ID_RE.test(value)) throw new TopicError('deviceId', value)
  return value
}

export function assertCapability(value: string): string {
  if (!CAPABILITY_RE.test(value)) throw new TopicError('capability', value)
  return value
}

export function isSegment(value: string): boolean {
  return SEGMENT_RE.test(value)
}

export function assertAddress(what: string, value: string): string {
  if (!ADDRESS_RE.test(value)) throw new TopicError(what, value)
  return value
}

export function isAddress(value: string): boolean {
  return ADDRESS_RE.test(value)
}

export function isDeviceId(value: string): boolean {
  return DEVICE_ID_RE.test(value)
}

export function isBareMetalTarget(value: string): value is BareMetalTarget {
  return (BAREMETAL_TARGETS as readonly string[]).includes(value)
}

export function isBareMetalStreamLeaf(value: string): value is BareMetalStreamLeaf {
  return (BAREMETAL_STREAM_LEAVES as readonly string[]).includes(value)
}

export function isGuiStateRoot(value: string): value is GuiStateRoot {
  return (GUI_STATE_ROOTS as readonly string[]).includes(value)
}

export function isShellSeatLeaf(value: string): value is ShellSeatLeaf {
  return (SHELL_SEAT_LEAVES as readonly string[]).includes(value)
}

export function isMidiChannel(value: string): value is MidiChannel {
  return (MIDI_CHANNELS as readonly string[]).includes(value)
}

export function isWebrtcSignalRole(value: string): value is WebrtcSignalRole {
  return (WEBRTC_SIGNAL_ROLES as readonly string[]).includes(value)
}
