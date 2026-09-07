// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
/**
 * ControlValue — one value crossing a control topic.
 *
 * Every value a panel sends, and every value an agent reports, answers four
 * questions: WHAT it is (`value`), WHAT IT MEANS (`unit`), WHEN it was produced
 * (`ts`), and WHO produced it (`origin`). The transmitter declares and scales;
 * the receiver accepts and scales.
 *
 * WHY A UNIT RATHER THAN A CONVERTER
 *
 * Today a widget names a converter — `"converter": "mhz_to_hz"` — which is a
 * guess by the sender about what the receiver wants. It is unverifiable and it
 * has already failed silently: `bool_to_int` appears on eleven controls and is
 * not in KNOWN_CONVERTERS, so it matched no branch in the KOMAND agent and passed
 * values through unconverted. A unit is not a guess. It is a fact about the
 * value, and any receiver can convert from it to whatever it needs — including
 * receivers the sender has never heard of.
 *
 * WHY A TIMESTAMP AND AN ORIGIN
 *
 * `origin` already exists in the wild as `full_id`, and it is load-bearing in
 * two places: suppressing a client's own echo, and telling a command apart from
 * retained state replayed at connect. `ts` is what lets a late or reordered
 * message be recognised as stale rather than applied as current.
 *
 * ⚠ `ts` AND `origin` ARE METADATA, NOT IDENTITY.
 *
 * Deduplication MUST use `controlIdentity()`, which hashes only value+unit. A
 * timestamp makes every payload byte-unique, so any dedupe that serialises the
 * whole envelope stops working the moment this contract lands — and the failure
 * is not a crash. It is one SCPI write per drag sample reaching real hardware
 * again, which is precisely the storm this system just got rid of.
 */
import { z } from 'zod'

/**
 * Units this contract can convert between, as ratios to each family's base.
 *
 * Conversion is defined WITHIN a family only. Hz→MHz is arithmetic; Hz→dBm is
 * not, and a contract that quietly returned a number for it would be lying.
 * Dimensionless quantities (a boolean, an enum, a trace index) carry no unit at
 * all rather than a placeholder one.
 */
export const UNIT_FAMILIES = {
  frequency: { base: 'Hz', units: { hz: 1, khz: 1e3, mhz: 1e6, ghz: 1e9 } },
  voltage: { base: 'V', units: { uv: 1e-6, mv: 1e-3, v: 1, kv: 1e3 } },
  time: { base: 's', units: { ns: 1e-9, us: 1e-6, ms: 1e-3, s: 1 } },
  power: { base: 'W', units: { uw: 1e-6, mw: 1e-3, w: 1, kw: 1e3 } },
} as const

/** Units with no ratio to anything: convertible only to themselves. */
export const ABSOLUTE_UNITS = ['dB', 'dBm', 'dBmV', 'dBuV', 'dBuA', '%'] as const

export type UnitFamilyName = keyof typeof UNIT_FAMILIES

const normUnit = (u: unknown): string => String(u ?? '').trim().toLowerCase().replace('μ', 'u')

/** Which family a unit belongs to, or undefined for unknown/absolute units. */
export function unitFamily(unit: unknown): UnitFamilyName | undefined {
  const u = normUnit(unit)
  for (const [name, fam] of Object.entries(UNIT_FAMILIES)) {
    if (Object.prototype.hasOwnProperty.call(fam.units, u)) return name as UnitFamilyName
  }
  return undefined
}

/**
 * Convert `value` from one unit to another.
 *
 * Returns the value UNCHANGED when the pair is not convertible — unknown unit,
 * different family, absolute unit, or a non-numeric value. Refusing to guess is
 * the point: a wrong number displayed confidently is worse than a raw one.
 */
export function convertUnit(value: unknown, from: unknown, to: unknown): unknown {
  const n = typeof value === 'number' ? value : Number(value)
  if (!Number.isFinite(n)) return value
  const f = normUnit(from)
  const t = normUnit(to)
  if (!f || !t || f === t) return n
  const famName = unitFamily(f)
  if (!famName || famName !== unitFamily(t)) return n
  const units = UNIT_FAMILIES[famName].units as Record<string, number | undefined>
  // Both ratios are present — `unitFamily` only answered with this family
  // because it found each unit in this table — but under
  // noUncheckedIndexedAccess that is a fact about the code, not about the
  // types. Read them out and check, rather than asserting with `!`: the
  // fallback is the one this function already promises everywhere else, so a
  // lookup that somehow missed returns the value unchanged instead of NaN.
  const fromRatio = units[f]
  const toRatio = units[t]
  if (fromRatio === undefined || toRatio === undefined) return n
  return n * (fromRatio / toRatio)
}

/**
 * ControlError — what went wrong, travelling with the value it went wrong on.
 *
 * WHY IN THE ENVELOPE AND NOT ON A FAULT TOPIC
 *
 * A node that publishes a reading already knows whether it trusts it. Sending
 * the number down one topic and the fault down another hands the receiver a
 * correlation problem it cannot actually solve: two messages, two arrival
 * times, no way to be sure the fault it just read condemns the number it just
 * read rather than the one before it. A panel showing a stale-but-plausible
 * number next to a green lamp is the exact failure this prevents.
 *
 * So the fault rides with the value. A ControlValue with no `error` is a node
 * asserting the reading is good — not a node that forgot to mention it — which
 * is only true because every publisher fills this in or leaves it out
 * deliberately. Absent means good; that is the contract.
 *
 * `value` STAYS PRESENT WHEN `error` IS SET.
 *
 * A faulted reading is still evidence. An instrument that has lost lock still
 * reports the rate it thinks it has, and that number is exactly what a
 * technician needs to see — see the clock note on `unit` below. Dropping the
 * value on error would throw away the diagnosis to make the schema tidier.
 */
export const ControlErrorSchema = z
  .object({
    /** Stable and machine-readable: `no_lock`, `over_range`, `timeout`. Never a sentence. */
    code: z.string().min(1),
    /** For a human. One line, said plainly. */
    message: z.string().min(1),
    /**
     * When the fault started, if the node knows — NOT when this message was
     * sent, which is already `ts`. The difference is the whole question of
     * whether something is flapping or has simply been down since Tuesday.
     */
    since: z.iso.datetime().optional(),
  })
  .describe('ControlError: a fault on the reading it arrived with.')
export type ControlError = z.infer<typeof ControlErrorSchema>

export const ControlValueSchema = z
  .object({
    schemaVersion: z.literal(1),
    /** Scalars only. A compound reading is several ControlValues, not one blob. */
    value: z.union([z.number(), z.string(), z.boolean()]),
    /** Omitted for dimensionless values; never `""`, which reads as "unknown". */
    unit: z.string().min(1).optional(),
    ts: z.iso.datetime(),
    /** Session or agent that produced this. Today's `full_id`. */
    origin: z.string().min(1),
    /**
     * Absent when the node trusts the reading. See ControlErrorSchema — and
     * note that a fault does not excuse `unit`: a clock reporting `no_lock` in
     * Hz is a clock, and downstream reads that unit to know it is one.
     */
    error: ControlErrorSchema.optional(),
  })
  .describe('ControlValue: one value on a control topic, with its unit, time and origin.')
export type ControlValue = z.infer<typeof ControlValueSchema>


/**
 * How a faulted reading is DRAWN — decided once, here, for the whole widget
 * engine. (PLAN-35.01 step 4.)
 *
 * WHY THIS IS IN THE CONTRACT AND NOT IN A WIDGET
 *
 * `value` staying present when `error` is set is the entire point of the
 * envelope, and it is worth nothing if each widget invents its own answer to
 * "so what do I show?". One panel blanking the number, one greying it and one
 * showing it plain is three different claims about the same reading. The
 * decision is a property of the contract, so it lives with the contract; a
 * widget asks and renders, it does not decide.
 *
 * THE RULE, IN ONE LINE: SHOW THE NUMBER, MARK IT, SAY WHY.
 *
 *   * The value is ALWAYS rendered. Never blanked, never replaced by a dash,
 *     never swapped for the fault text. An instrument that has lost lock still
 *     reports the rate it thinks it has, and that number is what a technician
 *     is looking for.
 *   * The unit is ALWAYS rendered. A clock reporting `no_lock` in Hz is still
 *     a clock.
 *   * The mark is a property of the READING, not a separate lamp somewhere
 *     else on the panel — a lamp is what re-introduces the correlation problem
 *     the envelope was designed to remove.
 *   * `message` is the hover/detail text. `code` is for logic, never shown as
 *     the primary label; `since` turns "faulted" into "faulted since 11:04",
 *     which is the difference between flapping and down since Tuesday.
 *
 * `stale` is the one case that is NOT an error: a reading with no fault that
 * has simply stopped arriving. It is marked differently on purpose, because
 * "the instrument says this and is unhappy" and "nobody has said anything for
 * a while" are different facts, and a panel that draws them the same way is
 * lying about one of them.
 */
export type ControlPresentation = 'good' | 'faulted' | 'stale'

export interface ControlDisplay {
  presentation: ControlPresentation
  /** Always set. The reading itself, never suppressed. */
  value: number | string | boolean
  unit?: string
  /** One line for a human, when there is a fault. */
  detail?: string
  /** Machine-readable, for styling hooks and logic. Never the visible label. */
  code?: string
  since?: string
}

/**
 * The single reading of a ControlValue every widget should render from.
 *
 * `staleAfterMs` is the caller's policy, not the contract's — a rate that
 * updates every 100 ms and a temperature that updates hourly do not share a
 * staleness threshold. Omitted means never stale.
 */
export function presentControl(
  cv: ControlValue,
  now: number = Date.now(),
  staleAfterMs?: number,
): ControlDisplay {
  const base = { value: cv.value, ...(cv.unit !== undefined ? { unit: cv.unit } : {}) }

  if (cv.error) {
    return {
      ...base,
      presentation: 'faulted',
      detail: cv.error.message,
      code: cv.error.code,
      ...(cv.error.since !== undefined ? { since: cv.error.since } : {}),
    }
  }

  if (staleAfterMs !== undefined) {
    const age = now - Date.parse(cv.ts)
    // A future timestamp is clock skew, not freshness; it is not stale.
    if (Number.isFinite(age) && age > staleAfterMs) {
      return { ...base, presentation: 'stale', detail: `no update for ${Math.round(age / 1000)}s` }
    }
  }

  return { ...base, presentation: 'good' }
}

/**
 * The envelope as it exists on the bus today: `{value, full_id}`, no unit, no
 * time. Readers must keep accepting it until every publisher has migrated —
 * a panel that stops rendering because a value predates the contract is a
 * regression, not enforcement.
 */
export const LegacyControlValueV0Schema = z
  .object({
    value: z.union([z.number(), z.string(), z.boolean()]),
    full_id: z.string().optional(),
  })
  .loose()
export type LegacyControlValueV0 = z.infer<typeof LegacyControlValueV0Schema>

/**
 * Lift a v0 payload into the contract.
 *
 * `unit` stays ABSENT rather than guessed. The old envelope genuinely does not
 * say what the number means, and inventing one here would launder an unknown
 * into an assertion — the same mistake `converter` made.
 *
 * `error` is absent for the same reason and with a sharper edge: absent means
 * "the node says this is good", and a v0 publisher never said that. Lifting a
 * legacy payload therefore produces a reading no downstream fault display will
 * light up on, which is correct — the old envelope has no way to report a
 * fault, so anything it carries is unverified rather than verified-good.
 */
export function mapLegacyControlValue(doc: LegacyControlValueV0, receivedAtIso: string): ControlValue {
  return {
    schemaVersion: 1,
    value: doc.value,
    ts: receivedAtIso,
    origin: doc.full_id && doc.full_id.length > 0 ? doc.full_id : 'unknown',
  }
}

/**
 * What makes two control messages "the same command".
 *
 * Value and unit only. Two messages with the same identity are interchangeable:
 * sending the second changes nothing an instrument or a panel would notice, so
 * a queue may drop it. `ts` and `origin` deliberately do NOT participate — see
 * the warning at the top of this file.
 *
 * Momentary controls are the documented exception: a trigger pressed twice is
 * two intended actions sharing one identity, and must never be collapsed.
 */
export function controlIdentity(cv: Pick<ControlValue, 'value' | 'unit'>): string {
  return `${typeof cv.value}:${String(cv.value)}|${normUnit(cv.unit)}`
}
