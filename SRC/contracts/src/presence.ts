// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
/**
 * Presence — what a discovery agent says about a device it can see RIGHT NOW.
 * Twin of `contracts/rust/src/presence.rs`, which carries the argument.
 *
 *     last_online  = -1            while the agent can see the device
 *     online_since = 1788436572    unix seconds, stamped ONCE on arrival
 *
 * Both are constant while the device stays up, so both dedupe away and a stable
 * device puts nothing on the bus. Elapsed time is not published — "online for
 * 4h 12m" is a subtraction against the reader's clock, and it belongs here.
 */

/** The `last_online` payload meaning "the agent can see this device now". */
export const ONLINE_NOW = '-1' as const

/** Retained key carrying when the device was first seen in this spell. */
export const ONLINE_SINCE_KEY = 'online_since' as const

/**
 * Is this `last_online` payload the present-tense sentinel?
 *
 * Any negative number, not `-1` exactly: a reader must not care whether a
 * retained topic spells it `-1`, `-1.0` or `-1 `, and no real stamp is ever
 * negative. Unreadable is not presence — that is the `unknown` case, which the
 * caller distinguishes.
 */
export function isOnlineNow(raw: string): boolean {
  const n = Number(raw.trim())
  return Number.isFinite(n) && n < 0
}

/**
 * Seconds a device has been up, from `online_since` and the reader's now.
 *
 * `null` when the field is absent, unreadable, or in the future — a stamp ahead
 * of the reader's clock means the two disagree about what time it is, and a
 * negative uptime rendered as "0m" would hide that.
 */
export function uptimeSecs(onlineSince: string, nowSecs: number): number | null {
  const since = Number(onlineSince.trim())
  if (!Number.isFinite(since) || since <= 0) return null
  const elapsed = nowSecs - since
  return elapsed < 0 ? null : Math.floor(elapsed)
}

/**
 * Uptime as a human reads it: `4h 12m`, `3d 5h`, `47s`.
 *
 * Two units at most, largest first, and the smaller dropped when it is zero. A
 * device up for eleven days does not need its minutes, and one up for forty
 * seconds does not need a leading `0h`.
 */
export function renderUptime(secs: number): string {
  const d = Math.floor(secs / 86400)
  const h = Math.floor(secs / 3600) % 24
  const m = Math.floor(secs / 60) % 60
  const s = Math.floor(secs) % 60
  if (d > 0) return h > 0 ? `${d}d ${h}h` : `${d}d`
  if (h > 0) return m > 0 ? `${h}h ${m}m` : `${h}h`
  if (m > 0) return `${m}m`
  return `${s}s`
}
