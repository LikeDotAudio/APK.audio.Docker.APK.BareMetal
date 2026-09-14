// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
/**
 * TimeMark — the payload of `APK.audio/Time/Mark`, the bench's clock of record.
 *
 * OWNS the shape of that one retained document and the one rule a consumer of
 * it must obey. It holds no topic string (`Topics.timeMark()` mints it), no
 * MQTT client, and no scheduling: the publisher is a browser page and the only
 * subscriber is a Rust agent, and this is the sentence they are both held to.
 *
 * WHY IT EXISTS. The family was declared by PLAN-452.01 with `payload: '-'`,
 * and unlike the three `bareMetal*` families — where `-` is a DECISION recorded
 * as open, asserted by `payloads.test.ts` — this family has one publisher
 * emitting one fixed object. `-` here was not a decision; it was a schema
 * nobody wrote, stated instead in prose in two docstrings in two languages, so
 * a third reader got no warning at all. PLAN-656.01.
 *
 * ══ THE RETAINED-INSTANT TRAP, WHICH IS THE WHOLE REASON THIS IS WRITTEN DOWN
 *
 * `APK.audio/Time/Mark` is RETAINED, and two of these seven fields are
 * INSTANTS. A subscriber connecting an hour after the last publish is handed an
 * hour-old `nextMarkEpochMs` and an hour-old `computedAt`, both of which look
 * exactly like fresh ones, and a consumer that disciplines itself to either
 * will be confidently an hour out.
 *
 *   READ `offsetMs`.            An offset is a MEASURED QUANTITY rather than a
 *                               moment, so a stale copy of it is still very
 *                               nearly true — which is precisely the property a
 *                               retained topic needs.
 *   DO NOT READ the instants    unless you have your own reason to believe the
 *   as if they were current.    mark is fresh. Nothing in the document says how
 *                               old it is; retention is why.
 *
 * `disciplineOffsetMs()` below is that rule as code rather than as advice, and
 * it is the TypeScript twin of `time_of_day.rs::ingest_mark`, which reads the
 * same two fields and refuses the other five for the same reason.
 *
 * ══ WHAT IS DELIBERATELY NOT ASSERTED
 *
 * NO `schemaVersion`. Every other payload in this package carries one and this
 * one must not: the publisher on the wire today does not send it, and a schema
 * that rejects every real message is a description of a bus nobody is running.
 * The shape here was taken off the publish call rather than designed.
 *
 * EPOCH MILLISECONDS, not ISO-8601, which is the bus rule (guidelines §2.2).
 * Recorded as a deviation rather than corrected: `nextMarkEpochMs` is compared
 * to an audio clock by arithmetic at both ends, and changing the wire needs the
 * page and the agent moved in one act. Stated here so it is a known exception
 * instead of an unread one.
 *
 * NO ENUM ON `silenceSeconds`. The page offers 10 and 6 (`SILENCE_CHOICES`),
 * and restating those two numbers here would make this their second home for
 * nobody's benefit — the field is a count of seconds inside a minute and is
 * bounded as one.
 */
import { z } from 'zod'

/**
 * The instant the next dash sounds, in epoch milliseconds of OFFICIAL time.
 *
 * Always a whole minute boundary: the publisher walks minutes forward from
 * `Math.ceil(officialMs / 60000) * 60000` and returns one of them, so a value
 * that is not a multiple of 60 000 did not come off that walk and is not a
 * mark. Measured off `NRC Time Signal/index.html`'s `nextMarkAfter`, not
 * assumed.
 */
const MINUTE_MS = 60_000

export const TimeMarkSchema = z
  .object({
    /** INSTANT — stale on a retained read. See the module header. */
    nextMarkEpochMs: z
      .number()
      .int()
      .positive()
      .refine((ms) => ms % MINUTE_MS === 0, {
        message: 'nextMarkEpochMs must be a whole minute boundary',
      }),
    /**
     * What is added to the local clock to get official time, in milliseconds.
     * `null` when `/api/time` never answered — the page is then placing every
     * edge perfectly against its own browser clock and saying so.
     *
     * Half-integers are normal: the publisher's NTP-style exchange computes
     * `((t2 - t1) + (t3 - t4)) / 2` over four integer readings.
     */
    offsetMs: z.number().nullable(),
    /** Round-trip delay of the winning exchange, ms. `null` with `offsetMs`. */
    delayMs: z.number().nonnegative().nullable(),
    /** Seconds of silence before the mark. A count inside a minute. */
    silenceSeconds: z.number().int().positive().max(59),
    /** INSTANT — stale on a retained read. See the module header. */
    computedAt: z.number().positive(),
    /**
     * The one field a consumer cannot work out for itself. `false` means no
     * offset was ever measured, so the instants above are this browser's guess
     * and not a discipline.
     */
    measured: z.boolean(),
    /** Who said so. A retained message with an anonymous publisher is a fact with no provenance. */
    source: z.string().min(1),
  })
  .refine((m) => m.measured === (m.offsetMs !== null), {
    message: 'measured must say exactly whether offsetMs is present',
    path: ['measured'],
  })
  .describe('TimeMark: the retained document at APK.audio/Time/Mark saying when the next minute mark falls and how far this bench is from official time.')

export type TimeMark = z.infer<typeof TimeMarkSchema>

/**
 * The only field of a retained mark that survives being old — or `null` when
 * this mark is not a discipline at all.
 *
 * The twin of `time_of_day.rs::ingest_mark`, and the reason that function reads
 * both halves rather than `offsetMs` alone: an offset that was never measured
 * is not zero, it is absent, and an agent that treats it as zero has silently
 * promoted its own clock to the reference.
 */
export function disciplineOffsetMs(mark: TimeMark): number | null {
  return mark.measured ? mark.offsetMs : null
}
