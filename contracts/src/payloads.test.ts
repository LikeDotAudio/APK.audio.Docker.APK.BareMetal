// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
/**
 * Payload-vector suite (step 3a/3e). Cases live in vectors/payloads/ and
 * vectors/identity.json — shared with contracts/rust. Add cases THERE.
 */
import { readFileSync, readdirSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

import { describe, expect, it } from 'vitest'
import type { z } from 'zod'

import {
  DeviceRecordSchema,
  LegacyVisaRecordV0Schema,
  mapV40VisaRecord,
} from './device-record.js'
import {
  ControlErrorSchema,
  presentControl,
  ControlValueSchema,
  LegacyControlValueV0Schema,
  controlIdentity,
  convertUnit,
  mapLegacyControlValue,
} from './control-value.js'
import { AgentCountersSchema } from './agent-counters.js'
import {
  BAREMETAL_TELEMETRY_COLUMNS,
  BareMetalTelemetrySchema,
} from './baremetal-telemetry.js'
import { AgentHeartbeatSchema, LegacyFailoverHeartbeatV0Schema } from './heartbeat.js'
import { deviceIdFor, fnv1a64 } from './identity.js'
import { TOPIC_FAMILIES } from './topics/tree.js'
import { fromUnixSeconds, timeOfDayHz, timeOfDayMicroHz } from './time.js'
import { TimeMarkSchema, disciplineOffsetMs } from './time-mark.js'
import { SCAN_LOG_LEVELS, ScanLogLineSchema, isScanLogLevel } from './scan-log-line.js'
import { LOG_LEVELS } from './topics/grammar.js'

const VECTORS_DIR = join(dirname(fileURLToPath(import.meta.url)), '../vectors')

function docsIn(rel: string): Array<{ name: string; doc: unknown }> {
  const dir = join(VECTORS_DIR, 'payloads', rel)
  return readdirSync(dir)
    .filter((f) => f.endsWith('.json'))
    .map((f) => ({ name: `${rel}/${f}`, doc: JSON.parse(readFileSync(join(dir, f), 'utf8')) }))
}

/**
 * `legacy` is optional: a contract written after the wild-west era has no v0
 * to name, and a missing `legacy-v0/` directory is that fact rather than a
 * gap. Passing a schema and having no vectors for it would be the gap.
 */
function suite(schemaName: string, v1: z.ZodType, legacy?: z.ZodType) {
  describe(`${schemaName} payload vectors`, () => {
    it.each(docsIn(`${schemaName}/valid`))('valid: $name', ({ doc }) => {
      expect(v1.safeParse(doc).success).toBe(true)
    })
    it.each(docsIn(`${schemaName}/invalid`))('invalid: $name', ({ doc }) => {
      expect(v1.safeParse(doc).success).toBe(false)
    })
    if (!legacy) return
    it.each(docsIn(`${schemaName}/legacy-v0`))('legacy v0 named, not v1: $name', ({ doc }) => {
      expect(legacy.safeParse(doc).success).toBe(true)
      expect(v1.safeParse(doc).success).toBe(false)
    })
  })
}

suite('AgentHeartbeat', AgentHeartbeatSchema, LegacyFailoverHeartbeatV0Schema)
suite('DeviceRecord', DeviceRecordSchema, LegacyVisaRecordV0Schema)
suite('ControlValue', ControlValueSchema, LegacyControlValueV0Schema)
suite('AgentCounters', AgentCountersSchema)
suite('BareMetalTelemetry', BareMetalTelemetrySchema)
suite('TimeMark', TimeMarkSchema)
suite('ScanLogLine', ScanLogLineSchema)

describe('BareMetalTelemetry columns', () => {
  /**
   * The manifests are where this shape came from, so the manifests are what it
   * is held to. 263 `OcaTable` blocks under `APK:BareMetal/` declare these six
   * `headers` and nothing else; a column added to the schema without a
   * publisher, or a manifest column the schema cannot carry, is the drift that
   * made typing them worth doing.
   */
  it('is the six columns the bare-metal manifests declare, in their order', () => {
    expect([...BAREMETAL_TELEMETRY_COLUMNS]).toEqual([
      'node',
      'key',
      'value',
      'unit',
      'quality',
      'last_seen',
    ])
  })

  it('does not claim a family payload — tree.ts still says `-` for all three', () => {
    // The families each carry more than one shape (the probes' `status`
    // document, `mqtt_agent.py`'s `config`, the SpaceNavigator's axes), so
    // naming one as THE payload is a wire decision nobody has taken. This
    // asserts the decision is still open rather than quietly closed by the
    // schema existing.
    for (const family of ['bareMetal', 'bareMetalCommand', 'bareMetalStream'] as const) {
      expect(TOPIC_FAMILIES[family].payload).toBe('-')
    }
  })
})

describe('ScanLogLine — a payload level is not a topic level', () => {
  /**
   * The defect PLAN-1040.01 names, asserted rather than described. `ok` was
   * emitted on the wire by `visa.rs`, toned green by two front-end files, and
   * declared by a trailing Rust comment — while the only level vocabulary in
   * the package, `LOG_LEVELS`, did not contain it. This is the sentence that
   * would have caught it: the two sets are DIFFERENT SETS on purpose, and
   * `ok` is the difference.
   */
  it('carries `ok`, which the topic-segment vocabulary does not', () => {
    expect(SCAN_LOG_LEVELS).toContain('ok')
    expect(LOG_LEVELS as readonly string[]).not.toContain('ok')
  })

  /**
   * The other half of the same ruling, and the reason merging the two sets is
   * not the fix: a scan narrates to a human watching a page, so a rung nothing
   * emits and nothing renders would be a branch every consumer owes for
   * nobody's benefit.
   */
  it('does not carry the two rungs a scan never narrates', () => {
    expect(SCAN_LOG_LEVELS as readonly string[]).not.toContain('trace')
    expect(SCAN_LOG_LEVELS as readonly string[]).not.toContain('debug')
  })

  /**
   * Every consumer of this field falls back to `info` on an unknown string —
   * `ScanActivity.jsx`'s `OA_ACTIVITY_LEVELS[line.level] || …info`, and
   * `MqttProvider.jsx`'s two icon maps. That fallback is only safe if `info`
   * is itself in the set.
   */
  it('contains the value every consumer falls back to', () => {
    expect(SCAN_LOG_LEVELS).toContain('info')
  })

  it('guards a string the same way the schema does', () => {
    for (const level of SCAN_LOG_LEVELS) expect(isScanLogLevel(level)).toBe(true)
    expect(isScanLogLevel('debug')).toBe(false)
    expect(isScanLogLevel('OK')).toBe(false)
  })
})

describe('TimeMark — the retained-instant rule', () => {
  /**
   * The rule `time_of_day.rs` states in prose, asserted here rather than
   * described: an unmeasured mark is not a discipline, and the offset a
   * consumer takes from it must be absent rather than zero. A reader that
   * coerces `null` to `0` has silently promoted its own clock to the reference,
   * which is the failure this whole payload exists to make visible.
   */
  it('hands back no offset at all when nothing was ever measured', () => {
    const unmeasured = TimeMarkSchema.parse({
      nextMarkEpochMs: 1788698940000,
      offsetMs: null,
      delayMs: null,
      silenceSeconds: 10,
      computedAt: 1788698912345,
      measured: false,
      source: 'APK:Softapps/TIME/NRC Time Signal',
    })
    expect(disciplineOffsetMs(unmeasured)).toBeNull()
    expect(disciplineOffsetMs(unmeasured)).not.toBe(0)
  })

  it('hands back the offset, half-integer and all, when it was', () => {
    const measured = TimeMarkSchema.parse({
      nextMarkEpochMs: 1788698940000,
      offsetMs: -37.5,
      delayMs: 4,
      silenceSeconds: 10,
      computedAt: 1788698912345.5,
      measured: true,
      source: 'APK:Softapps/TIME/NRC Time Signal',
    })
    expect(disciplineOffsetMs(measured)).toBe(-37.5)
  })
})

describe('ControlValue units', () => {
  it('converts within a family', () => {
    expect(convertUnit(800_000_000, 'Hz', 'MHz')).toBe(800)
    expect(convertUnit(800, 'MHz', 'Hz')).toBe(800_000_000)
    expect(convertUnit(1.5, 'GHz', 'kHz')).toBe(1_500_000)
  })
  it('refuses to guess across families, absolutes or unknowns', () => {
    expect(convertUnit(800_000_000, 'Hz', 'dBm')).toBe(800_000_000)
    expect(convertUnit(-40, 'dBm', 'dBm')).toBe(-40)
    expect(convertUnit(470, 'MHz', 'furlong')).toBe(470)
    expect(convertUnit('Keysight,N9340B', 'Hz', 'MHz')).toBe('Keysight,N9340B')
  })
})

describe('ControlValue identity', () => {
  it('ignores ts and origin, so dedupe survives the envelope', () => {
    const a = { value: 800, unit: 'MHz', ts: '2026-08-07T19:42:00.000Z', origin: 'web-1' }
    const b = { value: 800, unit: 'MHz', ts: '2026-08-07T19:42:09.999Z', origin: 'web-2' }
    expect(controlIdentity(a)).toBe(controlIdentity(b))
  })
  it('separates values that differ only by unit', () => {
    expect(controlIdentity({ value: 800, unit: 'MHz' })).not.toBe(controlIdentity({ value: 800, unit: 'Hz' }))
  })
  it('separates a numeric 1 from the string "1"', () => {
    expect(controlIdentity({ value: 1 })).not.toBe(controlIdentity({ value: '1' }))
  })
})

describe('ControlValue faults', () => {
  const faulted = {
    schemaVersion: 1 as const,
    value: 10_000_000,
    unit: 'Hz',
    ts: '2026-08-07T19:42:06.000Z',
    origin: 'apkaudio-ptp:agent',
    error: { code: 'no_lock', message: 'grandmaster not seen for 12 s', since: '2026-08-07T19:41:54.000Z' },
  }

  it('round-trips a faulted envelope through the schema unchanged', () => {
    const parsed = ControlValueSchema.parse(JSON.parse(JSON.stringify(faulted)))
    expect(parsed).toEqual(faulted)
  })

  it('keeps the value alongside the error, because a faulted reading is still evidence', () => {
    const parsed = ControlValueSchema.parse(faulted)
    expect(parsed.value).toBe(10_000_000)
    expect(parsed.unit).toBe('Hz')
    expect(parsed.error?.code).toBe('no_lock')
  })

  it('accepts a fault with no known start time', () => {
    const { since, ...noSince } = faulted.error
    const parsed = ControlValueSchema.parse({ ...faulted, error: noSince })
    expect(parsed.error?.since).toBeUndefined()
  })

  it('rejects a code with no message: a fault nobody can act on', () => {
    expect(ControlValueSchema.safeParse({ ...faulted, error: { code: 'over_range' } }).success).toBe(false)
  })

  it('rejects an empty code and an empty message', () => {
    expect(ControlErrorSchema.safeParse({ code: '', message: 'said plainly' }).success).toBe(false)
    expect(ControlErrorSchema.safeParse({ code: 'no_lock', message: '' }).success).toBe(false)
  })

  it('treats absent error as the node asserting the reading is good', () => {
    const { error, ...clean } = faulted
    expect(ControlValueSchema.parse(clean).error).toBeUndefined()
  })

  it('does not let a fault change the reading identity', () => {
    // controlIdentity hashes value+unit only. A fault is metadata, like ts and
    // origin — otherwise a flapping error would defeat dedupe on a steady value.
    const { error, ...clean } = faulted
    expect(controlIdentity(faulted)).toBe(controlIdentity(clean))
  })
})

describe('ControlValue legacy lift', () => {
  it('keeps the old full_id as origin and leaves unit ABSENT', () => {
    const lifted = mapLegacyControlValue({ value: -40, full_id: 'web-1' }, '2026-08-07T19:42:00.000Z')
    expect(ControlValueSchema.safeParse(lifted).success).toBe(true)
    expect(lifted.origin).toBe('web-1')
    expect(lifted.unit).toBeUndefined()
  })
  it('marks an originless legacy payload rather than inventing one', () => {
    expect(mapLegacyControlValue({ value: 'ON' }, '2026-08-07T19:42:00.000Z').origin).toBe('unknown')
  })
})

describe('mapV40VisaRecord (step 3e replay proof)', () => {
  it.each(docsIn('DeviceRecord/map'))('$name', ({ doc }) => {
    const { input, expected } = doc as { input: unknown; expected: unknown }
    const v0 = LegacyVisaRecordV0Schema.parse(input)
    expect(mapV40VisaRecord(v0)).toEqual(expected)
  })

  it('is lossless: the v0 schema types every field the agent emits', () => {
    for (const { name, doc } of docsIn('DeviceRecord/map')) {
      const input = (doc as { input: Record<string, unknown> }).input
      const typedKeys = Object.keys(LegacyVisaRecordV0Schema.shape).sort()
      expect(Object.keys(input).sort(), name).toEqual(typedKeys)
    }
  })
})

interface IdentityVectors {
  deviceId: Array<{ input: Parameters<typeof deviceIdFor>[0]; deviceId: string; why?: string }>
  fnv1a64: Array<{ input: string; hex: string }>
  fromUnixSeconds: Array<{ seconds: number; iso: string }>
  timeOfDayHz: Array<{ unixMs: number; utcOffsetMinutes: number; microHz: number; hz: number; why?: string }>
}
const identity = JSON.parse(readFileSync(join(VECTORS_DIR, 'identity.json'), 'utf8')) as IdentityVectors

describe('identity + time vectors', () => {
  it.each(identity.deviceId)('deviceId $deviceId ($why)', (v) => {
    expect(deviceIdFor(v.input)).toBe(v.deviceId)
  })
  it.each(identity.fnv1a64)('fnv1a64 $input', (v) => {
    expect(fnv1a64(v.input)).toBe(v.hex)
  })
  it.each(identity.fromUnixSeconds)('fromUnixSeconds $seconds', (v) => {
    expect(fromUnixSeconds(v.seconds)).toBe(v.iso)
  })
  /* toBe, not toBeCloseTo. The whole reason the conversion sums microhertz and
     divides once is that an exact double is reachable from both twins; a
     tolerance here would forgive the drift this vector file exists to catch. */
  it.each(identity.timeOfDayHz)('timeOfDayHz $hz ($why)', (v) => {
    expect(timeOfDayMicroHz(v.unixMs, v.utcOffsetMinutes)).toBe(v.microHz)
    expect(timeOfDayHz(v.unixMs, v.utcOffsetMinutes)).toBe(v.hz)
  })
})

/**
 * The rendering convention (PLAN-35.01 step 4). The property worth pinning is
 * that a faulted reading never loses its value — that is the whole reason the
 * fault rides in the envelope.
 */
describe('presentControl — one answer for the whole widget engine', () => {
  const good = {
    schemaVersion: 1 as const,
    value: 48000,
    unit: 'Hz',
    ts: '2026-08-29T12:00:00.000Z',
    origin: 'apkaudio-ptp',
  }

  it('marks a good reading good', () => {
    expect(presentControl(good, Date.parse(good.ts)).presentation).toBe('good')
  })

  it('keeps the value AND the unit when faulted', () => {
    const d = presentControl(
      { ...good, error: { code: 'no_lock', message: 'grandmaster lost' } },
      Date.parse(good.ts),
    )
    expect(d.presentation).toBe('faulted')
    expect(d.value).toBe(48000)   // never blanked — the point of the envelope
    expect(d.unit).toBe('Hz')     // a clock reporting no_lock in Hz is still a clock
    expect(d.detail).toBe('grandmaster lost')
    expect(d.code).toBe('no_lock')
  })

  it('carries `since` so flapping is distinguishable from down since Tuesday', () => {
    const d = presentControl(
      { ...good, error: { code: 'no_lock', message: 'x', since: '2026-08-25T11:04:00.000Z' } },
      Date.parse(good.ts),
    )
    expect(d.since).toBe('2026-08-25T11:04:00.000Z')
  })

  it('calls a silent reading stale, not faulted', () => {
    const d = presentControl(good, Date.parse(good.ts) + 60_000, 5_000)
    expect(d.presentation).toBe('stale')
    expect(d.value).toBe(48000)
  })

  it('never calls a reading stale when no threshold is given', () => {
    expect(presentControl(good, Date.parse(good.ts) + 86_400_000).presentation).toBe('good')
  })

  it('treats clock skew as fresh, not stale', () => {
    expect(presentControl(good, Date.parse(good.ts) - 60_000, 5_000).presentation).toBe('good')
  })

  it('prefers faulted over stale — a fault is the more specific fact', () => {
    const d = presentControl(
      { ...good, error: { code: 'over_range', message: 'x' } },
      Date.parse(good.ts) + 60_000,
      5_000,
    )
    expect(d.presentation).toBe('faulted')
  })
})
