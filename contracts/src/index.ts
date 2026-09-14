// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
/**
 * @apkaudio/contracts — the single source of truth for every cross-boundary
 * shape in APK.audio: topic grammar, DeviceRecord, AgentHeartbeat, the GUI
 * envelope, layout JSON, and the KOMAND contracts.
 *
 * This file is the ONLY public surface of the package (Phase 1 §1.2).
 *
 * Rollout (Documents/Strategies/Phase 1.md §7):
 *   step 2 — topics/ (grammar + legacy map + vectors)          ← YOU ARE HERE
 *   step 3 — heartbeat.ts, device-record.ts
 *   step 4 — layout/, komand/ (incl. the komand_handler runtime message)
 *   step 5 — validate CLI ratchet
 *   step 6 — Rust adoption seed
 */

export const CONTRACTS_VERSION = '0.1.0' as const

export {
  AgentHeartbeatSchema,
  AgentStatusSchema,
  LegacyFailoverHeartbeatV0Schema,
  heartbeatLwt,
  type AgentHeartbeat,
  type AgentStatus,
  type LegacyFailoverHeartbeatV0,
} from './heartbeat.js'
export {
  ONLINE_NOW,
  ONLINE_SINCE_KEY,
  isOnlineNow,
  renderUptime,
  uptimeSecs,
} from './presence.js'
export {
  DeviceExtraSchema,
  DeviceRecordSchema,
  DeviceStatusSchema,
  LegacyVisaRecordV0Schema,
  mapV40VisaRecord,
  type DeviceExtra,
  type DeviceRecord,
  type DeviceStatus,
  type LegacyVisaRecordV0,
} from './device-record.js'
export {
  ABSOLUTE_UNITS,
  ControlErrorSchema,
  presentControl,
  ControlValueSchema,
  LegacyControlValueV0Schema,
  UNIT_FAMILIES,
  controlIdentity,
  convertUnit,
  mapLegacyControlValue,
  unitFamily,
  type ControlError,
  type ControlDisplay,
  type ControlPresentation,
  type ControlValue,
  type LegacyControlValueV0,
  type UnitFamilyName,
} from './control-value.js'
export {
  BAREMETAL_TELEMETRY_COLUMNS,
  BareMetalTelemetryRowSchema,
  BareMetalTelemetrySchema,
  type BareMetalTelemetry,
  type BareMetalTelemetryRow,
} from './baremetal-telemetry.js'
export { deviceIdFor, fnv1a64, type DeviceIdentitySource } from './identity.js'
export { fromUnixSeconds } from './time.js'
export { TimeMarkSchema, disciplineOffsetMs, type TimeMark } from './time-mark.js'
export {
  SCAN_LOG_LEVELS,
  ScanLogLineSchema,
  isScanLogLevel,
  type ScanLogLevel,
  type ScanLogLine,
} from './scan-log-line.js'
export { ACCENT, ACCENT_HOVER, ACCENT_TINT, ON_ACCENT } from './tokens.js'

export {
  CONTAINER_TYPES,
  EXACT_LEAF_TYPES,
  LEAF_SUBSTRINGS,
  LEGACY_WIDGET_TYPES,
  classifyWidgetType,
  type ContainerType,
  type WidgetTypeClass,
} from './layout/widget-types.js'
export { KNOWN_CONVERTERS, KomandBindingSchema, lintKomandBinding, type KomandBinding } from './layout/komand-binding.js'
export { isStrictValid, validateLayoutDocument, type LayoutIssue, type LayoutIssueLevel } from './layout/node.js'
export { findOrderCollisions, parseFolderName, type FolderCollision, type ParsedFolderName } from './layout/folder-grammar.js'
export {
  KomandHandlerWireSchema,
  KomandIncomingMessageSchema,
  type KomandHandlerWire,
  type KomandIncomingMessage,
} from './komand/verbs.js'

export {
  AgentCountersSchema,
  countersTopic,
  countersWildcard,
  ratesBetween,
  type AgentCounters,
} from './agent-counters.js'
export { Topics, type ParsedTopic } from './topics/builders.js'
export {
  BAREMETAL_COMMAND_LEAF,
  BAREMETAL_STREAM_LEAVES,
  BAREMETAL_TARGETS,
  GUI_ROOT,
  LOG_LEVELS,
  MONITOR_DIRS,
  ROOT,
  TopicError,
  KOMAND_VERBS,
  MIDI_CHANNELS,
  WEBRTC_SIGNAL_ROLES,
  isBareMetalStreamLeaf,
  isBareMetalTarget,
  isMidiChannel,
  isWebrtcSignalRole,
  type BareMetalStreamLeaf,
  type BareMetalTarget,
  type LogLevel,
  type MidiChannel,
  type MonitorDir,
  type KomandVerb,
  type WebrtcSignalRole,
} from './topics/grammar.js'
export { guiPrefixFromPanelPath, guiSegmentsFromPanelPath } from './topics/gui-path.js'
export {
  PUBLIC_EGRESS_ALLOWLIST,
  judgeEgress,
  mayLeaveBuilding,
  type EgressSeverity,
  type EgressVerdict,
} from './topics/egress.js'
export { V40_ALIASES, type LegacyFamily, type LegacyParsed } from './topics/legacy.js'
export { TOPIC_FAMILIES, retainClassOf, type FamilyKind, type RetainClass, type TopicFamily } from './topics/tree.js'
