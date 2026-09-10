// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
/**
 * Typed build + parse for the whole namespace (guidelines T2: no string
 * concatenation outside contracts). Builders throw `TopicError` on any
 * segment that violates the grammar; `parse` is a total function returning
 * a discriminated union — it classifies legacy traffic by name and returns
 * `{ kind: 'unknown' }` rather than guessing.
 */

import {
  BAREMETAL_COMMAND_LEAF,
  BAREMETAL_STREAM_LEAVES,
  BAREMETAL_TARGETS,
  GUI_ROOT,
  GUI_STATE_ROOTS,
  LOG_LEVELS,
  MIDI_CHANNELS,
  MONITOR_DIRS,
  ROOT,
  SHELL_SEAT_LEAVES,
  TopicError,
  WEBRTC_SIGNAL_ROLES,
  KOMAND_VERBS,
  assertAddress,
  assertCapability,
  assertDeviceId,
  assertSegment,
  isAddress,
  isBareMetalStreamLeaf,
  isBareMetalTarget,
  isDeviceId,
  isGuiStateRoot,
  isMidiChannel,
  isSegment,
  isShellSeatLeaf,
  isWebrtcSignalRole,
  type BareMetalStreamLeaf,
  type BareMetalTarget,
  type GuiStateRoot,
  type LogLevel,
  type MidiChannel,
  type ShellSeatLeaf,
  type MonitorDir,
  type KomandVerb,
  type WebrtcSignalRole,
} from './grammar.js'
import { guiPrefixFromPanelPath, guiSegmentsFromPanelPath } from './gui-path.js'
import { classifyLegacy, type LegacyParsed } from './legacy.js'

export type ParsedTopic =
  | { kind: 'webrtcSignal'; room: string; role: WebrtcSignalRole }
  | { kind: 'discovery'; protocol: string; deviceId: string }
  | { kind: 'gui'; segments: string[] }
  | { kind: 'guiState'; stateRoot: GuiStateRoot; path: string[] }
  | { kind: 'shellSeat'; path: string[]; leaf: ShellSeatLeaf; clientId: string }
  | { kind: 'komandCmd'; verb: KomandVerb; deviceClass: string; model: string }
  | { kind: 'komandState'; deviceClass: string; model: string; capability: string }
  | { kind: 'komandMonitor'; dir: MonitorDir }
  | { kind: 'komandClockArmed' }
  | { kind: 'midi'; device: string; channel: MidiChannel; control: string }
  | { kind: 'tests'; suite: string; path: string[] }
  | { kind: 'timeMark' }
  | { kind: 'agents'; agent: string }
  | { kind: 'config'; agent: string }
  | { kind: 'dataMigration'; source: string; key: string }
  | { kind: 'repositoryManager'; path: string[] }
  | { kind: 'capturePoint'; category: string; key: string; terminal: string }
  | { kind: 'capturePointSweep' }
  | { kind: 'capturePointPoke' }
  | { kind: 'capture'; captureKind: string; capture: string }
  | { kind: 'protocols'; proto: string; path: string[] }
  | { kind: 'protocolsScanLog'; proto: string }
  | { kind: 'bareMetal'; target: BareMetalTarget; path: string[] }
  | { kind: 'bareMetalCommand'; target: BareMetalTarget; path: string[] }
  | { kind: 'bareMetalStream'; target: BareMetalTarget; path: string[]; leaf: BareMetalStreamLeaf }
  | { kind: 'fileBrowser'; key: string }
  | { kind: 'agentCounters'; agent: string }
  | { kind: 'log'; source: string; level: LogLevel }
  | LegacyParsed
  | { kind: 'unknown'; raw: string }

/** Leaves under CapturePoints/ that name a stream, not a point. */
export const CAPTURE_POINT_RESERVED = ['Sweep', 'Poke'] as const

export const Topics = {
  /**
   * One half of a WebRTC signalling room. Both halves are built the same way
   * and differ only in the role, which is why the pair is a single builder
   * with a closed `role` rather than two.
   *
   * Declared ahead of a caller inside this package: the two Rust agents stand
   * on their own workspace and mint `ROOM_ROOT` themselves. Moving them onto
   * this builder means depending on `apkaudio-contracts`, which is a separate
   * decision — PLAN-451.01 holds it.
   */
  webrtc: {
    signal(args: { room: string; role: WebrtcSignalRole }): string {
      if (!isWebrtcSignalRole(args.role)) throw new TopicError('webrtc signal role', args.role)
      return `${ROOT}/Audio/WebRTC/${assertSegment('room', args.room)}/${args.role}`
    },
    roles: WEBRTC_SIGNAL_ROLES,
    /** Both halves of one room — what a monitor watching a call subscribes to. */
    wildcard(room?: string): string {
      return room === undefined
        ? `${ROOT}/Audio/WebRTC/#`
        : `${ROOT}/Audio/WebRTC/${assertSegment('room', room)}/+`
    },
  },

  discovery(args: { protocol: string; deviceId: string }): string {
    return `${ROOT}/Discovery/${assertSegment('protocol', args.protocol)}/${assertDeviceId(args.deviceId)}`
  },
  discoveryWildcard(protocol?: string): string {
    return protocol === undefined
      ? `${ROOT}/Discovery/#`
      : `${ROOT}/Discovery/${assertSegment('protocol', protocol)}/+`
  },

  gui: {
    ROOT: GUI_ROOT,
    wildcard(): string {
      return `${GUI_ROOT}/#`
    },
    /** Canonized topicMaker.jsx semantics — see gui-path.ts. */
    fromPanelPath: guiPrefixFromPanelPath,
    segmentsFromPanelPath: guiSegmentsFromPanelPath,
    /**
     * A retained SETTING under `Gui/`, minted from its own builder so the
     * retain class is reachable from the kind alone — the same reason
     * `bareMetal.command` exists rather than a `path` ending in `command`.
     *
     * `path` may be empty: `Gui/DrumSets` is a whole topic.
     */
    state(args: { stateRoot: GuiStateRoot; path: string[] }): string {
      if (!isGuiStateRoot(args.stateRoot)) throw new TopicError('gui state root', args.stateRoot)
      const segs = args.path.map((s) => assertSegment('path segment', s))
      return [GUI_ROOT, args.stateRoot, ...segs].join('/')
    },
    stateRoots: GUI_STATE_ROOTS,
    stateWildcard(stateRoot: GuiStateRoot): string {
      if (!isGuiStateRoot(stateRoot)) throw new TopicError('gui state root', stateRoot)
      return `${GUI_ROOT}/${stateRoot}/#`
    },
    /**
     * A retained CLAIM keyed by the client that made it — a display seat, a
     * chat roster seat, a standing SOS. Minted from its own builder for the
     * same reason `state` above is: the retain class has to be reachable from
     * the kind alone rather than inferred from where the path happens to end.
     *
     * `path` may be empty, which is what `Gui/Presence/{seat}` would be; the
     * shell's own three all carry one (`Chat`) or two (`Display/{slug}`).
     */
    seat(args: { path: string[]; leaf: ShellSeatLeaf; clientId: string }): string {
      if (!isShellSeatLeaf(args.leaf)) throw new TopicError('shell seat leaf', args.leaf)
      const segs = args.path.map((s) => assertSegment('path segment', s))
      return [GUI_ROOT, ...segs, args.leaf, assertSegment('clientId', args.clientId)].join('/')
    },
    seatLeaves: SHELL_SEAT_LEAVES,
  },

  komand: {
    cmd(args: { verb: KomandVerb; deviceClass: string; model: string }): string {
      if (!KOMAND_VERBS.includes(args.verb)) throw rangeError('verb', args.verb)
      return `${ROOT}/Komand/cmd/${args.verb}/${assertSegment('deviceClass', args.deviceClass)}/${assertSegment('model', args.model)}`
    },
    state(args: { deviceClass: string; model: string; capability: string }): string {
      return `${ROOT}/Komand/state/${assertSegment('deviceClass', args.deviceClass)}/${assertSegment('model', args.model)}/${assertCapability(args.capability)}`
    },
    monitor(dir: MonitorDir): string {
      if (!MONITOR_DIRS.includes(dir)) throw rangeError('monitor dir', dir)
      return `${ROOT}/Komand/monitor/${dir}`
    },
  },

  /**
   * One mapped MIDI event's topic. `Protocol-midi` is the only producer and
   * `mapper.rs` is the only call-site; before this builder existed it wrote
   * the topic with `format!` and could not refuse a channel outside 0..15 or
   * a control name carrying a `/`.
   *
   * `control` is OPEN on purpose — `cc{n}` and `note{n}` are minted by the
   * mapper and its fourth arm passes the driver's message type through
   * verbatim, so the leaf is whatever the driver called the message. It is
   * still held to the segment charset, which is the part that was missing.
   */
  midi: {
    ROOT: `${ROOT}/MIDI`,
    channels: MIDI_CHANNELS,
    /** `chN` for a raw MIDI channel number, refusing anything outside 0..15. */
    channel(n: number): MidiChannel {
      const leaf = `ch${n}`
      if (!isMidiChannel(leaf)) throw new TopicError('midi channel', String(n))
      return leaf
    },
    control(args: { device: string; channel: MidiChannel; control: string }): string {
      if (!isMidiChannel(args.channel)) throw new TopicError('midi channel', args.channel)
      return `${ROOT}/MIDI/${assertSegment('device', args.device)}/${args.channel}/${assertSegment('control', args.control)}`
    },
    wildcard(device?: string): string {
      return device === undefined
        ? `${ROOT}/MIDI/#`
        : `${ROOT}/MIDI/${assertSegment('device', device)}/#`
    },
  },

  /**
   * The bench's clock of record — the whole family, which is one exact topic.
   * A function rather than a constant so it reads like every other builder and
   * so the one spelling of the string lives here.
   */
  timeMark(): string {
    return `${ROOT}/Time/Mark`
  },

  /**
   * What KOMAND is doing, so a restart does not forget it — the whole family,
   * which is one exact topic. Retained, and cleared with a zero-length publish
   * when nothing is armed; see tree.ts for why the arm could not simply be
   * read back off the `gui` topic that set it.
   */
  komandClockArmed(): string {
    return `${ROOT}/Komand/Clock/Armed`
  },

  /**
   * Test-suite bus. Each `mod.rs` under APK:BareMetal/Core/TestOrchestrator owns one
   * `{suite}` via `topic_prefix()`; the panels under FrontEnd/Gui_Frames/2_Tests bind
   * to leaves below it. The suite name is NOT an enum here on purpose — a new
   * orchestrator module is the thing that mints one.
   */
  tests: {
    prefix(suite: string): string {
      return `${ROOT}/Tests/${assertSegment('suite', suite)}`
    },
    topic(args: { suite: string; path: string[] }): string {
      const segs = args.path.map((s) => assertSegment('path segment', s))
      return [Topics.tests.prefix(args.suite), ...segs].join('/')
    },
    wildcard(suite?: string): string {
      return suite === undefined ? `${ROOT}/Tests/#` : `${Topics.tests.prefix(suite)}/#`
    },
  },

  agents: {
    topic(agent: string): string {
      return `${ROOT}/System/Agents/${assertSegment('agent', agent)}`
    },
    wildcard(): string {
      return `${ROOT}/System/Agents/+`
    },
  },

  config(agent: string): string {
    return `${ROOT}/System/Config/${assertSegment('agent', agent)}`
  },

  /**
   * Importer bus: `APK.audio/System/DataMigration/{source}/{key}`. Producers are
   * the `*_importer.rs` modules under APK:Softapps/DataMigration (extracted out of
   * the Rust core by PLAN-603.01; `Core/Cargo.toml` still depends on them by path) plus the panel
   * widgets; the orchestrator subscribes `{source}` as a wildcard
   * (orchestrator/src/main.rs — `.../+/FilePath`), so the depth is fixed at two.
   */
  dataMigration: {
    topic(args: { source: string; key: string }): string {
      return `${ROOT}/System/DataMigration/${assertSegment('source', args.source)}/${assertSegment('key', args.key)}`
    },
    wildcard(): string {
      return `${ROOT}/System/DataMigration/#`
    },
  },

  /**
   * Repository editor bus: `APK.audio/System/RepositoryManager/{...path}`.
   * DECLARED, NOT YET SERVED — the panel under 3_Data_Migration/0_Repository
   * Manager publishes these, but no agent subscribes yet. It lives here so the
   * panel's topics are grammatical; retire or rename it when the backend lands.
   */
  repositoryManager: {
    topic(path: string[]): string {
      if (path.length === 0) throw new TopicError('repositoryManager path', '')
      return [`${ROOT}/System/RepositoryManager`, ...path.map((s) => assertSegment('path segment', s))].join('/')
    },
    wildcard(): string {
      return `${ROOT}/System/RepositoryManager/#`
    },
  },

  /**
   * A capture point's own identity. Sweep and Poke are the two named streams
   * about the *set* of points rather than about any one of them, so they are
   * exact leaves and are reserved: a category may not be called either, or a
   * point would be indistinguishable from the stream reporting on it.
   */
  capturePoints: {
    ROOT: `${ROOT}/System/CapturePoints`,
    point(args: { category: string; key: string; terminal: string }): string {
      const category = assertSegment('category', args.category)
      if (CAPTURE_POINT_RESERVED.includes(category as (typeof CAPTURE_POINT_RESERVED)[number])) {
        throw new TopicError('category', `${category} is a reserved capture-point leaf`)
      }
      return `${ROOT}/System/CapturePoints/${category}/${assertAddress('key', args.key)}/${assertAddress('terminal', args.terminal)}`
    },
    sweep(): string {
      return `${ROOT}/System/CapturePoints/Sweep`
    },
    poke(): string {
      return `${ROOT}/System/CapturePoints/Poke`
    },
    wildcard(): string {
      return `${ROOT}/System/CapturePoints/#`
    },
  },

  /** A taken capture, filed by kind. */
  captures: {
    ROOT: `${ROOT}/System/Captures`,
    topic(args: { kind: string; capture: string }): string {
      return `${ROOT}/System/Captures/${assertSegment('kind', args.kind)}/${assertSegment('capture', args.capture)}`
    },
    wildcard(): string {
      return `${ROOT}/System/Captures/#`
    },
  },

  /** A protocol agent's config/status tree. */
  protocols: {
    topic(args: { proto: string; path: string[] }): string {
      const head = `${ROOT}/System/Protocols/${assertSegment('proto', args.proto)}`
      return [head, ...args.path.map((x) => assertSegment('path segment', x))].join('/')
    },
    /**
     * The scan's narration leaf. Its own builder, so `live-event` is reachable
     * from the kind alone rather than by re-deriving it from a tail — the same
     * reason `bareMetal.command()` exists beside `bareMetal.topic()`.
     */
    scanLog(args: { proto: string }): string {
      return `${ROOT}/System/Protocols/${assertSegment('proto', args.proto)}/Scan/Log`
    },
    wildcard(): string {
      return `${ROOT}/System/Protocols/#`
    },
  },

  /**
   * The bench's own hardware. `target` is a closed enum; the tail below it
   * belongs to the target, because the six targets do not agree on their depth
   * — see the `bareMetal` family in tree.ts.
   *
   * `command`, `telemetry` and `control` are REFUSED as the last segment of
   * `topic()` and minted by `command()` and `stream()` instead, so the retain
   * class a caller gets is never a function of what it happened to put in the
   * last position.
   */
  bareMetal: {
    ROOT: `${ROOT}/System/BareMetal`,
    targets: BAREMETAL_TARGETS,
    streamLeaves: BAREMETAL_STREAM_LEAVES,
    topic(args: { target: BareMetalTarget; path: string[] }): string {
      const last = args.path.at(-1)
      if (last === BAREMETAL_COMMAND_LEAF) {
        throw new TopicError('bareMetal path', `${BAREMETAL_COMMAND_LEAF} is a live-event leaf - use bareMetal.command`)
      }
      if (last !== undefined && isBareMetalStreamLeaf(last)) {
        throw new TopicError('bareMetal path', `${last} is a live-event leaf - use bareMetal.stream`)
      }
      return bareMetalHead(args.target, args.path)
    },
    command(args: { target: BareMetalTarget; path: string[] }): string {
      return [bareMetalHead(args.target, args.path), BAREMETAL_COMMAND_LEAF].join('/')
    },
    stream(args: { target: BareMetalTarget; path: string[]; leaf: BareMetalStreamLeaf }): string {
      if (!isBareMetalStreamLeaf(args.leaf)) throw new TopicError('bareMetal stream leaf', args.leaf)
      return [bareMetalHead(args.target, args.path), args.leaf].join('/')
    },
    wildcard(target?: BareMetalTarget): string {
      if (target === undefined) return `${ROOT}/System/BareMetal/#`
      if (!isBareMetalTarget(target)) throw new TopicError('bareMetal target', target)
      return `${ROOT}/System/BareMetal/${target}/#`
    },
  },

  /** The Folder Navigator's selected path / trigger. */
  fileBrowser(key: string): string {
    return `${ROOT}/System/FileBrowser/${assertSegment('key', key)}`
  },

  log(args: { source: string; level: LogLevel }): string {
    if (!LOG_LEVELS.includes(args.level)) throw rangeError('log level', args.level)
    return `${ROOT}/System/Log/${assertSegment('source', args.source)}/${args.level}`
  },

  parse(raw: string): ParsedTopic {
    const segs = raw.split('/')
    const unknown = { kind: 'unknown', raw } as const
    if (segs[0] !== ROOT || segs.some((s) => s === '')) return unknown

    const legacy = classifyLegacy(segs)
    if (legacy) return legacy

    const [, s1, s2, s3, s4, s5, ...over] = segs
    switch (s1) {
      case 'Audio':
        if (s2 === 'WebRTC' && s3 !== undefined && s4 !== undefined && s5 === undefined
            && isSegment(s3) && isWebrtcSignalRole(s4)) {
          return { kind: 'webrtcSignal', room: s3, role: s4 }
        }
        return unknown
      case 'MIDI':
        if (s2 !== undefined && s3 !== undefined && s4 !== undefined && s5 === undefined
            && isSegment(s2) && isMidiChannel(s3) && isSegment(s4)) {
          return { kind: 'midi', device: s2, channel: s3, control: s4 }
        }
        return unknown
      case 'Discovery':
        if (s2 !== undefined && s3 !== undefined && s4 === undefined && isSegment(s2) && isDeviceId(s3)) {
          return { kind: 'discovery', protocol: s2, deviceId: s3 }
        }
        return unknown
      case 'Gui': {
        // The shell's retained seats are tested FIRST, then the retained state
        // roots, then the general form — so a claim keyed by a client can never
        // be read as a gesture. The arm order match-rules.ts pins.
        const tail = segs.slice(2)
        const leaf = tail.at(-2)
        const clientId = tail.at(-1)
        if (
          tail.length >= 2 && leaf !== undefined && clientId !== undefined &&
          isShellSeatLeaf(leaf) && isSegment(clientId) &&
          tail.slice(0, -2).every(isSegment)
        ) {
          return { kind: 'shellSeat', path: tail.slice(0, -2), leaf, clientId }
        }
        if (s2 !== undefined && isGuiStateRoot(s2)) {
          return { kind: 'guiState', stateRoot: s2, path: segs.slice(3) }
        }
        return { kind: 'gui', segments: tail }
      }
      case 'Komand':
        if (s2 === 'monitor' && s3 !== undefined && s4 === undefined && isMonitorDir(s3)) {
          return { kind: 'komandMonitor', dir: s3 }
        }
        if (s2 === 'cmd' && s3 !== undefined && s4 !== undefined && s5 !== undefined && over.length === 0 && isKomandVerb(s3) && isSegment(s4) && isSegment(s5)) {
          return { kind: 'komandCmd', verb: s3, deviceClass: s4, model: s5 }
        }
        if (s2 === 'state' && s3 !== undefined && s4 !== undefined && s5 !== undefined && over.length === 0 && isSegment(s3) && isSegment(s4)) {
          return { kind: 'komandState', deviceClass: s3, model: s4, capability: s5 }
        }
        // The exact leaf, and nothing under it: `Komand/Clock` alone, or
        // anything below `Armed`, is a topic nobody declared and says so.
        if (s2 === 'Clock' && s3 === 'Armed' && s4 === undefined) {
          return { kind: 'komandClockArmed' }
        }
        return unknown
      case 'Tests':
        // `APK.audio/Tests/{suite}` alone is the orchestrator's prefix and parses
        // with an empty path; everything below it is suite-private structure.
        if (s2 !== undefined && isSegment(s2) && segs.slice(3).every(isSegment)) {
          return { kind: 'tests', suite: s2, path: segs.slice(3) }
        }
        return unknown
      case 'Time':
        // The whole family, and an exact leaf: `Time/Mark` alone. Anything else
        // under `Time/` is a topic nobody declared, and says so.
        if (s2 === 'Mark' && s3 === undefined) return { kind: 'timeMark' }
        return unknown
      case 'System':
        if (s2 === 'Agents' && s3 !== undefined && s4 === undefined && isSegment(s3)) {
          return { kind: 'agents', agent: s3 }
        }
        if (s2 === 'Config' && s3 !== undefined && s4 === undefined && isSegment(s3)) {
          return { kind: 'config', agent: s3 }
        }
        if (s2 === 'Log' && s3 !== undefined && s4 !== undefined && s5 === undefined && isSegment(s3) && isLogLevel(s4)) {
          return { kind: 'log', source: s3, level: s4 }
        }
        if (s2 === 'DataMigration' && s3 !== undefined && s4 !== undefined && s5 === undefined && isSegment(s3) && isSegment(s4)) {
          return { kind: 'dataMigration', source: s3, key: s4 }
        }
        if (s2 === 'RepositoryManager' && s3 !== undefined && isSegment(s3) && segs.slice(4).every(isSegment)) {
          return { kind: 'repositoryManager', path: segs.slice(3) }
        }
        // Exact leaves BEFORE the three-segment point form, so a stream can
        // never be read as a point and a point can never shadow a stream.
        if (s2 === 'CapturePoints' && s3 === 'Sweep' && s4 === undefined) {
          return { kind: 'capturePointSweep' }
        }
        if (s2 === 'CapturePoints' && s3 === 'Poke' && s4 === undefined) {
          return { kind: 'capturePointPoke' }
        }
        if (
          s2 === 'CapturePoints' && s3 !== undefined && s4 !== undefined && s5 !== undefined &&
          over.length === 0 && isSegment(s3) && isAddress(s4) && isAddress(s5)
        ) {
          return { kind: 'capturePoint', category: s3, key: s4, terminal: s5 }
        }
        if (s2 === 'Captures' && s3 !== undefined && s4 !== undefined && s5 === undefined && isSegment(s3) && isSegment(s4)) {
          return { kind: 'capture', captureKind: s3, capture: s4 }
        }
        if (s2 === 'FileBrowser' && s3 !== undefined && s4 === undefined && isSegment(s3)) {
          return { kind: 'fileBrowser', key: s3 }
        }
        // The builder and the schema live in agent-counters.ts, beside the
        // payload they describe; the parse arm belongs here, with every other
        // family's, or `System/Counters/{agent}` reads back as `unknown` — a
        // declared family its own parser could not name.
        if (s2 === 'Counters' && s3 !== undefined && s4 === undefined && isSegment(s3)) {
          return { kind: 'agentCounters', agent: s3 }
        }
        // Reached only for what `classifyLegacy` declined above: it runs first
        // and owns the v40 shapes on this same root — `{proto}` bare,
        // `{proto}/status`, `{proto}/config`, and the `visa|midi/Device/...`
        // and `komand/...` trees. The vector file pins both halves of the split.
        // The live-event leaf BEFORE the general retained form, so a scan's
        // narration can never be read as the scan's state. `Scan/State` beside
        // it stays `protocols` and stays retained, which is the whole point of
        // splitting on the leaf rather than widening the family's retain class.
        if (s2 === 'Protocols' && s3 !== undefined && isSegment(s3)
            && s4 === 'Scan' && s5 === 'Log' && over.length === 0) {
          return { kind: 'protocolsScanLog', proto: s3 }
        }
        if (s2 === 'Protocols' && s3 !== undefined && isSegment(s3) && segs.slice(4).every(isSegment)) {
          return { kind: 'protocols', proto: s3, path: segs.slice(4) }
        }
        // The two live-event leaves are tested BEFORE the general retained
        // form, so a one-shot or a sample can never be read as retained state.
        // Same ordering rule, and the same reason, as the CapturePoints exact
        // leaves above. Tail segments are addresses: `{host}` may be an FQDN.
        if (s2 === 'BareMetal' && s3 !== undefined && isBareMetalTarget(s3)) {
          const tail = segs.slice(4)
          if (!tail.every(isAddress)) return unknown
          const last = tail.at(-1)
          if (last === BAREMETAL_COMMAND_LEAF) {
            return { kind: 'bareMetalCommand', target: s3, path: tail.slice(0, -1) }
          }
          if (last !== undefined && isBareMetalStreamLeaf(last)) {
            return { kind: 'bareMetalStream', target: s3, path: tail.slice(0, -1), leaf: last }
          }
          return { kind: 'bareMetal', target: s3, path: tail }
        }
        return unknown
      default:
        return unknown
    }
  },

  isLegacy(raw: string): boolean {
    return Topics.parse(raw).kind === 'legacy'
  },
} as const

/** `System/BareMetal/{target}` plus a validated tail, shared by all three builders. */
function bareMetalHead(target: BareMetalTarget, path: string[]): string {
  if (!isBareMetalTarget(target)) throw new TopicError('bareMetal target', target)
  return [`${ROOT}/System/BareMetal/${target}`, ...path.map((x) => assertAddress('path segment', x))].join('/')
}

function rangeError(what: string, value: string): Error {
  return new TopicError(what, value)
}

function isKomandVerb(s: string): s is KomandVerb {
  return (KOMAND_VERBS as readonly string[]).includes(s)
}
function isMonitorDir(s: string): s is MonitorDir {
  return (MONITOR_DIRS as readonly string[]).includes(s)
}
function isLogLevel(s: string): s is LogLevel {
  return (LOG_LEVELS as readonly string[]).includes(s)
}
