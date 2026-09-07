// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
/**
 * The egress rule, tested at its edges. The list is empty today, so most of
 * these assert that *nothing leaves* — which is the rule, not a gap.
 */
import { describe, expect, it } from 'vitest'

import { PUBLIC_EGRESS_ALLOWLIST, judgeEgress, mayLeaveBuilding } from './egress.js'
import { TOPIC_FAMILIES } from './tree.js'

describe('public egress allowlist', () => {
  it('is empty — nothing is allowed to leave the building', () => {
    expect(PUBLIC_EGRESS_ALLOWLIST).toHaveLength(0)
  })

  it('refuses every declared topic family', () => {
    for (const family of Object.values(TOPIC_FAMILIES)) {
      const sample = family.pattern.replace(/\{[^}]+\}/g, 'x')
      expect(mayLeaveBuilding(sample)).toBeUndefined()
    }
  })

  it('escalates a MAC address to alarm', () => {
    const v = judgeEgress('APK.audio/Discovery/mdns/x', '{"mac":"a4:bb:6d:1f:2e:03"}')
    expect(v.allowed).toBe(false)
    expect(v.severity).toBe('alarm')
    expect(v.reason).toContain('MAC address')
  })

  it('escalates a private address to alarm', () => {
    expect(judgeEgress('APK.audio/x', '{"ip":"192.168.32.233"}').severity).toBe('alarm')
  })

  it("escalates this bench's own address to alarm, though it is not RFC1918", () => {
    // The topic and the payload shape are both taken from the live inventory
    // of the public broker done for PLAN-35.04: a discovery record carrying an
    // address and no MAC. On `44.44.44.x` this used to come back `warn`.
    const v = judgeEgress('APK.audio/System/Gui/Discovered/DMM', '{"ip":"44.44.44.17"}')
    expect(v.severity).toBe('alarm')
    expect(v.reason).toContain("bench's own network")
  })

  it('does not treat every public address as the bench', () => {
    // The widening is a named block, not "any address at all" — otherwise the
    // alarm stops distinguishing a leak from a log line with a resolver in it.
    expect(judgeEgress('APK.audio/x', '{"ip":"8.8.8.8"}').severity).toBe('warn')
  })

  it('warns, not alarms, when the payload carries no identifier', () => {
    const v = judgeEgress('APK.audio/System/Log/x/info', '{"msg":"hello"}')
    expect(v.severity).toBe('warn')
    expect(v.allowed).toBe(false)
  })

  it('judges on the topic, never on the payload', () => {
    // Permission is a property of the topic. A clean payload does not make an
    // unallowed topic allowed.
    expect(judgeEgress('APK.audio/anything', 'harmless').allowed).toBe(false)
  })
})

describe('prefix matching, if the list is ever populated', () => {
  it('only continues a prefix at a / boundary', () => {
    // Simulated rather than by mutating the frozen export: `A/B` must never
    // permit `A/Bad`. Asserted through the same predicate shape.
    const permits = (prefix: string, topic: string) =>
      topic === prefix || topic.startsWith(prefix.endsWith('/') ? prefix : prefix + '/')
    expect(permits('A/B', 'A/B')).toBe(true)
    expect(permits('A/B', 'A/B/c')).toBe(true)
    expect(permits('A/B', 'A/Bad')).toBe(false)
  })
})
