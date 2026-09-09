// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
/**
 * `Topics.parse`'s arm order, as DATA — one ordered table a non-TypeScript
 * reader can execute.
 *
 * WHY THIS EXISTS. Two Python builders under `.apk.scripts/` write panels whose
 * `topic` field must be admitted by this grammar, and until PLAN-188.01 neither
 * could refuse to write one that was not. The grammar is TypeScript and the
 * builders must keep working on a machine with only Python on it, so the
 * dependency runs data-ward: `scripts/gen.ts` emits this table plus
 * `grammar.ts`'s CHARSETS into `generated/topic-grammar.json`, and
 * `.apk.scripts/topic_grammar.py` executes it.
 *
 * WHAT KEEPS IT HONEST. This table is a second expression of the same grammar
 * and would drift silently if nothing compared the two. Two things do:
 *
 *   - `vectors/topics.json`'s `parse` array is the shared corpus, already
 *     consumed by `topics.test.ts` and by the Rust tests. Python is the third
 *     consumer: `check.sh topicgrammar` runs every vector through the emitted
 *     table and fails on any disagreement about the kind. A change to
 *     `builders.ts` that is not made here shows up as a vector Python gets
 *     wrong.
 *   - `pnpm gen:check` fails when the emitted JSON is stale, so the table
 *     cannot be edited without the artefact moving with it.
 *
 * ORDER IS SIGNIFICANT and is the order `Topics.parse` tests its arms in:
 * legacy first (it owns the v40 shapes on this same root), then exact leaves
 * before the general forms they would otherwise be shadowed by. Reordering
 * this list changes what topics mean.
 *
 * SEGMENT MATCHERS
 *   { lit }             one segment, matched literally
 *   { rule, name }      one segment satisfying a CHARSETS rule, or `any`
 *   { oneOf, name }     one segment drawn from a closed vocabulary
 *   { rest, name }      zero or more segments, each satisfying `rest`
 * A `rest` may be followed by fixed matchers; the executor anchors the fixed
 * head from the left and the fixed tail from the right, and `rest` takes the
 * middle. At most one `rest` per rule.
 */

export type SegMatcher =
  | { lit: string }
  | { rule: 'segment' | 'deviceId' | 'address' | 'capability' | 'any'; name: string }
  | { oneOf: 'komandVerb' | 'monitorDir' | 'logLevel' | 'bareMetalTarget' | 'bareMetalStreamLeaf' | 'guiStateRoot' | 'webrtcSignalRole' | 'midiChannel'; name: string }
  | { rest: 'segment' | 'address' | 'any'; name: string }

export interface MatchRule {
  /** the `kind` `Topics.parse` returns for a topic this rule admits */
  kind: string
  /** set only on the legacy arms, mirroring `LegacyParsed.family` */
  family?: string
  segs: SegMatcher[]
}

export const MATCH_RULES: readonly MatchRule[] = [
  // ── classifyLegacy runs FIRST and owns the v40 shapes on this root ────────
  { kind: 'legacy', family: 'wsSideBus', segs: [{ lit: 'Protocol' }, { rule: 'any', name: 'channel' }, { rest: 'any', name: 'segments' }] },
  { kind: 'legacy', family: 'failoverWebHeartbeat', segs: [{ lit: 'System' }, { lit: 'Failover' }, { lit: 'WEB' }, { lit: 'Heartbeat' }, { rule: 'any', name: 'guid' }] },
  { kind: 'legacy', family: 'visaDeviceTree', segs: [{ lit: 'System' }, { lit: 'Protocols' }, { lit: 'visa' }, { lit: 'Device' }, { rest: 'any', name: 'segments' }] },
  { kind: 'legacy', family: 'midiDeviceTree', segs: [{ lit: 'System' }, { lit: 'Protocols' }, { lit: 'midi' }, { lit: 'Device' }, { rest: 'any', name: 'segments' }] },
  { kind: 'legacy', family: 'komandAgent', segs: [{ lit: 'System' }, { lit: 'Protocols' }, { lit: 'komand' }, { rest: 'any', name: 'channel' }] },
  // The bare proto and its two leaves, before `protocols` claims the same root.
  { kind: 'legacy', family: 'protocolStatus', segs: [{ lit: 'System' }, { lit: 'Protocols' }, { rule: 'any', name: 'protocol' }] },
  { kind: 'legacy', family: 'protocolConfig', segs: [{ lit: 'System' }, { lit: 'Protocols' }, { rule: 'any', name: 'protocol' }, { lit: 'config' }] },
  { kind: 'legacy', family: 'protocolStatus', segs: [{ lit: 'System' }, { lit: 'Protocols' }, { rule: 'any', name: 'protocol' }, { lit: 'status' }] },

  // ── v41 ───────────────────────────────────────────────────────────────────
  // Its own top-level segment, so nothing above or below it can shadow it and
  // its position here is documentation order rather than precedence.
  { kind: 'webrtcSignal', segs: [{ lit: 'Audio' }, { lit: 'WebRTC' }, { rule: 'segment', name: 'room' }, { oneOf: 'webrtcSignalRole', name: 'role' }] },
  { kind: 'discovery', segs: [{ lit: 'Discovery' }, { rule: 'segment', name: 'protocol' }, { rule: 'deviceId', name: 'deviceId' }] },
  // The shell's retained seats BEFORE everything else under Gui, so a claim
  // keyed by client can never be read as a gesture. Three `lit` rules rather
  // than a `oneOf`, following capturePointSweep/capturePointPoke: the closed set
  // is documented as SHELL_SEAT_LEAVES in grammar.ts and spelled out here, which
  // keeps the executors free of a fourth vocabulary to resolve.
  { kind: 'shellSeat', segs: [{ lit: 'Gui' }, { rest: 'segment', name: 'path' }, { lit: 'CheckIn' }, { rule: 'segment', name: 'clientId' }] },
  { kind: 'shellSeat', segs: [{ lit: 'Gui' }, { rest: 'segment', name: 'path' }, { lit: 'Presence' }, { rule: 'segment', name: 'clientId' }] },
  { kind: 'shellSeat', segs: [{ lit: 'Gui' }, { rest: 'segment', name: 'path' }, { lit: 'SOS' }, { rule: 'segment', name: 'clientId' }] },
  // The retained roots BEFORE the general form, so a setting can never be read
  // as a gesture. Same ordering rule, and the same reason, as the CapturePoints
  // exact leaves and the two BareMetal live-event leaves below.
  { kind: 'guiState', segs: [{ lit: 'Gui' }, { oneOf: 'guiStateRoot', name: 'stateRoot' }, { rest: 'any', name: 'path' }] },
  // Anything else under Gui parses as gui, including the bare root with no tail.
  { kind: 'gui', segs: [{ lit: 'Gui' }, { rest: 'any', name: 'segments' }] },
  { kind: 'komandMonitor', segs: [{ lit: 'Komand' }, { lit: 'monitor' }, { oneOf: 'monitorDir', name: 'dir' }] },
  { kind: 'komandCmd', segs: [{ lit: 'Komand' }, { lit: 'cmd' }, { oneOf: 'komandVerb', name: 'verb' }, { rule: 'segment', name: 'deviceClass' }, { rule: 'segment', name: 'model' }] },
  { kind: 'komandState', segs: [{ lit: 'Komand' }, { lit: 'state' }, { rule: 'segment', name: 'deviceClass' }, { rule: 'segment', name: 'model' }, { rule: 'any', name: 'capability' }] },
  { kind: 'komandClockArmed', segs: [{ lit: 'Komand' }, { lit: 'Clock' }, { lit: 'Armed' }] },
  // Its own top-level segment, like webrtcSignal above: nothing here can shadow
  // it and nothing it can shadow, so its position is documentation order.
  { kind: 'midi', segs: [{ lit: 'MIDI' }, { rule: 'segment', name: 'device' }, { oneOf: 'midiChannel', name: 'channel' }, { rule: 'segment', name: 'control' }] },
  { kind: 'tests', segs: [{ lit: 'Tests' }, { rule: 'segment', name: 'suite' }, { rest: 'segment', name: 'path' }] },
  // An exact leaf and the whole family — `Time/Mark` has no variable segment
  // and no sibling. Two `lit` matchers rather than a `{...path}`, the shape
  // capturePointSweep uses and for the same reason.
  { kind: 'timeMark', segs: [{ lit: 'Time' }, { lit: 'Mark' }] },
  { kind: 'agents', segs: [{ lit: 'System' }, { lit: 'Agents' }, { rule: 'segment', name: 'agent' }] },
  { kind: 'config', segs: [{ lit: 'System' }, { lit: 'Config' }, { rule: 'segment', name: 'agent' }] },
  { kind: 'log', segs: [{ lit: 'System' }, { lit: 'Log' }, { rule: 'segment', name: 'source' }, { oneOf: 'logLevel', name: 'level' }] },
  { kind: 'dataMigration', segs: [{ lit: 'System' }, { lit: 'DataMigration' }, { rule: 'segment', name: 'source' }, { rule: 'segment', name: 'key' }] },
  { kind: 'repositoryManager', segs: [{ lit: 'System' }, { lit: 'RepositoryManager' }, { rule: 'segment', name: 'head' }, { rest: 'segment', name: 'path' }] },
  // Exact leaves BEFORE the three-segment point form, so a sweep can never be
  // read as a point and a point can never shadow a sweep.
  { kind: 'capturePointSweep', segs: [{ lit: 'System' }, { lit: 'CapturePoints' }, { lit: 'Sweep' }] },
  { kind: 'capturePointPoke', segs: [{ lit: 'System' }, { lit: 'CapturePoints' }, { lit: 'Poke' }] },
  { kind: 'capturePoint', segs: [{ lit: 'System' }, { lit: 'CapturePoints' }, { rule: 'segment', name: 'category' }, { rule: 'address', name: 'key' }, { rule: 'address', name: 'terminal' }] },
  { kind: 'capture', segs: [{ lit: 'System' }, { lit: 'Captures' }, { rule: 'segment', name: 'captureKind' }, { rule: 'segment', name: 'capture' }] },
  { kind: 'fileBrowser', segs: [{ lit: 'System' }, { lit: 'FileBrowser' }, { rule: 'segment', name: 'key' }] },
  { kind: 'agentCounters', segs: [{ lit: 'System' }, { lit: 'Counters' }, { rule: 'segment', name: 'agent' }] },
  { kind: 'missions', segs: [{ lit: 'System' }, { lit: 'Missions' }, { rest: 'any', name: 'path' }] },
  { kind: 'shells', segs: [{ lit: 'System' }, { lit: 'Shells' }, { rest: 'any', name: 'path' }] },
  { kind: 'vendors', segs: [{ lit: 'System' }, { lit: 'Vendors' }, { rest: 'any', name: 'path' }] },
  // The live-event leaf BEFORE the general retained form, so a scan's
  // narration can never be read as the scan's state. Two `lit` matchers rather
  // than a vocabulary, following capturePointSweep/capturePointPoke: the leaf
  // is one exact pair of segments and a closed set of one is a vocabulary
  // nobody else has to resolve.
  { kind: 'protocolsScanLog', segs: [{ lit: 'System' }, { lit: 'Protocols' }, { rule: 'segment', name: 'proto' }, { lit: 'Scan' }, { lit: 'Log' }] },
  // Reached only for what the legacy arms above declined.
  { kind: 'protocols', segs: [{ lit: 'System' }, { lit: 'Protocols' }, { rule: 'segment', name: 'proto' }, { rest: 'segment', name: 'path' }] },
  // The two live-event leaves before the general retained form, so a one-shot
  // or a sample can never be read as retained state. Tails are ADDRESSES: a
  // `{host}` segment may be an FQDN.
  { kind: 'bareMetalCommand', segs: [{ lit: 'System' }, { lit: 'BareMetal' }, { oneOf: 'bareMetalTarget', name: 'target' }, { rest: 'address', name: 'path' }, { lit: 'command' }] },
  { kind: 'bareMetalStream', segs: [{ lit: 'System' }, { lit: 'BareMetal' }, { oneOf: 'bareMetalTarget', name: 'target' }, { rest: 'address', name: 'path' }, { oneOf: 'bareMetalStreamLeaf', name: 'leaf' }] },
  { kind: 'bareMetal', segs: [{ lit: 'System' }, { lit: 'BareMetal' }, { oneOf: 'bareMetalTarget', name: 'target' }, { rest: 'address', name: 'path' }] },
] as const
