// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
/**
 * AgentCounters — the per-agent series that "which protocols are speeding up"
 * has to be differenced out of. (PLAN-34.02, and PLAN-35.06 by the same
 * contract rather than a second one.)
 *
 * THREE THINGS ON THE BUS WERE ALMOST A RATE AND NONE WAS ONE
 *
 *   `Agent/state`                      a word — `listening` / `unavailable` —
 *                                      with no magnitude.
 *   the retained device topics         state with a presence claim (see
 *                                      `presence.ts`) and no count.
 *   `System/Discovery/Activity`        narration written for people to read,
 *                                      not a series to plot.
 *
 * A COUNTER, NOT A RATE — DECIDED, NOT ASSUMED
 *
 * A publisher that computes its own rate bakes in an interval and throws
 * information away; every consumer is then stuck with whatever window the
 * agent chose. A monotonic counter plus the moment it was taken lets any
 * consumer pick its own window, and two samples give a rate by subtraction:
 *
 *     rate = (b.counters[k] - a.counters[k]) / ((b.at - a.at) / 1000)
 *
 * Monotonic since `startedAt`, never reset while the process lives. A counter
 * that goes backwards means the agent restarted, and `startedAt` is in the
 * payload precisely so a consumer can tell a restart from a lost message
 * instead of drawing a negative rate.
 *
 * NOT RETAINED, AND THIS IS THE DECISION THAT MATTERS
 *
 * `discovered.rs:39` argues the retained/non-retained split for narration and
 * the same reasoning decides this. A retained counter is *the last count
 * observed*: it outlives the process and keeps answering after the agent is
 * dead, which is exactly the ghost `PLAN-06.03` documents for contributor
 * status. A sample presented as current when it is not is worse than no
 * sample. So: `live-event`, and a consumer that sees nothing is correctly
 * told nothing rather than told something stale.
 *
 * A FIXED INTERVAL, SO GAPS ARE DETECTABLE
 *
 * `intervalMs` is declared in the payload rather than agreed out of band. A
 * consumer that expected a sample 5 s ago and did not get one knows the
 * difference between "idle" and "gone", which a bare counter cannot express.
 *
 * ONE CONTRACT SERVES `Commits` TOO
 *
 * `PLAN-35.06` — `Commits` counts a window's session rather than an agent's
 * life — is the same missing series, and is served by the same shape: an agent
 * publishes `{ commits: n }` counted since `startedAt`. There is deliberately
 * no enum of counter names here; `counters` is an open record, because the
 * thing being counted is the agent's business and the SHAPE is the contract.
 */
import { z } from 'zod'

import { ROOT } from './topics/grammar.js'
import { assertSegment } from './topics/grammar.js'

/** A count is a whole number of things and can never be negative. */
const CounterValueSchema = z.number().int().nonnegative()

export const AgentCountersSchema = z
  .object({
    schemaVersion: z.literal(1),
    agent: z.string().regex(/^[A-Za-z0-9_-]+$/),
    /** When this sample was taken. The x-axis of every rate derived from it. */
    at: z.iso.datetime(),
    /**
     * When the counters were last zeroed — process start. A consumer comparing
     * two samples with different `startedAt` is looking across a restart and
     * must not subtract them.
     */
    startedAt: z.iso.datetime(),
    /** The declared cadence, so a missing sample is distinguishable from idle. */
    intervalMs: z.number().int().positive(),
    /**
     * Monotonic totals since `startedAt`. Open by design: `records`, `packets`,
     * `errors`, `commits` — what an agent counts is the agent's business.
     */
    counters: z.record(z.string().regex(/^[a-z][A-Za-z0-9]*$/), CounterValueSchema),
  })
  .describe('AgentCounters: one non-retained sample of an agent\'s monotonic counters.')
export type AgentCounters = z.infer<typeof AgentCountersSchema>

/** `APK.audio/System/Counters/{agent}` — not retained, see above. */
export function countersTopic(agent: string): string {
  return `${ROOT}/System/Counters/${assertSegment('agent', agent)}`
}

export function countersWildcard(): string {
  return `${ROOT}/System/Counters/+`
}

/**
 * Difference two samples into per-second rates.
 *
 * Returns `null` rather than a number when the two cannot honestly be
 * subtracted — a restart (`startedAt` moved), samples out of order, or the
 * same instant twice. Refusing is the point: a rate computed across a restart
 * is not a slow rate, it is a wrong one.
 */
export function ratesBetween(
  a: AgentCounters,
  b: AgentCounters,
): Record<string, number> | null {
  if (a.agent !== b.agent) return null
  if (a.startedAt !== b.startedAt) return null
  const seconds = (Date.parse(b.at) - Date.parse(a.at)) / 1000
  if (!Number.isFinite(seconds) || seconds <= 0) return null

  const rates: Record<string, number> = {}
  for (const [key, now] of Object.entries(b.counters)) {
    const then = a.counters[key]
    if (then === undefined) continue
    // A counter that went backwards without startedAt moving is a bug in the
    // publisher, not a negative rate. Drop it rather than draw it.
    if (now < then) continue
    rates[key] = (now - then) / seconds
  }
  return rates
}
