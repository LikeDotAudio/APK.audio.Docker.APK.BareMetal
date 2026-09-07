// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
/**
 * The v40 namespace map (guidelines T7): every topic family the current
 * system emits, as a classifier + alias table, so bridges and the validate
 * CLI can *name* old traffic instead of failing on it. New code never builds
 * these; they retire per-agent (VISA in Phase 4, KOMAND in Phase 3).
 */

export type LegacyFamily =
  /** `APK.audio/System/Protocols/visa/Device/{type}/{model}/Dev{n}/{key}` — field-per-topic explosion (orchestrator main.rs:284) */
  | 'visaDeviceTree'
  /** `APK.audio/System/Protocols/midi/Device/{Input|Output}/Dev{n}/{key}` */
  | 'midiDeviceTree'
  /** `APK.audio/System/Protocols/komand/{pub|sub|ignore|monitor/in|monitor/out}` */
  | 'komandAgent'
  /** `APK.audio/System/Protocols/{proto}` — boot-time retained status string (mqtt.rs:80) */
  | 'protocolStatus'
  /** `APK.audio/System/Protocols/{proto}/config` — orchestrator-side config channel (mqtt.rs:90) */
  | 'protocolConfig'
  /** `APK.audio/System/Failover/WEB/Heartbeat/{guid}` — browser 1 Hz beat, no LWT (MqttProvider.jsx:77) */
  | 'failoverWebHeartbeat'
  /** `APK.audio/Protocol/{MidiIn|GuiOsc|AES70}/...` — the /ws SystemState side-bus; never on MQTT (guidelines finding #5) */
  | 'wsSideBus'

export interface LegacyParsed {
  kind: 'legacy'
  family: LegacyFamily
  /** family-specific detail — see per-family docs above */
  protocol?: string
  channel?: string
  guid?: string
  segments?: string[]
}

/** Where each v40 family lands in the v41 tree (Phase 1 §3.1 migration map). */
export const V40_ALIASES: Record<LegacyFamily, string> = {
  visaDeviceTree: 'APK.audio/Discovery/visa/{deviceId} (one DeviceRecord doc)',
  midiDeviceTree: 'APK.audio/Discovery/midi/{deviceId} (one DeviceRecord doc)',
  komandAgent: 'APK.audio/Komand/{cmd|monitor}/...',
  protocolStatus: 'APK.audio/System/Agents/{agent} (AgentHeartbeat doc)',
  protocolConfig: 'APK.audio/System/Config/{agent}',
  failoverWebHeartbeat: 'APK.audio/System/Agents/web-{guid} (AgentHeartbeat doc)',
  wsSideBus: 'APK.audio/{Discovery|Gui|System}/... per role (side-bus retires)',
}

/** Classify segments already known to start with `APK.audio`. Returns null when not legacy. */
export function classifyLegacy(segs: string[]): LegacyParsed | null {
  const [, s1, s2, s3, ...rest] = segs
  if (s1 === 'Protocol' && s2 !== undefined) {
    return { kind: 'legacy', family: 'wsSideBus', channel: s2, segments: [...(s3 !== undefined ? [s3] : []), ...rest] }
  }
  if (s1 !== 'System') return null
  if (s2 === 'Failover' && s3 === 'WEB' && rest[0] === 'Heartbeat' && rest.length === 2 && rest[1] !== undefined) {
    return { kind: 'legacy', family: 'failoverWebHeartbeat', guid: rest[1] }
  }
  if (s2 !== 'Protocols' || s3 === undefined) return null
  if (s3 === 'visa' && rest[0] === 'Device') {
    return { kind: 'legacy', family: 'visaDeviceTree', segments: rest.slice(1) }
  }
  if (s3 === 'midi' && rest[0] === 'Device') {
    return { kind: 'legacy', family: 'midiDeviceTree', segments: rest.slice(1) }
  }
  if (s3 === 'komand') {
    return { kind: 'legacy', family: 'komandAgent', channel: rest.join('/') }
  }
  if (rest.length === 0) return { kind: 'legacy', family: 'protocolStatus', protocol: s3 }
  if (rest.length === 1 && rest[0] === 'config') {
    return { kind: 'legacy', family: 'protocolConfig', protocol: s3 }
  }
  if (rest.length === 1 && rest[0] === 'status') {
    return { kind: 'legacy', family: 'protocolStatus', protocol: s3 }
  }
  return null
}
