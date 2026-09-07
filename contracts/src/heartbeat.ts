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
 */
export function heartbeatLwt(
  agent: string,
  connectedAtIso: string,
  partition?: string,
): { topic: string; payload: AgentHeartbeat } {
  const payload: AgentHeartbeat = {
    schemaVersion: 1,
    agent,
    status: 'offline',
    startedAt: connectedAtIso,
    lastBeat: connectedAtIso,
    ...(partition !== undefined ? { partition } : {}),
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
