// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
/**
 * ScanLogLine — the payload of `APK.audio/System/Protocols/{proto}/Scan/Log`,
 * the narration a discovery scan publishes so a running scan is visible on the
 * page instead of only in the container's stdout.
 *
 * ══ WHY THE LEVEL HERE IS NOT A `LOG_LEVELS` LEVEL
 *
 * `grammar.ts` exports `LOG_LEVELS = ['trace','debug','info','warn','error']`
 * and every gate that reads it — the topic grammar, `topic_grammar.py`,
 * `check_topic_literals.py` — is judging a TOPIC SEGMENT of the `log` family,
 * `APK.audio/System/Log/{source}/{level}`. This level is not a segment. It
 * rides in the PAYLOAD of a family whose topic carries no level at all, so for
 * its whole life it was judged by no vocabulary anywhere: `visa.rs` spelled it
 * in a Rust `json!` literal, `MqttProvider.jsx` and `ScanActivity.jsx` read it
 * out of a JSX destructure, and the only declaration of the set was a trailing
 * comment on the Rust line that wrote it. PLAN-1040.01.
 *
 * The two sets are DIFFERENT SETS and both are right:
 *
 *   LOG_LEVELS      trace debug info warn error   a severity ladder, five rungs
 *   SCAN_LOG_LEVELS      info ok warn error       what one narration line reports
 *
 * `ok` is the difference and it is the reason they cannot be merged. A scan
 * line saying "GPIB0::9::INSTR is answering again" is not a severity — it is a
 * RESULT, and the front end has toned it green with a ✅ since the feed was
 * built. Widening `LOG_LEVELS` to admit it would put `System/Log/{source}/ok`
 * into the topic grammar, where nothing publishes it and nothing wants it;
 * dropping `ok` for `info` would delete the one distinction the feed exists to
 * draw. So the payload gets its own closed set, declared here, and the topic
 * grammar keeps the one it had.
 *
 * `trace` and `debug` are deliberately absent: a scan narrates to a human
 * watching a page, and a level nothing emits and nothing renders is a rung
 * consumers owe a branch to for nobody's benefit.
 *
 * ══ WHAT IS DELIBERATELY NOT ASSERTED
 *
 * NO `schemaVersion`. Same ruling as `TimeMark`: the publisher on the wire
 * today does not send one, and a schema that rejects every real message is a
 * description of a bus nobody is running.
 *
 * EPOCH SECONDS, not ISO-8601. Taken off the publish call in `visa.rs` rather
 * than designed — the line is non-retained live-event narration and `ts` is
 * only ever compared to `Date.now()` for an age readout. Recorded here as a
 * known deviation from the bus rule (guidelines §2.2) instead of an unread one.
 */
import { z } from 'zod'

/**
 * What one narration line reports — a CLOSED set of four.
 *
 * Closed because every consumer switches on it exhaustively:
 * `ScanActivity.jsx`'s `OA_ACTIVITY_LEVELS` and `MqttProvider.jsx`'s two icon
 * maps each carry exactly these four keys and fall back to `info`. A fifth
 * value added here without a branch there renders as a generic 🔎 and loses
 * whatever it was trying to say.
 */
export const SCAN_LOG_LEVELS = ['info', 'ok', 'warn', 'error'] as const
export type ScanLogLevel = (typeof SCAN_LOG_LEVELS)[number]

export const ScanLogLineSchema = z
  .object({
    /**
     * What this line reports. NOT a `LogLevel` — see the module header for why
     * the two sets are different sets.
     */
    level: z.enum(SCAN_LOG_LEVELS),
    /** The sentence a human reads. Empty is a line that says nothing. */
    message: z.string().min(1),
    /**
     * When it was said, in epoch SECONDS. The producer clamps a clock error to
     * 0 rather than failing the publish, so 0 means "the agent's clock was
     * before the epoch", which is information and not a valid instant.
     */
    ts: z.number().int().nonnegative(),
  })
  .describe(
    'ScanLogLine: one narration line of a discovery scan, published live-event and non-retained to APK.audio/System/Protocols/{proto}/Scan/Log.',
  )

export type ScanLogLine = z.infer<typeof ScanLogLineSchema>

/**
 * Is this string a level the feed can render?
 *
 * The guard exists because the producer side is a `&str` all the way from
 * `serial_publish::Row::level`, and a reader that trusts an unknown string is
 * how a typo becomes an untoned line nobody notices.
 */
export function isScanLogLevel(s: string): s is ScanLogLevel {
  return (SCAN_LOG_LEVELS as readonly string[]).includes(s)
}
