// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
/**
 * AgentHeartbeat — guidelines H1/H2/H3. One liveness shape for every agent
 * AND every browser session (`agent: "web-{guid}"`), retained at
 * `APK.audio/System/Agents/{agent}`. The LWT helper is part of the contract:
 * a heartbeat without a registered will is how today's `active:true` ghost
 * happens (MqttProvider.jsx:53-63 registers none).
 */
import { z } from 'zod'

import { Topics } from './topics/builders.js'

export const AgentStatusSchema = z.enum(['starting', 'online', 'degraded', 'stub', 'stopping', 'offline'])
export type AgentStatus = z.infer<typeof AgentStatusSchema>

export const AgentHeartbeatSchema = z
  .object({
    schemaVersion: z.literal(1),
    agent: z.string().regex(/^[A-Za-z0-9_-]+$/),
    status: AgentStatusSchema,
    version: z.string().optional(),
    startedAt: z.iso.datetime(),
    lastBeat: z.iso.datetime(),
    /** browser-failover field — web sessions only (H1) */
    partition: z.string().optional(),
    host: z.string().optional(),
    pid: z.number().int().optional(),
  })
  .describe('AgentHeartbeat: retained liveness document for one agent or browser session.')
export type AgentHeartbeat = z.infer<typeof AgentHeartbeatSchema>

/**
 * H3 — how often a live agent republishes, and how old a `lastBeat` may be
 * before a reader stops believing `status: "online"`.
 *
 * One decision, declared in one place, because it was not: the shell's ledger
 * carried `BUS_AGENT_STALE_MS = 65000` on a comment claiming a 20s beat while
 * `orchestrator::beat::BEAT_INTERVAL` was 10s, and neither side could see the
 * other. Twin of the same pair in `contracts/rust/src/heartbeat.rs`.
 *
 * Invariant: `STALE_AFTER_MS > BEAT_INTERVAL_MS`, with slack for a missed beat.
 */
export const BEAT_INTERVAL_MS = 10_000
export const STALE_AFTER_MS = 65_000

/**
 * Is a beat of this age still worth believing?
 *
 * `status` alone is never the answer. A retained topic answers every new
 * subscriber with whatever was published last, so `status: "online"` from a
 * process that died yesterday reads exactly like one that is running; the age
 * of the beat is the other half, and a reader that consults one without the
 * other is the defect.
 */
export function beatIsFresh(ageMs: number): boolean {
  return ageMs <= STALE_AFTER_MS
}

/**
 * H2 — the exact Last Will every connecting agent (and browser) registers.
 * `startedAt`/`lastBeat` are fixed at connect time; a delivered LWT means
 * "died no later than keepalive after lastBeat".
 *
 * `version` IS IN THE WILL, AND THE ARGUMENT AGAINST IT LOSES ON ONE FACT.
 * The objection was that a will is composed at CONNECT and delivered
 * arbitrarily later, so putting a live-looking field beside a frozen
 * `lastBeat` invites a reader to trust the wrong half. That objection is fatal
 * for anything measured — and `version` is not measured. It is the rev of the
 * image this process was STARTED from; it cannot change while the connection
 * that registered the will is open, so it is frozen in exactly the way
 * `startedAt` is frozen, and it is still true at the moment the broker fires
 * the will. Nothing else in that document is.
 *
 * WHY IT MATTERS THAT IT IS HERE AND NOT ONLY ON THE LIVE BEAT. The will is
 * the LAST thing a node ever says, and it is the only thing a node says after
 * it is gone — which is precisely when "what was it running?" gets asked. A
 * node that died a minute after a rebuild and a node that has been dead since
 * last week published identical wills, and the retained live beat that could
 * have answered was overwritten by the will itself. Every caller of this
 * helper builds its online beat by mutating what this returns, so passing the
 * rev here also stops the two documents disagreeing by construction
 * (PLAN-856.03; PLAN-856.01 put the same field on the live beat).
 */
export function heartbeatLwt(
  agent: string,
  connectedAtIso: string,
  partition?: string,
  version?: string,
): { topic: string; payload: AgentHeartbeat } {
  const payload: AgentHeartbeat = {
    schemaVersion: 1,
    agent,
    status: 'offline',
    startedAt: connectedAtIso,
    lastBeat: connectedAtIso,
    ...(partition !== undefined ? { partition } : {}),
    // Omitted rather than sent empty: the schema says optional, and an absent
    // `version` reads as "this is a checkout, not an image" — the same absence
    // `agent_supervision.heartbeat_version_field()` relies on.
    ...(version !== undefined ? { version } : {}),
  }
  return { topic: Topics.agents.topic(agent), payload: AgentHeartbeatSchema.parse(payload) }
}

/**
 * v0 (the wild west): today's browser Failover payload
 * (MqttProvider.jsx:85-93) — schema'd so validators can NAME what they find
 * on the bus instead of just failing (Phase 1 §2.1). Never emitted by new
 * code; retires with the Failover channel in Phase 2.
 */
export const LegacyFailoverHeartbeatV0Schema = z
  .object({
    guid: z.string(),
    full_id: z.string(),
    partition: z.string(),
    active: z.boolean(),
    start_ts: z.number(),
    timestamp: z.number(),
  })
  .describe('v0 browser Failover heartbeat as emitted by MqttProvider.jsx today.')
export type LegacyFailoverHeartbeatV0 = z.infer<typeof LegacyFailoverHeartbeatV0Schema>
