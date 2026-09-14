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
 * `startedAt` AND `lastBeat` are both the CONNECT time, and a delivered LWT
 * therefore means exactly one thing: this agent registered a will at
 * `startedAt` and its connection to the broker is now gone. THERE IS NO UPPER
 * BOUND ON WHEN IT DIED, and `lastBeat` on a Will must never be read as one.
 *
 * THE SENTENCE THAT USED TO STAND HERE WAS FALSE, and it was false in the same
 * words in the Rust twin and quoted in a third place. It read: a delivered LWT
 * means "died no later than one keepalive after `lastBeat`". A will is composed
 * once, at CONNECT, and fired arbitrarily later — so an agent that connects at
 * 09:00 and dies at 15:00 delivers a will stamped 09:00, and that sentence claims it
 * died by 09:00:30. It was true only for an agent that died within one keepalive
 * of connecting, which is the one case where the frozen stamp happens to still
 * be current. PLAN-1096.01.
 *
 * WHAT DOES BOUND THE DEATH IS H3, NOT THIS DOCUMENT. The broker fires the will
 * within one keepalive of the CONNECTION going quiet, so "recently disconnected"
 * is knowable — from the arrival of the will, which is a fact about the
 * subscriber's own clock and not a field in the payload. A reader wanting a time
 * of death reads the age of the last live beat it saw, through `beatIsFresh`
 * against `STALE_AFTER_MS`; a reader with no such beat (a fresh subscriber
 * meeting only the retained will) knows the agent is gone and does not know
 * when. `beatIsFresh` also happens to protect the naive reader here: a will's
 * frozen `lastBeat` goes stale within 65 s of the connect time, so a consumer
 * applying H3 stops believing the document almost immediately whatever `status`
 * says — and on a will `status` is `offline` in any case.
 *
 * `lastBeat` IS STILL SET TO THE CONNECT TIME AND THE WIRE IS NOT CHANGING.
 * The alternative considered was a deliberate sentinel, which would make the
 * misreading impossible rather than merely documented; it was declined. The
 * field is a REQUIRED `z.iso.datetime()` on `AgentHeartbeatSchema`, so a
 * sentinel has to be a real timestamp, and three implementations plus three
 * readers — `MqttProvider.jsx`, the shell's ledger and
 * `agent_supervision.py` — parse it. Trading a documented frozen stamp for an
 * undocumented fake one, across five files, to fix a field the corrected
 * paragraph above now tells the reader not to use, is not the better half of
 * that trade. If it is ever revisited it is a wire change and wants its own
 * ruling, not a drive-by.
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
