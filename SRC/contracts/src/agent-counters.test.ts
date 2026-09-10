// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
/**
 * The counter contract, and specifically the cases where a rate must NOT be
 * computed. Refusing to subtract is the behaviour worth testing.
 */
import { describe, expect, it } from 'vitest'

import { AgentCountersSchema, countersTopic, ratesBetween, type AgentCounters } from './agent-counters.js'

const sample = (over: Partial<AgentCounters> = {}): AgentCounters =>
  AgentCountersSchema.parse({
    schemaVersion: 1,
    agent: 'apkaudio-mdns',
    at: '2026-08-29T12:00:00.000Z',
    startedAt: '2026-08-29T11:00:00.000Z',
    intervalMs: 5000,
    counters: { records: 100 },
    ...over,
  })

describe('AgentCounters', () => {
  it('builds its topic under System/Counters', () => {
    expect(countersTopic('apkaudio-ptp')).toBe('APK.audio/System/Counters/apkaudio-ptp')
  })

  it('refuses a negative count', () => {
    expect(() => sample({ counters: { records: -1 } })).toThrow()
  })

  it('differences two samples into a per-second rate', () => {
    const a = sample()
    const b = sample({ at: '2026-08-29T12:00:10.000Z', counters: { records: 150 } })
    expect(ratesBetween(a, b)).toEqual({ records: 5 })
  })

  it('refuses to subtract across a restart', () => {
    const a = sample()
    const b = sample({
      at: '2026-08-29T12:00:10.000Z',
      startedAt: '2026-08-29T11:59:00.000Z', // restarted
      counters: { records: 3 },
    })
    expect(ratesBetween(a, b)).toBeNull()
  })

  it('refuses samples out of order or at the same instant', () => {
    const a = sample()
    expect(ratesBetween(a, sample({ at: '2026-08-29T11:59:00.000Z' }))).toBeNull()
    expect(ratesBetween(a, sample())).toBeNull()
  })

  it('drops a counter that went backwards rather than drawing a negative rate', () => {
    const a = sample({ counters: { records: 100, errors: 5 } })
    const b = sample({ at: '2026-08-29T12:00:10.000Z', counters: { records: 150, errors: 2 } })
    expect(ratesBetween(a, b)).toEqual({ records: 5 })
  })

  it('refuses two different agents', () => {
    expect(ratesBetween(sample(), sample({ agent: 'apkaudio-ptp' }))).toBeNull()
  })
})
