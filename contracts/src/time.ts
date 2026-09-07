// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
/**
 * Boundary time conversions (guidelines §2.2 of Phase 1: ISO-8601 UTC
 * everywhere on the bus; unix-seconds converts AT the contract boundary).
 * Vector-pinned against the Rust twin (contracts/rust/src/time.rs).
 */

/** Unix seconds (int or float, as v40 emits) → ISO-8601 UTC with ms. */
export function fromUnixSeconds(seconds: number): string {
  return new Date(Math.round(seconds * 1000)).toISOString()
}

/**
 * Time of day AS A FREQUENCY — hours are thousands, minutes are units,
 * seconds are thousandths, milliseconds are millionths.
 *
 *     f = HH × 1000 + MM + SS / 1000 + ms / 1_000_000     Hz
 *
 *     12:49:00.000  →  12 049.000000 Hz   (12.049 kHz)
 *     13:49:33.500  →  13 049.033500 Hz
 *     23:59:59.999  →  23 059.059999 Hz
 *     00:00:00.000  →           0      Hz
 *
 * The point of this shape and not a cleverer one: `12049` on a frequency
 * counter IS twelve forty-nine, read by eyes, with no decoder in between.
 * Timecode says which second and needs a reader; this says which minute and
 * needs a display. See PLAN-458.01 for the argument and for the two properties
 * that are consequences rather than defects — midnight is DC, and the first
 * twenty minutes of the day fall below hearing.
 *
 * TWENTY-FOUR HOURS, never twelve. 12:49 pm is 12:49 and 1:49 pm is 13:49; a
 * twelve-hour clock would put two instants on one frequency, and a generator
 * that means two things is not a reference.
 *
 * An OFFSET, never a named zone. The bus is ISO-8601 UTC by contract and time
 * of day is a wall-clock reading; those two have to meet somewhere, and a zone
 * name would drag a tz database into a crate whose rule is serde and
 * serde_json only. The caller knows where the bench is.
 *
 * Computed in whole MICROHERTZ and divided once, rather than summed from four
 * fractions. Four additions of binary fractions do not land on the same double
 * in two languages; one correctly-rounded division does, which is what lets
 * `vectors/identity.json` pin an exact number for both twins.
 */
export function timeOfDayHz(unixMs: number, utcOffsetMinutes = 0): number {
  return timeOfDayMicroHz(unixMs, utcOffsetMinutes) / 1_000_000
}

/**
 * The same instant in whole MICROHERTZ, which is the exact quantity —
 * `timeOfDayHz` is this divided once, and a caller that must not round should
 * ask for this and place its own decimal point.
 *
 * A generator's frequency goes out as a DECIMAL STRING and 13.0490335 has no
 * exact binary form: KOMAND builds `13.0490335` by shifting the point nine
 * places left in this integer, never by dividing and formatting a double. The
 * whole day fits in 2.3e10, well inside the 2^53 an integer double holds.
 */
export function timeOfDayMicroHz(unixMs: number, utcOffsetMinutes = 0): number {
  const local = Math.floor(unixMs) + utcOffsetMinutes * 60_000
  /* Euclidean, so a pre-epoch instant is a time of day rather than a negative
     frequency. `%` in both languages keeps the sign of the dividend. */
  const dayMs = ((local % 86_400_000) + 86_400_000) % 86_400_000
  const hour = Math.floor(dayMs / 3_600_000)
  const minute = Math.floor(dayMs / 60_000) % 60
  const second = Math.floor(dayMs / 1000) % 60
  const milli = dayMs % 1000
  return hour * 1_000_000_000 + minute * 1_000_000 + second * 1000 + milli
}
