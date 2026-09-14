// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
/**
 * What is allowed to leave the building. (PLAN-35.05.)
 *
 * THE MISSING THING IS A RULE, NOT A FEATURE
 *
 * The DataBus display measures the split — 843 local, 272 public, 32 on both —
 * and that number only means something to somebody who happens to be looking
 * at it. A new topic appearing on the public broker is indistinguishable from
 * the 272 already there, because nothing anywhere states what SHOULD be there.
 *
 * `PLAN-35.04` is the consequence rather than a separate incident: 27 tables of
 * hostnames and MAC addresses went public and the shell had no basis on which
 * to complain, because nothing had ever said they should not. A display that
 * can only report cannot object.
 *
 * DENY BY DEFAULT
 *
 * An allowlist of prefixes, everything else refused. A denylist would require
 * predicting what somebody will add next, and the thing that leaks next will
 * leak for a reason nobody has thought of yet — which is precisely the case a
 * denylist cannot cover and this one does.
 *
 * THE LIST IS EMPTY, AND THAT IS THE HONEST ANSWER
 *
 * On the evidence there is nothing this bench needs to publish outside itself.
 * Every family in `tree.ts` is bench telemetry: discovery records naming real
 * devices, agent heartbeats, capture points keyed by IP and MAC, GUI state.
 * None of it has an off-site consumer.
 *
 * An empty allowlist is not a placeholder for a list somebody forgot to write.
 * It is the rule: **nothing leaves**, until something has a stated reason to,
 * and adding that reason here is a deliberate act with a name on it.
 */

/**
 * Topic prefixes permitted on the public broker. A topic is allowed when it
 * equals a prefix or continues one at a `/` boundary — so `A/B` never permits
 * `A/Bad`.
 *
 * EMPTY ON PURPOSE. See above. Adding an entry publishes bench data to the
 * internet; say why in a comment beside it.
 */
export const PUBLIC_EGRESS_ALLOWLIST: readonly string[] = Object.freeze([])

/** How loudly the shell should react to something on the public broker. */
export type EgressSeverity = 'ok' | 'warn' | 'alarm'

export interface EgressVerdict {
  topic: string
  allowed: boolean
  severity: EgressSeverity
  /** Plain sentence, safe to render straight into the DataBus feed. */
  reason: string
  /** Which allowlist entry permitted it, when one did. */
  matched?: string
}

/**
 * Identifiers that make an unallowed topic worse than untidy.
 *
 * A MAC address or a private address on the public broker is the `PLAN-35.04`
 * shape exactly, and it is what `PLAN-13.03`'s SOS threshold discussion was
 * looking for a concrete candidate for: not "a topic appeared", but "a topic
 * appeared and it is carrying the shop's hardware inventory".
 */
const MAC_RE = /\b(?:[0-9A-Fa-f]{2}[:-]){5}[0-9A-Fa-f]{2}\b/
const PRIVATE_IP_RE = /\b(?:10\.\d{1,3}|192\.168|172\.(?:1[6-9]|2\d|3[01]))\.\d{1,3}\.\d{1,3}\b/

/**
 * The addresses this bench actually uses, which are not RFC1918.
 *
 * `PRIVATE_IP_RE` reads like the whole rule and is not. The live inventory of
 * the public broker taken for `PLAN-35.04` found this bench's devices answering
 * on `44.44.44.x` — IANA-assigned public space, not RFC1918 — so a record that
 * carries an address and nothing else, `System/Gui/Discovered/DMM` being the
 * one that was actually found, was judged `warn` while being precisely the
 * disclosure that plan is about. What hid it is that most of the sensitive
 * families (`dnssd`, `cast_Speaker`, `ConnectionMap`, `PTP`, `avb`) carry a MAC
 * alongside the address and escalated on that instead.
 *
 * WHAT MAKES AN ADDRESS SENSITIVE IS NOT WHICH REGISTRY IT CAME FROM. It is
 * that it names a machine on this bench. RFC1918 is a good proxy for that on a
 * bench that uses it; this one does not, so the block it does use is stated
 * here by name rather than inferred.
 *
 * Kept as its own constant rather than folded into `PRIVATE_IP_RE`, because the
 * two are true for different reasons: one is a standard, the other is a fact
 * about this building. A bench that renumbers edits this line and nothing else.
 *
 * The reservation, recorded rather than argued away: a deployment's own address
 * block in a shared contract is a local fact living in a general rule, and it
 * will be wrong the day somebody else runs this. Under-escalating a real
 * disclosure is the worse of the two failures, so it is stated here until there
 * is somewhere better for a bench to declare its own ranges.
 */
const BENCH_IP_RE = /\b44\.44\.44\.\d{1,3}\b/

export function mayLeaveBuilding(topic: string): string | undefined {
  for (const prefix of PUBLIC_EGRESS_ALLOWLIST) {
    if (topic === prefix || topic.startsWith(prefix.endsWith('/') ? prefix : prefix + '/')) {
      return prefix
    }
  }
  return undefined
}

/**
 * Judge one topic seen on the public broker.
 *
 * `payload` is optional and is inspected only to decide SEVERITY, never
 * whether the topic is allowed. Permission is a property of the topic; the
 * payload only decides how loudly to say so.
 */
export function judgeEgress(topic: string, payload?: string): EgressVerdict {
  const matched = mayLeaveBuilding(topic)
  if (matched !== undefined) {
    return { topic, allowed: true, severity: 'ok', matched, reason: `allowed by \`${matched}\`` }
  }

  const carries =
    payload !== undefined && (MAC_RE.test(payload) ? 'a MAC address'
      : PRIVATE_IP_RE.test(payload) ? 'a private network address'
      : BENCH_IP_RE.test(payload) ? "an address on this bench's own network"
      : undefined)

  if (carries) {
    return {
      topic,
      allowed: false,
      severity: 'alarm',
      reason: `on the public broker and carrying ${carries}; nothing is allowed to leave the building`,
    }
  }
  return {
    topic,
    allowed: false,
    severity: 'warn',
    reason: 'on the public broker and not on the egress allowlist; nothing is allowed to leave the building',
  }
}
